//! Setting a link, and opening it in the browser (SEC-09).

use std::process::{Command, Stdio};

use eframe::egui::{self, Id, Key, Modal, TextEdit};
use radium_core::doc::is_link_address;

/// Opens an address. Tests put their own in its place.
pub type Opener = Box<dyn FnMut(&str) -> Result<(), String>>;

/// Hands an address to the default browser, through the program that each
/// operating system has for this. The address is checked again here, because it
/// comes from the document and leaves the app.
pub fn open(address: &str) -> Result<(), String> {
    if !is_link_address(address) {
        return Err("Only http, https and mailto links can be opened.".into());
    }
    // No shell is involved, so nothing in the address has a special meaning.
    let mut command = if cfg!(windows) {
        let mut command = Command::new("rundll32");
        command.arg("url.dll,FileProtocolHandler");
        command
    } else if cfg!(target_os = "macos") {
        Command::new("open")
    } else {
        Command::new("xdg-open")
    };
    let mut child = command
        .arg(address)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("The browser did not start. {error}."))?;
    // An ended program stays in the system's list until somebody waits for it.
    let _ = std::thread::Builder::new()
        .name("browser".into())
        .spawn(move || child.wait());
    Ok(())
}

/// The window to type an address in.
pub struct LinkDialog {
    address: String,
    /// Whether there is a link already.
    is_change: bool,
}

/// How the dialog ended. `Set(None)` removes the link.
#[derive(Debug, PartialEq, Eq)]
pub enum Answer {
    Set(Option<String>),
    Cancel,
}

impl LinkDialog {
    pub fn new(link: Option<&str>) -> LinkDialog {
        LinkDialog {
            address: link.unwrap_or_default().to_owned(),
            is_change: link.is_some(),
        }
    }

    pub fn show(&mut self, context: &egui::Context) -> Option<Answer> {
        let mut answer = None;
        Modal::new(Id::unique("link")).show(context, |ui| {
            ui.heading("Link");
            ui.add_space(8.0);
            let edit = TextEdit::singleline(&mut self.address)
                .hint_text("https://")
                .desired_width(400.0);
            let field = ui.add(edit);
            let address = complete(&self.address);
            ui.add_space(4.0);
            ui.label(match &address {
                Some(address) => address.as_str(),
                None => "An address begins with http:, https: or mailto: and has no spaces.",
            });
            ui.add_space(12.0);
            let is_enter = field.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
            let buttons = ui.horizontal(|ui| {
                let set = ui.add_enabled(address.is_some(), egui::Button::new("Set link"));
                let remove = ui.add_enabled(self.is_change, egui::Button::new("Remove link"));
                [set, remove, ui.button("Cancel")]
            });
            let [set, remove, cancel] = buttons.inner;
            if (set.clicked() || is_enter) && address.is_some() {
                answer = Some(Answer::Set(address));
            } else if remove.clicked() {
                answer = Some(Answer::Set(None));
            } else if cancel.clicked() {
                answer = Some(Answer::Cancel);
            }
            // So that typing can start at once.
            if ![&field, &set, &remove, &cancel]
                .iter()
                .any(|r| r.has_focus())
            {
                field.request_focus();
            }
        });
        let is_escape = context.input(|input| input.key_pressed(Key::Escape));
        answer.or(is_escape.then_some(Answer::Cancel))
    }
}

/// The address that was meant: `example.com` becomes `https://example.com`.
fn complete(typed: &str) -> Option<String> {
    let typed = typed.trim();
    [typed.to_owned(), format!("https://{typed}")]
        .into_iter()
        .enumerate()
        // An address with some other scheme must not become part of a new one.
        .filter(|(i, _)| *i == 0 || !typed.contains(':'))
        .map(|(_, address)| address)
        .find(|address| is_link_address(address))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sec_09_only_web_and_mail_addresses_are_opened() {
        for address in [
            "file:///etc/passwd",
            "--help",
            "calc.exe",
            "https://a b",
            "",
        ] {
            assert!(open(address).is_err(), "{address}");
        }
    }

    #[test]
    fn txt_01_an_address_is_completed() {
        for (typed, expected) in [
            (" example.com/a ", Some("https://example.com/a")),
            ("http://a", Some("http://a")),
            ("mailto:a@b", Some("mailto:a@b")),
            ("file:///a", None),
            ("two words", None),
            ("", None),
        ] {
            assert_eq!(complete(typed).as_deref(), expected, "{typed}");
        }
    }
}
