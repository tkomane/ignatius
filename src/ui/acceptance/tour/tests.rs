//! Scripted tours of the workbench, recorded for the README.
//!
//! A tour presses real keys. Every key goes through [`Keymap::resolve`] into
//! the reducer, exactly as the runtime does it, and the frame that follows is
//! the buffer the renderer draws. The keycap a recording shows is the key that
//! was resolved, so a recording cannot advertise a key the build does not bind.
//! Server answers are synthetic messages, because a recording must be the same
//! on every machine.

use super::{CurtainPadding, MotionSequence, buffer_to_string, showcase_base_model, surface};
use crate::app::model::Model;
use crate::app::{Action, Effect, Message, update};
use crate::config::ThemeChoice;
use crate::ui::keymap::{CHORDS, Keymap, parse_key};
use crossterm::event::KeyEvent;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use std::time::Duration;

/// Smaller than the still showcase, so the text stays readable at the width a
/// README is given.
pub(super) const TOUR_AREA: Rect = Rect::new(0, 0, 104, 30);

/// The longest a tour may run before it loops.
pub(super) const TOUR_BUDGET: Duration = Duration::from_secs(20);

pub(super) struct Tour {
    pub(super) model: Model,
    keymap: Keymap,
    sequence: MotionSequence,
    keys: Option<String>,
}

impl Tour {
    /// Starts a recording of `model`. `name` is the output file name, `studio`
    /// picks the window chrome palette and `title` is set in the title bar.
    pub(super) fn new(
        name: &'static str,
        studio: &'static str,
        title: &'static str,
        subtitle: &'static str,
        mut model: Model,
    ) -> Self {
        model.size = (TOUR_AREA.width, TOUR_AREA.height);
        model.motion.enable();
        Self {
            model,
            keymap: Keymap::new(),
            sequence: MotionSequence::for_tour(name, studio, title, subtitle),
            keys: None,
        }
    }

    /// The atelier showcase workbench, on a development connection or one
    /// marked production.
    pub(super) fn workbench(production: bool) -> Model {
        if production {
            showcase_base_model(ThemeChoice::Atelier)
        } else {
            super::showcase_development_model(ThemeChoice::Atelier)
        }
    }

    /// The buffer the build draws for the model as it is now.
    pub(super) fn buffer(&self) -> Buffer {
        render_tour(&self.model)
    }

    /// The words on screen now.
    pub(super) fn text(&self) -> String {
        buffer_to_string(&self.buffer())
    }

    /// Fails the recording, with the screen, when `needle` is not on it.
    pub(super) fn expect(&self, needle: &str) {
        let text = self.text();
        assert!(
            text.contains(needle),
            "{} expected {needle:?} on screen:\n{text}",
            self.sequence.name
        );
    }

    /// Holds the current screen for `ms`.
    pub(super) fn hold(&mut self, ms: u32) {
        let buf = self.buffer();
        self.sequence.push_buffer(buf, ms, None, self.keys.clone());
    }

    /// Marks the latest frame as the still a reduced-motion reader sees.
    pub(super) fn poster(&mut self) {
        self.sequence.mark_poster();
    }

    /// Delivers a message, as the runtime does for a server answer.
    pub(super) fn send(&mut self, message: Message) -> Vec<Effect> {
        update(&mut self.model, message)
    }

    /// Presses one key, written as in the configuration file (`ctrl+p`,
    /// `down`, `enter`), and shows its keycap. Records nothing by itself.
    pub(super) fn press(&mut self, key: &str) -> Vec<Effect> {
        let action = self.resolve(key);
        self.keys = Some(keycap(key));
        self.send(Message::Action(action))
    }

    /// Presses `Ctrl+K`, shows the chord guide for `guide_ms` (zero to skip
    /// it), then presses `second`.
    pub(super) fn chord(&mut self, second: char, guide_ms: u32) -> Vec<Effect> {
        assert!(
            CHORDS.iter().any(|(key, _, _)| *key == second),
            "Ctrl+K {second} is not a chord this build binds"
        );
        self.press("ctrl+k");
        if guide_ms > 0 {
            self.hold(guide_ms);
        }
        let name = if second == ' ' {
            "Space".to_owned()
        } else {
            second.to_string()
        };
        self.keys = Some(format!("Ctrl+K {name}"));
        self.send(Message::Action(Action::Insert(second)))
    }

    /// Types `text` one key at a time, holding each character for `ms`.
    pub(super) fn type_text(&mut self, text: &str, ms: u32) {
        self.keys = None;
        for ch in text.chars() {
            let effects = if ch == '\n' {
                let action = self.resolve("enter");
                self.send(Message::Action(action))
            } else {
                self.send(Message::Action(Action::Insert(ch)))
            };
            assert!(
                effects.is_empty(),
                "typing {ch:?} started work: {effects:?}"
            );
            self.hold(ms);
        }
    }

    /// Takes the keycap off the title bar.
    pub(super) fn clear_keys(&mut self) {
        self.keys = None;
    }

    /// Plays whatever transition is running to its end at the runtime's own
    /// frame rate. Returns how many frames it drew.
    pub(super) fn animate(&mut self) -> usize {
        // A theme switch paints the old palette beside the new one; the
        // window padding follows the same edge.
        let incoming = {
            let mut settled = self.model.clone();
            settled.motion.settle();
            surface(&render_tour(&settled))
        };
        let mut frames = 0;
        while self.model.motion().is_active() {
            let curtain = self
                .model
                .motion()
                .theme_curtain()
                .and_then(|(old, progress)| {
                    let column = (0..TOUR_AREA.width)
                        .filter(|col| {
                            crate::ui::motion::curtain_shows_incoming(
                                *col,
                                TOUR_AREA.width,
                                progress,
                            )
                        })
                        .count() as u16;
                    (column < TOUR_AREA.width).then(|| {
                        let mut before = self.model.clone();
                        before.motion.settle();
                        before.presentation.theme = old.clone();
                        CurtainPadding {
                            column,
                            incoming,
                            outgoing: surface(&render_tour(&before)),
                        }
                    })
                });
            let buf = self.buffer();
            self.sequence
                .push_buffer(buf, 33, curtain, self.keys.clone());
            frames += 1;
            self.send(Message::MotionFrame {
                elapsed: crate::ui::motion::FRAME_INTERVAL,
            });
        }
        frames
    }

    pub(super) fn finish(self) -> MotionSequence {
        self.sequence
    }

    fn resolve(&self, key: &str) -> Action {
        let (code, modifiers) = parse_key(key).unwrap_or_else(|err| panic!("{err}"));
        self.keymap
            .resolve(&KeyEvent::new(code, modifiers))
            .unwrap_or_else(|| panic!("{key:?} does nothing in this build"))
    }
}

pub(super) fn render_tour(model: &Model) -> Buffer {
    let mut buf = Buffer::empty(TOUR_AREA);
    crate::ui::render(model, &Keymap::new(), TOUR_AREA, &mut buf);
    buf
}

/// `ctrl+shift+f` as the documentation writes it: `Ctrl+Shift+F`.
fn keycap(key: &str) -> String {
    key.split('+')
        .map(|part| {
            let mut chars = part.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_uppercase().collect::<String>() + chars.as_str()
            })
        })
        .collect::<Vec<_>>()
        .join("+")
}
