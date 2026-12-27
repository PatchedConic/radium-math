//! Undo and redo (EDT-03). Each step is a whole earlier state. Blocks are
//! shared between states, so a step costs little memory, and one mechanism
//! covers every kind of edit.

use std::collections::VecDeque;

use super::shortcut::converted;
use super::{Action, State, apply};

/// Older steps are forgotten.
const MAX_STEPS: usize = 1000;

/// Neighboring edits of the same group are undone together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Group {
    /// Typing up to the end of a word and the spaces after it.
    Typing {
        after_space: bool,
    },
    Deleting {
        forward: bool,
    },
    Alone,
}

#[derive(Debug, Clone)]
pub struct History {
    present: State,
    past: VecDeque<State>,
    future: Vec<State>,
    group: Group,
}

impl History {
    pub fn new(state: State) -> History {
        History {
            present: state,
            past: VecDeque::new(),
            future: Vec::new(),
            group: Group::Alone,
        }
    }

    pub fn state(&self) -> &State {
        &self.present
    }

    pub fn act(&mut self, action: Action) {
        let group = match &action {
            Action::Type(text) if self.present.selection.is_empty() => Group::Typing {
                after_space: text.ends_with(char::is_whitespace),
            },
            Action::Delete {
                forward,
                word: false,
            } if self.present.selection.is_empty() => Group::Deleting { forward: *forward },
            _ => Group::Alone,
        };
        let joins = match (self.group, group) {
            // The first letter of the next word starts a new step.
            (
                Group::Typing {
                    after_space: before,
                },
                Group::Typing { after_space: now },
            ) => now || !before,
            (Group::Deleting { forward: before }, Group::Deleting { forward: now }) => {
                before == now
            }
            _ => false,
        };
        let typed = match &action {
            Action::Type(text) => Some(text.clone()),
            _ => None,
        };
        let next = apply(&self.present, action);
        let changed = self.replace(next, joins);
        // Without a step of its own, there is nothing for the next edit to join.
        self.group = if changed { group } else { Group::Alone };
        if let Some(next) = typed.and_then(|typed| converted(&self.present, &typed)) {
            self.replace(next, false);
            self.group = Group::Alone;
        }
    }

    /// Moves to a new state. Only a change of the document is a step to undo.
    /// Returns whether it changed.
    fn replace(&mut self, next: State, joins: bool) -> bool {
        let before = std::mem::replace(&mut self.present, next);
        if before.doc == self.present.doc {
            return false;
        }
        self.future.clear();
        if !joins {
            self.past.push_back(before);
            if self.past.len() > MAX_STEPS {
                self.past.pop_front();
            }
        }
        true
    }

    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    pub fn undo(&mut self) {
        if let Some(state) = self.past.pop_back() {
            let undone = std::mem::replace(&mut self.present, state);
            self.future.push(undone);
        }
        self.group = Group::Alone;
    }

    pub fn redo(&mut self) {
        if let Some(state) = self.future.pop() {
            let before = std::mem::replace(&mut self.present, state);
            self.past.push_back(before);
        }
        self.group = Group::Alone;
    }
}
