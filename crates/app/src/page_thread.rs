//! Puts the document on pages on a thread of its own, for the marks where pages end
//! and for the preview (STY-07). Typing never waits for it (PRF-03).

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::thread;

use eframe::egui;
use radium_core::calc::Outcome;
use radium_core::design::Design;
use radium_core::doc::{Block, BlockId, Document};
use radium_core::numbering::{Numbers, numbers};
use radium_layout::{BlockContent, PageBlock, Pages};

use crate::calc_thread::{CalcThread, Outcomes};

/// Typst needs much stack for math that is nested deep, and a stack overflow would
/// close the app (SEC-05).
const STACK_SIZE: usize = 16 * 1024 * 1024;

/// The document on pages, and which blocks those are.
pub struct Paged {
    pub pages: Pages,
    pub blocks: Vec<BlockId>,
}

impl Paged {
    /// The page on which a block begins, counted from 0.
    pub fn page_of(&self, block: BlockId) -> Option<usize> {
        let index = self.blocks.iter().position(|id| *id == block)?;
        Some(self.pages.page_of(index))
    }

    /// The block at the top of each page after the first, and how far down in it the
    /// page begins, in points.
    pub fn starts(&self) -> impl Iterator<Item = (usize, BlockId, f64)> {
        let starts = self.pages.starts().iter().enumerate().skip(1);
        starts.filter_map(|(page, start)| {
            let block = self.blocks.get(start.block)?;
            Some((page, *block, start.y))
        })
    }
}

/// What the pages depend on.
#[derive(Clone)]
struct Input {
    doc: Document,
    outcomes: Arc<Outcomes>,
}

impl Input {
    fn is_for(&self, doc: &Document, outcomes: &Arc<Outcomes>) -> bool {
        // Unedited blocks are shared, so comparing pointers is mostly enough.
        let same = |(a, b): (&Arc<Block>, &Arc<Block>)| Arc::ptr_eq(a, b) || a == b;
        Arc::ptr_eq(&self.outcomes, outcomes)
            && self.doc.design == doc.design
            && self.doc.info == doc.info
            && self.doc.blocks.len() == doc.blocks.len()
            && self.doc.blocks.iter().zip(&doc.blocks).all(same)
    }
}

struct Job {
    number: u64,
    input: Input,
}

struct Done {
    number: u64,
    paged: Paged,
}

struct Worker {
    jobs: Sender<Job>,
    done: Receiver<Done>,
    /// The number of the newest job. An older one stops as soon as it sees this.
    newest: Arc<AtomicU64>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.newest.store(u64::MAX, Ordering::Relaxed);
    }
}

pub struct PageThread {
    context: egui::Context,
    /// `None` if the thread could not start, or has ended because of a fault.
    worker: Option<Worker>,
    input: Option<Input>,
    paged: Option<Arc<Paged>>,
    number: u64,
    is_current: bool,
    has_failed: bool,
}

impl PageThread {
    /// `context` is asked to draw a frame when the pages are ready.
    pub fn new(context: &egui::Context) -> PageThread {
        PageThread {
            context: context.clone(),
            worker: None,
            input: None,
            paged: None,
            number: 0,
            is_current: false,
            has_failed: false,
        }
    }

    /// The newest pages there are.
    pub fn paged(&self) -> Option<&Arc<Paged>> {
        self.paged.as_ref()
    }

    /// False while the pages are those of an older state of the document.
    pub fn is_current(&self) -> bool {
        self.is_current
    }

    /// True if there are no new pages because of a fault. The next edit tries again.
    pub fn has_failed(&self) -> bool {
        self.has_failed
    }

