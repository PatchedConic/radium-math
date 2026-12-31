//! Calculates on a thread of its own, so that the window never waits for a slow
//! region (PRF-04).
//!
//! The window sends the math blocks after each edit. A newer edit cancels the
//! calculation in progress. A result that belongs to an older edit is never
//! shown: until the new one arrives, the region shows that it is pending
//! (MTH-12).

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui;
use radium_core::calc::{Calculated, Calculator, Control, MathBlock, Outcome, REGION_TIME_LIMIT};
use radium_core::doc::{Block, BlockId, Document, Settings, Text};
use radium_core::math::MathRow;

/// What to show with each math block, and the live values of each text block.
pub type Outcomes = HashMap<BlockId, Outcome>;

/// Function calls inside each other need up to 5 MB in a debug build
/// (`eval::MAX_STEPS`), and a stack overflow would close the app (SEC-05).
const STACK_SIZE: usize = 16 * 1024 * 1024;

/// How long an edit waits for its results. Most calculations finish sooner, and
/// results then never flicker.
const SHORT_WAIT: Duration = Duration::from_millis(10);

/// What a calculation depends on.
#[derive(Clone, Default)]
struct Input {
    settings: Settings,
    /// The math blocks and the text blocks with live values, top to bottom.
    blocks: Vec<Arc<Block>>,
}

impl Input {
    fn new(doc: &Document) -> Input {
        let is_math = |block: &&Arc<Block>| {
            let has_value = |text: &Text| text.live_names().next().is_some();
            block.kind.math().is_some() || block.kind.text().is_some_and(has_value)
        };
        Input {
            settings: doc.settings,
            blocks: doc.blocks.iter().filter(is_math).cloned().collect(),
        }
    }

    /// How many blocks from the top are the same in both.
    fn same_until(&self, other: &Input) -> usize {
        if self.settings != other.settings {
            return 0;
        }
        let pairs = self.blocks.iter().zip(&other.blocks);
        // Unedited blocks are shared, so comparing pointers is mostly enough.
        pairs
            .take_while(|(a, b)| Arc::ptr_eq(a, b) || a == b)
            .count()
    }

    fn is_same(&self, other: &Input) -> bool {
        self.blocks.len() == other.blocks.len()
            && self.same_until(other) == self.blocks.len()
            && self.settings == other.settings
    }
}

struct Job {
    number: u64,
    input: Input,
}

struct Done {
    number: u64,
    outcomes: Outcomes,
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

pub struct CalcThread {
    context: egui::Context,
    /// `None` if the thread could not start, or has ended because of a fault.
    worker: Option<Worker>,
    input: Input,
    /// A new map for every change, so that comparing pointers shows whether there was
    /// one.
    outcomes: Arc<Outcomes>,
    number: u64,
    is_busy: bool,
}

impl CalcThread {
    /// `context` is asked to draw a frame when results arrive.
    pub fn new(context: &egui::Context) -> CalcThread {
        CalcThread {
            context: context.clone(),
            worker: None,
            input: Input::default(),
            outcomes: Arc::default(),
            number: 0,
            is_busy: false,
        }
    }

    pub fn outcomes(&self) -> &Outcomes {
        &self.outcomes
    }

    pub fn shared_outcomes(&self) -> &Arc<Outcomes> {
        &self.outcomes
    }

    pub fn is_busy(&self) -> bool {
        self.is_busy
    }

    /// True if the results belong to another state of the document.
    pub fn is_outdated(&self, doc: &Document) -> bool {
        !self.input.is_same(&Input::new(doc))
    }

    /// Call once per frame. Starts a calculation if the math has changed, and
    /// takes in results that have arrived.
    pub fn update(&mut self, doc: &Document) {
        let input = Input::new(doc);
        let mut wait = Duration::ZERO;
        if !self.input.is_same(&input) {
            self.start(input);
            wait = SHORT_WAIT;
        }
        let deadline = Instant::now() + wait;
        while self.is_busy {
            let Some(worker) = &self.worker else { break };
            let left = deadline.saturating_duration_since(Instant::now());
            match worker.done.recv_timeout(left) {
                Ok(done) if done.number == self.number => {
                    self.outcomes = Arc::new(done.outcomes);
                    self.is_busy = false;
                }
                // The results of an older edit.
                Ok(_) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => break,
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => self.fail(),
            }
        }
    }

