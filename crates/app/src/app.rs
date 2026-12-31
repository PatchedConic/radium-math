//! The window: menus, the document, and what connects them.

use std::path::PathBuf;

use eframe::egui::{
    self, Align, Button, CentralPanel, ComboBox, Frame, Layout, Panel, RichText, Theme,
    ViewportCommand,
};
use radium_core::calc::Outcome;
use radium_core::calc::notes::Problems;
use radium_core::doc::{Document, Inline};
use radium_core::edit::{Action, History, Mark, State, TextKind};
use radium_core::numbering::{broken_references, targets};

use crate::calc_thread::CalcThread;
use crate::canvas::Canvas;
use crate::check_list;
use crate::commands::{Command, Entry, KINDS, MENUS, TOOLBAR, TOOLBAR_END, entry_for};
use crate::comment_dialog::CommentDialog;
use crate::dialogs;
use crate::export::{Export, Step};
use crate::files;
use crate::image_dialog::ImageDialog;
use crate::info_dialog::InfoDialog;
use crate::inline_dialog::InlineDialog;
use crate::links::{self, Answer, LinkDialog, Opener};
use crate::number_dialog::NumberDialog;
use crate::numbering_dialog::NumberingDialog;
use crate::page_dialog::PageDialog;
use crate::page_thread::PageThread;
use crate::preview::Preview;
use crate::recovery::Recovery;
use crate::reference_dialog::ReferenceDialog;
use crate::session::{Session, Update};
use crate::theme_dialog::ThemeDialog;

/// The width of the list of checks. A new window has room for it beside the page.
const CHECKS_WIDTH: f32 = 220.0;

pub struct RadiumApp {
    context: egui::Context,
    history: History,
    canvas: Canvas,
    calculation: CalcThread,
    pages: PageThread,
    /// Shown in place of the canvas.
    preview: Option<Preview>,
    export: Export,
    session: Session,
    recovery: Recovery,
    link_dialog: Option<LinkDialog>,
    number_dialog: Option<NumberDialog>,
    inline_dialog: Option<InlineDialog>,
    reference_dialog: Option<ReferenceDialog>,
    numbering_dialog: Option<NumberingDialog>,
    comment_dialog: Option<CommentDialog>,
    image_dialog: Option<ImageDialog>,
    page_dialog: Option<PageDialog>,
    info_dialog: Option<InfoDialog>,
    theme_dialog: Option<ThemeDialog>,
    /// Whether the list of checks is on screen.
    shows_checks: bool,
    open_link: Opener,
}

impl RadiumApp {
    /// Starts with a new document, or with `file`.
    pub fn new(context: &egui::Context, file: Option<PathBuf>, recovery: Recovery) -> RadiumApp {
        // The document is dark text on white paper, so the controls match it.
        context.set_theme(Theme::Light);
        let doc = Document::default();
        let mut app = RadiumApp {
            context: context.clone(),
            session: Session::new(&doc, Box::new(dialogs::show)),
            history: History::new(State::new(doc)),
            canvas: Canvas::new(),
            calculation: CalcThread::new(context),
            pages: PageThread::new(context),
            preview: None,
            export: Export::None,
            recovery,
            link_dialog: None,
            number_dialog: None,
            inline_dialog: None,
            reference_dialog: None,
            numbering_dialog: None,
            comment_dialog: None,
            image_dialog: None,
            page_dialog: None,
            info_dialog: None,
            theme_dialog: None,
            shows_checks: false,
            open_link: Box::new(links::open),
        };
        if let Some(file) = file {
            let update = app.session.open_path(file, &mut app.history);
            app.apply(update);
        }
        app
    }