    /// Call once per frame. Starts work if the document or a result has changed, and
    /// takes in pages that are ready.
    pub fn update(&mut self, doc: &Document, calculation: &CalcThread) {
        let outcomes = calculation.shared_outcomes();
        let input = self.input.as_ref();
        if !input.is_some_and(|input| input.is_for(doc, outcomes)) {
            self.is_current = false;
            // Results that are still to come would change the pages again.
            if !calculation.is_busy() {
                self.start(Input {
                    doc: doc.clone(),
                    outcomes: Arc::clone(outcomes),
                });
            }
        }
        while let Some(worker) = &self.worker {
            match worker.done.try_recv() {
                Ok(done) => {
                    // Pages of an older edit are still nearer than none.
                    self.is_current |= done.number == self.number && !calculation.is_busy();
                    self.paged = Some(Arc::new(done.paged));
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => self.fail(),
            }
        }
    }

    fn start(&mut self, input: Input) {
        self.input = Some(input.clone());
        self.number += 1;
        self.has_failed = false;
        if self.worker.is_none() {
            self.worker = start_worker(self.context.clone()).ok();
        }
        let number = self.number;
        let sent = self.worker.as_ref().is_some_and(|worker| {
            worker.newest.store(number, Ordering::Relaxed);
            worker.jobs.send(Job { number, input }).is_ok()
        });
        if !sent {
            self.fail();
        }
    }

    fn fail(&mut self) {
        self.worker = None;
        self.is_current = false;
        self.has_failed = true;
    }
}

fn start_worker(context: egui::Context) -> std::io::Result<Worker> {
    let (jobs, inbox) = channel::<Job>();
    let (outbox, done) = channel();
    let newest = Arc::new(AtomicU64::new(0));
    let newest_job = Arc::clone(&newest);
    let work = move || {
        let mut typeset = Typeset::default();
        // Ends when the window drops its side.
        while let Ok(job) = inbox.recv() {
            let is_old = || newest_job.load(Ordering::Relaxed) != job.number;
            let Some(paged) = typeset.pages(&job.input, &is_old) else {
                continue;
            };
            let number = job.number;
            if outbox.send(Done { number, paged }).is_err() {
                return;
            }
            context.request_repaint();
        }
    };
    thread::Builder::new()
        .name("pages".into())
        .stack_size(STACK_SIZE)
        .spawn(work)?;
    Ok(Worker { jobs, done, newest })
}

/// Everything that a typeset block depends on.
#[derive(PartialEq)]
struct Source {
    block: Arc<Block>,
    /// Its own page break, or that of a block above it that is left out.
    starts_page: bool,
    numbers: Numbers,
    outcome: Outcome,
    design: Design,
}

/// The blocks from last time, so that an edit typesets only what it changes.
#[derive(Default)]
struct Typeset(HashMap<BlockId, (Source, PageBlock)>);

impl Typeset {
    /// `None` if a newer edit arrived meanwhile.
    fn pages(&mut self, input: &Input, is_old: &dyn Fn() -> bool) -> Option<Paged> {
        let Input { doc, outcomes } = input;
        let mut starts_page = false;
        for (block, numbers) in doc.blocks.iter().zip(numbers(doc)) {
            if is_old() {
                return None;
            }
            starts_page |= block.starts_page;
            if block.is_excluded {
                continue;
            }
            let outcome = outcomes.get(&block.id).cloned();
            let source = Source {
                block: Arc::clone(block),
                starts_page: std::mem::take(&mut starts_page),
                numbers,
                outcome: outcome.unwrap_or(Outcome::Nothing),
                design: doc.design,
            };
            if self.0.get(&block.id).is_some_and(|(old, _)| *old == source) {
                continue;
            }
            let content = BlockContent {
                kind: &source.block.kind,
                number: source.numbers.own.as_deref(),
                references: &source.numbers.references,
                outcome: &source.outcome,
                design: &source.design,
            };
            // Not even the message for a block that fails can fail. If it does, then
            // it ends this thread, which is reported.
            let typeset = PageBlock::new(content, source.starts_page)
                .unwrap_or_else(|error| panic!("no message could be typeset: {error}"));
            self.0.insert(block.id, (source, typeset));
        }
        let exported = doc.blocks.iter().filter(|block| !block.is_excluded);
        let blocks: Vec<BlockId> = exported.map(|block| block.id).collect();
        let typeset = blocks.iter().filter_map(|id| self.0.get(id));
        let pages = Pages::new(typeset.map(|(_, block)| block), &doc.design, &doc.info)
            .unwrap_or_else(|error| panic!("no pages could be made: {error}"));
        if self.0.len() > blocks.len() {
            let kept: std::collections::HashSet<_> = blocks.iter().collect();
            self.0.retain(|id, _| kept.contains(id));
        }
        Some(Paged { pages, blocks })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use radium_core::doc::{BlockKind, Settings, Text};
    use std::time::{Duration, Instant};

    fn settle(pages: &mut PageThread, calculation: &mut CalcThread, doc: &Document) {
        let start = Instant::now();
        while !pages.is_current() || calculation.is_outdated(doc) {
            assert!(start.elapsed() < Duration::from_secs(20), "no pages");
            calculation.update(doc);
            pages.update(doc, calculation);
            thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn sty_07_pages_follow_the_document_and_its_results() {
        let context = egui::Context::default();
        let mut calculation = CalcThread::new(&context);
        let mut pages = PageThread::new(&context);
        let math =
            |text: &str| BlockKind::from(text.parse::<radium_core::math::MathRow>().unwrap());
        let text = BlockKind::Paragraph(Text::plain("a"));
        let mut doc = Document::new(Settings::default(), [text, math("x:=2"), math("x=")]);
        settle(&mut pages, &mut calculation, &doc);
        let paged = Arc::clone(pages.paged().unwrap());
        assert_eq!(paged.pages.len(), 1);
        assert_eq!(paged.starts().count(), 0);

        // Nothing has changed, so nothing is done.
        pages.update(&doc, &calculation);
        assert!(pages.is_current() && Arc::ptr_eq(pages.paged().unwrap(), &paged));

        Arc::make_mut(&mut doc.blocks[1]).starts_page = true;
        pages.update(&doc, &calculation);
        assert!(!pages.is_current());
        settle(&mut pages, &mut calculation, &doc);
        let paged = pages.paged().unwrap();
        let id = doc.blocks[1].id;
        assert_eq!(paged.starts().collect::<Vec<_>>(), [(1, id, 0.0)]);
        assert_eq!(paged.page_of(doc.blocks[2].id), Some(1));
        // Without the first block of a page, the next one is on it.
        Arc::make_mut(&mut doc.blocks[1]).is_excluded = true;
        settle(&mut pages, &mut calculation, &doc);
        let paged = pages.paged().unwrap();
        assert_eq!(paged.blocks, [doc.blocks[0].id, doc.blocks[2].id]);
        assert_eq!(paged.page_of(doc.blocks[2].id), Some(1));
        // It is still calculated.
        let last = calculation.outcomes().get(&doc.blocks[2].id);
        assert!(matches!(last, Some(Outcome::Value(_))));
        // With nothing left, there is still a page to look at.
        let all: Vec<bool> = doc.blocks.iter().map(|b| b.is_excluded).collect();
        for block in &mut doc.blocks {
            Arc::make_mut(block).is_excluded = true;
        }
        settle(&mut pages, &mut calculation, &doc);
        assert_eq!(pages.paged().unwrap().pages.len(), 1);
        assert!(pages.paged().unwrap().pages.pdf().is_ok());
        for (block, is_excluded) in doc.blocks.iter_mut().zip(all) {
            Arc::make_mut(block).is_excluded = is_excluded;
        }
        doc.blocks.remove(2);
        settle(&mut pages, &mut calculation, &doc);
        assert_eq!(pages.paged().unwrap().blocks.len(), 1);
    }

    #[test]
    fn rel_02_a_lost_thread_is_replaced_at_the_next_edit() {
        let context = egui::Context::default();
        let mut calculation = CalcThread::new(&context);
        let mut pages = PageThread::new(&context);
        let mut doc = Document::default();
        settle(&mut pages, &mut calculation, &doc);
        pages.fail();
        assert!(pages.has_failed());
        doc.design.page.is_landscape = true;
        settle(&mut pages, &mut calculation, &doc);
        assert!(!pages.has_failed());
        assert_eq!(pages.paged().unwrap().pages.size(), (792.0, 612.0));
    }
}