    fn start(&mut self, input: Input) {
        // A result depends only on the blocks above it, so those before the first
        // change stay.
        let same = self.input.same_until(&input);
        let mut old = Arc::unwrap_or_clone(std::mem::take(&mut self.outcomes));
        let mut outcomes = Outcomes::new();
        for (index, block) in input.blocks.iter().enumerate() {
            let kept = old.remove(&block.id).filter(|_| index < same);
            outcomes.insert(block.id, kept.unwrap_or(Outcome::Pending));
        }
        self.outcomes = Arc::new(outcomes);
        self.input = input.clone();
        self.number += 1;
        self.is_busy = true;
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

    /// The thread is gone. The next edit starts a new one.
    fn fail(&mut self) {
        self.worker = None;
        self.is_busy = false;
        let mut outcomes = Outcomes::clone(&self.outcomes);
        for outcome in outcomes.values_mut() {
            let message = "The calculation stopped because of a fault in the app. Any change to \
                           the math starts it again.";
            *outcome = Outcome::Error(message.into());
        }
        self.outcomes = Arc::new(outcomes);
    }
}

fn start_worker(context: egui::Context) -> std::io::Result<Worker> {
    let (jobs, inbox) = channel::<Job>();
    let (outbox, done) = channel();
    let newest = Arc::new(AtomicU64::new(0));
    let newest_job = Arc::clone(&newest);
    let work = move || {
        let mut calculator = Calculator::default();
        // Ends when the window drops its side.
        while let Ok(job) = inbox.recv() {
            let is_old = || newest_job.load(Ordering::Relaxed) != job.number;
            let Some(outcomes) = calculate(&mut calculator, &job.input, &is_old) else {
                continue;
            };
            let number = job.number;
            if outbox.send(Done { number, outcomes }).is_err() {
                return;
            }
            context.request_repaint();
        }
    };
    thread::Builder::new()
        .name("calculation".into())
        .stack_size(STACK_SIZE)
        .spawn(work)?;
    Ok(Worker { jobs, done, newest })
}

/// `None` if a newer edit arrived meanwhile.
fn calculate(
    calculator: &mut Calculator,
    input: &Input,
    is_old: &dyn Fn() -> bool,
) -> Option<Outcomes> {
    let blocks: Vec<MathBlock> = input
        .blocks
        .iter()
        .filter_map(|block| {
            let row = block.kind.math()?;
            Some(MathBlock { id: block.id, row })
        })
        .collect();
    let start = Instant::now();
    let control = Control {
        time: &|| start.elapsed(),
        limit: REGION_TIME_LIMIT,
        cancelled: is_old,
    };
    let calculation = calculator.calculate(&blocks, control).ok()?;
    let style = |block: &Arc<Block>| block.kind.math_style().copied();
    let styles: Vec<_> = input.blocks.iter().filter_map(style).collect();
    let calculated = Calculated {
        blocks: &blocks,
        styles: &styles,
        calculation: &calculation,
        settings: input.settings,
    };
    let shown = calculated.outcomes();
    let mut outcomes: Outcomes = blocks.iter().map(|block| block.id).zip(shown).collect();
    let mut above = 0;
    for block in &input.blocks {
        match block.kind.text() {
            Some(text) => {
                let value = |name: &MathRow| (name.clone(), calculated.live_value(name, above));
                let values = text.live_names().map(value).collect();
                outcomes.insert(block.id, Outcome::Live(values));
            }
            None => above += 1,
        }
    }
    Some(outcomes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use radium_core::doc::BlockKind;

    fn doc(lines: &[&str]) -> Document {
        let kinds = lines
            .iter()
            .map(|line| BlockKind::from(line.parse::<MathRow>().unwrap()));
        Document::new(Settings::default(), kinds)
    }

    /// Calculates and returns what each block shows.
    fn settled(calc: &mut CalcThread, doc: &Document) -> Vec<Outcome> {
        let start = Instant::now();
        calc.update(doc);
        while calc.is_busy() {
            assert!(start.elapsed() < Duration::from_secs(20), "no results");
            thread::sleep(Duration::from_millis(1));
            calc.update(doc);
        }
        let ids = doc.blocks.iter().map(|block| block.id);
        ids.map(|id| calc.outcomes()[&id].clone()).collect()
    }

    fn value(outcome: &Outcome) -> String {
        match outcome {
            Outcome::Value(shown) => shown.to_string(),
            other => format!("{other:?}"),
        }
    }

    #[test]
    fn mth_06_results_follow_every_edit() {
        let mut calc = CalcThread::new(&egui::Context::default());
        let first = doc(&["x:=2{m}", "x*3=", "y="]);
        let shown = settled(&mut calc, &first);
        assert_eq!(shown[0], Outcome::Nothing);
        assert_eq!(value(&shown[1]), "6.000{m}");
        assert!(matches!(shown[2], Outcome::Error(_)));
        assert!(!calc.is_outdated(&first));
        let second = doc(&["x:=5{m}", "x*3="]);
        assert!(calc.is_outdated(&second));
        assert_eq!(value(&settled(&mut calc, &second)[1]), "15.00{m}");
    }

    #[test]
    fn mth_12_old_results_are_never_shown_as_current() {
        let mut calc = CalcThread::new(&egui::Context::default());
        let first = doc(&["1+1=", "x:=2", "x="]);
        settled(&mut calc, &first);
        // Before any answer, everything from the edit down is pending.
        calc.start(Input::new(&doc(&["1+1=", "x:=3", "x="])));
        let shown: Vec<_> = first.blocks.iter().map(|b| &calc.outcomes[&b.id]).collect();
        assert_eq!(value(shown[0]), "2.000");
        assert_eq!(shown[1..], [&Outcome::Pending, &Outcome::Pending]);
        // Other default units change every result.
        let mut us = first.clone();
        us.settings.units = radium_core::calc::UnitSystem::UsCustomary;
        calc.start(Input::new(&us));
        assert!(calc.outcomes.values().all(|o| *o == Outcome::Pending));
    }

    #[test]
    fn rel_02_a_lost_thread_is_reported_and_replaced() {
        let mut calc = CalcThread::new(&egui::Context::default());
        let first = doc(&["1+1="]);
        settled(&mut calc, &first);
        calc.fail();
        assert!(matches!(
            calc.outcomes[&first.blocks[0].id],
            Outcome::Error(_)
        ));
        assert_eq!(value(&settled(&mut calc, &doc(&["1+2="]))[0]), "3.000");
    }

    #[test]
    fn sec_05_the_deepest_expression_fits_the_stack() {
        let mut calc = CalcThread::new(&egui::Context::default());
        let deep = |open: &str, close: &str| format!("{}1{}=", open.repeat(64), close.repeat(64));
        let lines = [deep("(", ")"), deep("√(", ")"), deep("abs(", ")")];
        let shown = settled(&mut calc, &doc(&lines.each_ref().map(String::as_str)));
        for outcome in shown {
            assert_eq!(value(&outcome), "1.000");
        }
    }

    /// Functions that call each other, each with the deepest body that is allowed.
    #[test]
    fn sec_05_nested_calls_fit_the_stack() {
        let body = |inner: &str| format!("{}{inner}{}", "-(1+2*".repeat(60), ")^1".repeat(60));
        let mut lines = vec![format!("f_0(x):={}", body("x"))];
        lines.extend((1..20).map(|i| format!("f_{i}(x):={}", body(&format!("f_{}(x)", i - 1)))));
        lines.extend((0..20).map(|i| format!("f_{i}(1)=")));
        // Sums inside each other take more stack for each step.
        lines.push(format!("{}1{}=", "∑(i;1;1;".repeat(60), ")".repeat(60)));
        lines.push(format!(
            "g(x):={}x{}",
            "∑(i;1;1;".repeat(60),
            ")".repeat(60)
        ));
        lines.extend((0..30).map(|_| "h(x):=g(g(x))".to_owned()));
        lines.push("∫(x;0;1;h(root(t-f_0(x),t,-1e99,1e99)))=".to_owned());
        let lines: Vec<_> = lines.iter().map(String::as_str).collect();
        let mut calc = CalcThread::new(&egui::Context::default());
        let shown = settled(&mut calc, &doc(&lines));
        assert!(matches!(shown[20], Outcome::Value(_)), "{:?}", shown[20]);
        let last = value(&shown[39]);
        assert!(last.contains("nested too deep"), "{last}");
    }
}