    fn apply(&mut self, update: Update) {
        if update.is_replaced {
            self.preview = None;
            self.canvas.reset();
        }
        if let Some(message) = update.message {
            self.canvas.notify(message);
        }
        if let Some(path) = update.image {
            let image = files::open_image(&path, &self.history.state().doc.design);
            self.canvas.insert_image(&mut self.history, image);
        }
        if let Some(path) = update.export
            && let Some(paged) = self.export.take_pages()
        {
            let pages = paged.pages.len();
            let written = paged.pages.pdf().and_then(|pdf| files::export(&pdf, &path));
            let name = files::name(&path);
            self.canvas.notify(match written {
                Ok(()) if pages == 1 => format!("1 page was exported to {name}."),
                Ok(()) => format!("{pages} pages were exported to {name}."),
                Err(message) => message,
            });
        }
    }

    /// Takes an export one step further.
    fn update_export(&mut self) {
        let outcomes = self.calculation.outcomes();
        let doc = &self.history.state().doc;
        let problems = || Problems {
            broken_references: broken_references(doc),
            excluded: doc.blocks.iter().filter(|b| b.is_excluded).count(),
            ..Problems::of(outcomes.values())
        };
        match self.export.update(&self.context, &self.pages, problems) {
            Step::Nothing => {}
            Step::Tell(message) => self.canvas.notify(message),
            Step::ChooseFile => {
                let update = self.session.choose_export();
                self.apply(update);
                self.context.request_repaint();
            }
        }
    }

    /// Inserts image files dropped on the window (IMG-01).
    fn take_dropped(&mut self) {
        let dropped = self.context.input(|input| input.raw.dropped_files.clone());
        // A question in front of the document comes first.
        if self.is_asking() {
            return;
        }
        for file in dropped {
            let image = files::open_image(file.path(), &self.history.state().doc.design);
            let failed = image.is_err();
            self.canvas.insert_image(&mut self.history, image);
            self.canvas.take_focus();
            // The next image would remove the message.
            if failed {
                break;
            }
        }
    }

    fn run(&mut self, command: Command) {
        self.canvas.take_focus();
        if self.canvas.run(&mut self.history, command) {
            return;
        }
        let history = &mut self.history;
        let update = match command {
            Command::New => self.session.new_document(history),
            Command::Open => self.session.open(history),
            Command::Save => self.session.save(&history.state().doc),
            Command::SaveAs => self.session.save_as(),
            Command::Tutorial => self.session.tutorial(history),
            Command::Quit => self.session.quit(history),
            Command::EditLink => {
                self.link_dialog = Some(LinkDialog::new(history.state().link()));
                Update::default()
            }
            Command::EditInline => {
                self.inline_dialog = Some(InlineDialog::new(history.state().inline()));
                Update::default()
            }
            Command::EditReference => {
                let state = history.state();
                let current = match state.inline() {
                    Some(Inline::Reference(id)) => Some(*id),
                    Some(Inline::Math(_) | Inline::Value(_)) | None => None,
                };
                let targets = targets(&state.doc);
                self.reference_dialog = Some(ReferenceDialog::new(targets, current));
                Update::default()
            }
            Command::EditComment => {
                let comment = history.state().focus_kind().comment();
                self.comment_dialog = comment.map(CommentDialog::new);
                Update::default()
            }
            Command::Numbering => {
                let numbering = history.state().doc.design.numbering;
                self.numbering_dialog = Some(NumberingDialog::new(numbering));
                Update::default()
            }
            Command::OpenLink => Update {
                message: history
                    .state()
                    .link()
                    .and_then(|address| (self.open_link)(address).err()),
                ..Update::default()
            },
            Command::InsertImage => self.session.choose_image(),
            Command::ImageStyle => {
                let image = history.state().focus_kind().image();
                self.image_dialog = image.map(|(_, style)| ImageDialog::new(*style));
                Update::default()
            }
            Command::Numbers => {
                let numbers = history.state().doc.settings.numbers;
                self.number_dialog = Some(NumberDialog::for_document(numbers));
                Update::default()
            }
            Command::Export => {
                self.export = Export::Waiting;
                Update::default()
            }
            Command::Preview => {
                self.preview = match self.preview {
                    Some(_) => None,
                    None => {
                        let state = history.state();
                        let block = &state.doc.blocks[state.selection.focus.block];
                        Some(Preview::new(block.id))
                    }
                };
                Update::default()
            }
            Command::Info => {
                self.info_dialog = Some(InfoDialog::new(&history.state().doc.info));
                Update::default()
            }
            Command::PageSetup => {
                self.page_dialog = Some(PageDialog::new(history.state().doc.design.page));
                Update::default()
            }
            Command::Theme => {
                self.theme_dialog = Some(ThemeDialog::new(history.state().doc.design.theme));
                Update::default()
            }
            Command::Checks => {
                self.shows_checks = !self.shows_checks;
                Update::default()
            }
            Command::BlockNumbers => {
                let state = history.state();
                let own = state.math_style().and_then(|style| style.numbers);
                let shared = state.doc.settings.numbers;
                self.number_dialog = Some(NumberDialog::for_block(own, shared));
                Update::default()
            }
            Command::Paste => {
                // The text arrives as an event in the next frame.
                let request = ViewportCommand::RequestPaste;
                self.context.send_viewport_cmd(request);
                Update::default()
            }
            // The canvas has done these.
            Command::Undo
            | Command::Redo
            | Command::Cut
            | Command::Copy
            | Command::SelectAll
            | Command::Mark(_)
            | Command::Kind(_)
            | Command::Indent { .. }
            | Command::InsertMath
            | Command::InsertTemplate(_)
            | Command::Units(_)
            | Command::ShowWork
            | Command::NumberEquation
            | Command::PageBreak
            | Command::Collapse
            | Command::Exclude
            | Command::MoveBlocks { .. }
            | Command::DeleteBlocks => Update::default(),
        };
        self.apply(update);
        // The session works on the next frame.
        self.context.request_repaint();
    }

    fn is_enabled(&self, command: Command) -> bool {
        if self.preview.is_some() && !works_in_preview(command) {
            return false;
        }
        match command {
            Command::Undo => self.history.can_undo(),
            Command::Redo => self.history.can_redo(),
            Command::Cut | Command::Copy => self.history.state().can_copy(),
            Command::ImageStyle => self.history.state().focus_kind().image().is_some(),
            Command::EditLink | Command::EditInline | Command::EditReference => {
                self.history.state().focus_kind().text().is_some()
            }
            Command::OpenLink => self.history.state().link().is_some(),
            Command::BlockNumbers | Command::ShowWork | Command::EditComment => {
                self.history.state().math_style().is_some()
            }
            Command::NumberEquation => {
                let state = self.history.state();
                state.doc.design.numbering.equations && state.math_style().is_some()
            }
            Command::New
            | Command::Open
            | Command::Save
            | Command::SaveAs
            | Command::Tutorial
            | Command::Quit
            | Command::Paste
            | Command::SelectAll
            | Command::Mark(_)
            | Command::Kind(_)
            | Command::Indent { .. }
            | Command::InsertMath
            | Command::InsertTemplate(_)
            | Command::InsertImage
            | Command::Units(_)
            | Command::Numbers
            | Command::Numbering
            | Command::PageSetup
            | Command::Info
            | Command::Theme
            | Command::Checks
            | Command::Preview
            | Command::Export
            | Command::PageBreak
            | Command::Collapse
            | Command::Exclude
            | Command::MoveBlocks { .. }
            | Command::DeleteBlocks => true,
        }
    }

    /// True for a format that the text at the caret has, or a setting that the
    /// document has.
    fn is_on(&self, command: Command) -> bool {
        let state = self.history.state();
        match command {
            Command::Mark(mark) => state.has_mark(mark),
            Command::Kind(kind) => TextKind::of(state.focus_kind()) == Some(kind),
            Command::EditLink => state.link().is_some(),
            Command::Units(units) => state.doc.settings.units == units,
            Command::Checks => self.shows_checks,
            Command::Preview => self.preview.is_some(),
            Command::PageBreak => state.is_at_page_break(),
            Command::Collapse => state
                .section()
                .is_some_and(|heading| state.doc.blocks[heading].is_collapsed),
            Command::Exclude => state.is_excluded(),
            Command::ShowWork => state.math_style().is_some_and(|style| style.show_work),
            Command::NumberEquation => {
                let is_on = state.doc.design.numbering.equations;
                is_on && state.math_style().is_some_and(|style| !style.is_unnumbered)
            }
            Command::BlockNumbers => state
                .math_style()
                .is_some_and(|style| style.numbers.is_some()),
            Command::New
            | Command::Open
            | Command::Save
            | Command::SaveAs
            | Command::Tutorial
            | Command::Quit
            | Command::Undo
            | Command::Redo
            | Command::Cut
            | Command::Copy
            | Command::Paste
            | Command::SelectAll
            | Command::Export
            | Command::Indent { .. }
            | Command::InsertMath
            | Command::InsertTemplate(_)
            | Command::InsertImage
            | Command::ImageStyle
            | Command::EditInline
            | Command::EditReference
            | Command::EditComment
            | Command::OpenLink
            | Command::Numbers
            | Command::Numbering
            | Command::PageSetup
            | Command::Info
            | Command::Theme
            | Command::MoveBlocks { .. }
            | Command::DeleteBlocks => false,
        }
    }

    fn show_toolbar(&self, ui: &mut egui::Ui) -> Option<Command> {
        let mut chosen = None;
        ui.horizontal(|ui| {
            let name = |command| entry_for(command).map_or("", |entry| entry.name);
            let current = KINDS
                .into_iter()
                .find(|kind| self.is_on(Command::Kind(*kind)));
            // In a list or in math there is no name to show.
            ComboBox::from_id_salt("kind")
                .selected_text(current.map_or("", |kind| name(Command::Kind(kind))))
                .show_ui(ui, |ui| {
                    for kind in KINDS {
                        let command = Command::Kind(kind);
                        let is_on = current == Some(kind);
                        if ui.selectable_label(is_on, name(command)).clicked() {
                            chosen = Some(command);
                        }
                    }
                });
            for group in TOOLBAR {
                ui.separator();
                for (command, label) in *group {
                    let mut label = RichText::new(*label);
                    if *command == Command::Mark(Mark::Bold) {
                        label = label.strong();
                    } else if *command == Command::Mark(Mark::Italic) {
                        label = label.italics();
                    } else if *command == Command::Mark(Mark::Underline) {
                        label = label.underline();
                    }
                    if self.show_button(ui, *command, label) {
                        chosen = Some(*command);
                    }
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                for (command, label) in TOOLBAR_END {
                    if self.show_button(ui, command, label.into()) {
                        chosen = Some(command);
                    }
                }
            });
        });
        chosen
    }

    /// A button of the toolbar. True if it was clicked.
    fn show_button(&self, ui: &mut egui::Ui, command: Command, label: RichText) -> bool {
        let button = Button::selectable(self.is_on(command), label);
        let mut response = ui.add_enabled(self.is_enabled(command), button);
        if let Some(entry) = entry_for(command) {
            let keys = keys_for(ui, entry);
            response = response.on_hover_text(format!("{} ({keys})", entry.name));
        }
        response.clicked()
    }

    /// The address of the link at the caret, so that the user sees it before
    /// opening it (SEC-09).
    fn show_link(&self, ui: &mut egui::Ui) -> Option<Command> {
        if self.preview.is_some() {
            return None;
        }
        let address = self.history.state().link()?.to_owned();
        let mut chosen = None;
        Panel::bottom("link").show(ui, |ui| {
            ui.horizontal(|ui| {
                for (command, text) in [(Command::OpenLink, "Open"), (Command::EditLink, "Change")]
                {
                    if ui.button(text).clicked() {
                        chosen = Some(command);
                    }
                }
                ui.label(address);
            });
        });
        chosen
    }

    fn show_link_dialog(&mut self) {
        let answer = self
            .link_dialog
            .as_mut()
            .and_then(|d| d.show(&self.context));
        let Some(answer) = answer else { return };
        self.link_dialog = None;
        match answer {
            Answer::Set(address) => self.canvas.act(&mut self.history, Action::SetLink(address)),
            Answer::Cancel => {}
        }
    }

    fn show_number_dialog(&mut self) {
        let dialog = self.number_dialog.as_mut();
        let Some(answer) = dialog.and_then(|d| d.show(&self.context)) else {
            return;
        };
        self.number_dialog = None;
        if let Some(action) = answer {
            self.canvas.act(&mut self.history, action);
        }
    }

    fn show_inline_dialog(&mut self) {
        let dialog = self.inline_dialog.as_mut();
        let Some(answer) = dialog.and_then(|d| d.show(&self.context)) else {
            return;
        };
        self.inline_dialog = None;
        if let Some(inline) = answer {
            self.canvas
                .act(&mut self.history, Action::SetInline(inline));
        }
    }

    fn show_reference_dialog(&mut self) {
        let dialog = self.reference_dialog.as_mut();
        let Some(answer) = dialog.and_then(|d| d.show(&self.context)) else {
            return;
        };
        self.reference_dialog = None;
        if let Some(action) = answer {
            self.canvas.act(&mut self.history, action);
        }
    }

    fn show_numbering_dialog(&mut self) {
        let dialog = self.numbering_dialog.as_mut();
        let Some(answer) = dialog.and_then(|d| d.show(&self.context)) else {
            return;
        };
        self.numbering_dialog = None;
        if let Some(action) = answer {
            self.canvas.act(&mut self.history, action);
        }
    }

    fn show_comment_dialog(&mut self) {
        let dialog = self.comment_dialog.as_mut();
        let Some(answer) = dialog.and_then(|d| d.show(&self.context)) else {
            return;
        };
        self.comment_dialog = None;
        if let Some(action) = answer {
            self.canvas.act(&mut self.history, action);
        }
    }

    fn show_image_dialog(&mut self) {
        let dialog = self.image_dialog.as_mut();
        let Some(answer) = dialog.and_then(|d| d.show(&self.context)) else {
            return;
        };
        self.image_dialog = None;
        if let Some(action) = answer {
            self.canvas.act(&mut self.history, action);
        }
    }

    fn show_page_dialog(&mut self) {
        let dialog = self.page_dialog.as_mut();
        let Some(answer) = dialog.and_then(|d| d.show(&self.context)) else {
            return;
        };
        self.page_dialog = None;
        if let Some(action) = answer {
            self.canvas.act(&mut self.history, action);
        }
    }

    fn show_info_dialog(&mut self) {
        let dialog = self.info_dialog.as_mut();
        let Some(answer) = dialog.and_then(|d| d.show(&self.context)) else {
            return;
        };
        self.info_dialog = None;
        if let Some(action) = answer {
            self.canvas.act(&mut self.history, action);
        }
    }

    fn show_theme_dialog(&mut self) {
        let dialog = self.theme_dialog.as_mut();
        let Some(answer) = dialog.and_then(|d| d.show(&self.context)) else {
            return;
        };
        self.theme_dialog = None;
        if let Some(action) = answer {
            self.canvas.act(&mut self.history, action);
        }
    }

    /// The math, live value or reference at the caret, which cannot be edited in the
    /// text, and why a value is missing.
    fn show_inline(&self, ui: &mut egui::Ui) -> Option<Command> {
        if self.preview.is_some() {
            return None;
        }
        let state = self.history.state();
        let mut change = Command::EditInline;
        let text = match state.inline()? {
            Inline::Math(row) => row.to_string(),
            Inline::Reference(id) => {
                change = Command::EditReference;
                match targets(&state.doc).into_iter().find(|t| t.id == *id) {
                    Some(target) => format!("{}: {}", target.name, target.text),
                    None => "This leads to something that has no number, or is gone.".to_owned(),
                }
            }
            Inline::Value(name) => {
                let id = state.doc.blocks[state.selection.focus.block].id;
                let values = match self.calculation.outcomes().get(&id) {
                    Some(Outcome::Live(values)) => values.as_slice(),
                    _ => &[],
                };
                match values.iter().find(|(other, _)| other == name) {
                    Some((_, Ok(value))) => format!("{{{name}}}, the value of {name}: {value}"),
                    Some((_, Err(message))) => format!("{{{name}}}: {message}"),
                    None => format!("{{{name}}}"),
                }
            }
        };
        let mut chosen = None;
        Panel::bottom("inline").show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui.button("Change").clicked() {
                    chosen = Some(change);
                }
                ui.label(text);
            });
        });
        chosen
    }

    fn show_menus(&mut self, ui: &mut egui::Ui) -> Option<Command> {
        let mut chosen = None;
        egui::MenuBar::new().ui(ui, |ui| {
            for menu in &MENUS {
                ui.menu_button(menu.title, |ui| {
                    for (i, group) in menu.groups.iter().enumerate() {
                        if i > 0 {
                            ui.separator();
                        }
                        for entry in *group {
                            let button = Button::selectable(self.is_on(entry.command), entry.name)
                                .shortcut_text(keys_for(ui, entry));
                            let enabled = self.is_enabled(entry.command);
                            if ui.add_enabled(enabled, button).clicked() {
                                chosen = Some(entry.command);
                                ui.close();
                            }
                        }
                    }
                });
            }
        });
        chosen
    }
}

impl eframe::App for RadiumApp {
    /// Runs before `ui`, and also while the window is hidden.
    fn logic(&mut self, _context: &egui::Context, _frame: &mut eframe::Frame) {
        self.keep_copy();
    }

    fn on_exit(&mut self) {
        self.close();
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.show(ui, Some(frame));
    }
}

impl RadiumApp {
    /// Keeps the copy for a crash up to date.
    fn keep_copy(&mut self) {
        let doc = &self.history.state().doc;
        let message = self.recovery.update(
            &self.context,
            doc,
            self.session.is_modified(doc),
            self.session.path(),
        );
        if let Some(message) = message {
            self.canvas.notify(message);
        }
    }

    fn close(&mut self) {
        let doc = &self.history.state().doc;
        let is_lost = self.session.is_modified(doc) && !self.session.may_quit();
        self.recovery
            .close(is_lost.then_some((doc, self.session.path())));
    }

    fn is_asking(&self) -> bool {
        self.recovery.is_asking()
            || self.session.is_asking()
            || self.export.is_asking()
            || self.link_dialog.is_some()
            || self.number_dialog.is_some()
            || self.inline_dialog.is_some()
            || self.reference_dialog.is_some()
            || self.numbering_dialog.is_some()
            || self.comment_dialog.is_some()
            || self.image_dialog.is_some()
            || self.page_dialog.is_some()
            || self.info_dialog.is_some()
            || self.theme_dialog.is_some()
    }

    /// Shows everything in the window. Tests call this without a window.
    fn show(&mut self, ui: &mut egui::Ui, frame: Option<&eframe::Frame>) {
        let was_asking = self.is_asking();
        let update = self.session.update(&self.context, frame, &mut self.history);
        self.apply(update);
        match self.recovery.show_question(&self.context) {
            Some(Ok(restored)) => {
                let update = self.session.restore(restored, &mut self.history);
                self.apply(update);
            }
            Some(Err(message)) => self.canvas.notify(message),
            None => {}
        }
        self.show_link_dialog();
        self.show_number_dialog();
        self.show_inline_dialog();
        self.show_reference_dialog();
        self.show_numbering_dialog();
        self.show_comment_dialog();
        self.show_image_dialog();
        self.show_page_dialog();
        self.show_info_dialog();
        self.show_theme_dialog();
        self.update_export();
        self.take_dropped();
        if was_asking && !self.is_asking() {
            self.canvas.take_focus();
        }
        let from_menu = Panel::top("menus").show(ui, |ui| self.show_menus(ui)).inner;
        let from_toolbar = Panel::top("toolbar")
            .show(ui, |ui| self.show_toolbar(ui))
            .inner;
        let from_link = self.show_link(ui);
        let from_inline = self.show_inline(ui);
        for command in [from_menu, from_toolbar, from_link, from_inline]
            .into_iter()
            .flatten()
        {
            self.run(command);
        }
        if let Some(message) = self.canvas.notice().map(str::to_owned) {
            Panel::bottom("notice").show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui.button("Dismiss").clicked() {
                        self.canvas.dismiss_notice();
                    }
                    ui.label(message);
                });
            });
        }
        if self.shows_checks {
            let panel = Panel::right("checks").default_size(CHECKS_WIDTH);
            let doc = &self.history.state().doc;
            let list = |ui: &mut egui::Ui| check_list::show(ui, doc, self.calculation.outcomes());
            if let Some(block) = panel.show(ui, list).inner {
                self.preview = None;
                self.canvas.go_to_block(&mut self.history, block);
            }
        }
        CentralPanel::default().frame(Frame::NONE).show(ui, |ui| {
            if self.is_asking() {
                self.canvas.leave_focus(ui);
            } else if let Some(preview) = &mut self.preview {
                self.canvas.leave_focus(ui);
                for command in preview.handle_input(ui) {
                    if self.is_enabled(command) {
                        self.run(command);
                    }
                }
            } else {
                self.canvas
                    .handle_input(ui, &mut self.history, self.calculation.outcomes());
            }
            for command in self.canvas.take_requests() {
                self.run(command);
            }
            let doc = &self.history.state().doc;
            self.calculation.update(doc);
            self.pages.update(doc, &self.calculation);
            match &mut self.preview {
                Some(preview) => preview.show(ui, &self.pages),
                None => {
                    let paged = self.pages.paged().map(|paged| &**paged);
                    let outcomes = self.calculation.outcomes();
                    self.canvas.show(ui, &mut self.history, outcomes, paged);
                }
            }
            // The mouse can move blocks too.
            if self.calculation.is_outdated(&self.history.state().doc) {
                ui.ctx().request_repaint();
            }
        });
    }
}

/// True for a command that does not depend on the caret, which the preview does not
/// show.
fn works_in_preview(command: Command) -> bool {
    match command {
        Command::New
        | Command::Open
        | Command::Save
        | Command::SaveAs
        | Command::Tutorial
        | Command::Quit
        | Command::Undo
        | Command::Redo
        | Command::Units(_)
        | Command::Numbers
        | Command::Numbering
        | Command::Preview
        | Command::Export
        | Command::PageSetup
        | Command::Info
        | Command::Theme
        | Command::Checks => true,
        Command::Cut
        | Command::Copy
        | Command::Paste
        | Command::SelectAll
        | Command::Mark(_)
        | Command::Kind(_)
        | Command::Indent { .. }
        | Command::InsertMath
        | Command::InsertTemplate(_)
        | Command::InsertImage
        | Command::ImageStyle
        | Command::EditInline
        | Command::EditReference
        | Command::NumberEquation
        | Command::EditComment
        | Command::EditLink
        | Command::OpenLink
        | Command::ShowWork
        | Command::BlockNumbers
        | Command::PageBreak
        | Command::Collapse
        | Command::Exclude
        | Command::MoveBlocks { .. }
        | Command::DeleteBlocks => false,
    }
}

/// The keys for a menu entry, as text.
fn keys_for(ui: &egui::Ui, entry: &Entry) -> String {
    match (&entry.shortcut, entry.typed) {
        (Some(shortcut), _) => ui.ctx().format_shortcut(shortcut),
        (None, Some(typed)) => typed.to_owned(),
        (None, None) => String::new(),
    }
}

#[cfg(test)]
mod tests;
