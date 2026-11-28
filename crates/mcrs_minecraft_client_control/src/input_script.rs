use std::collections::VecDeque;

use bevy_ecs::prelude::*;
use bevy_ecs::system::SystemParam;
use bevy_input::ButtonState;
use bevy_input::keyboard::Key;
use bevy_input::keyboard::KeyCode;
use bevy_input::keyboard::KeyboardInput;
use bevy_input::mouse::MouseButton;
use bevy_input::mouse::MouseButtonInput;
use bevy_input::mouse::MouseScrollUnit;
use bevy_input::mouse::MouseWheel;
use bevy_input::touch::TouchPhase;
use bevy_math::DVec2;
use bevy_window::CursorMoved;
use bevy_window::PrimaryWindow;
use bevy_window::Window;

use crate::chord::Chord;
use crate::key_name;
use crate::request::ClickModifier;

const CLICK_MODIFIER: KeyCode = KeyCode::ShiftLeft;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    Key {
        code: KeyCode,
        state: ButtonState,
    },
    Character {
        character: char,
        state: ButtonState,
    },
    Button {
        button: MouseButton,
        state: ButtonState,
    },
    Move(DVec2),
    Scroll(f32),
    Wait(u32),
}

#[derive(Default)]
pub(crate) struct InputScript {
    steps: VecDeque<Step>,
}

#[derive(SystemParam)]
pub(crate) struct InputWriters<'w, 's> {
    window: Single<'w, 's, (Entity, &'static Window), With<PrimaryWindow>>,
    keyboard: MessageWriter<'w, KeyboardInput>,
    buttons: MessageWriter<'w, MouseButtonInput>,
    wheel: MessageWriter<'w, MouseWheel>,
    cursor: MessageWriter<'w, CursorMoved>,
}

impl InputScript {
    pub(crate) fn is_done(&self) -> bool {
        self.steps.is_empty()
    }

    pub(crate) fn key(&mut self, chord: Chord, frames: u32) {
        self.push_presses(chord);
        self.steps.push_back(Step::Wait(frames.saturating_sub(1)));
        self.release(chord);
    }

    pub(crate) fn press(&mut self, chord: Chord) {
        self.push_presses(chord);
        self.settle();
    }

    fn push_presses(&mut self, chord: Chord) {
        for &code in chord.keys() {
            self.steps.push_back(Step::Key {
                code,
                state: ButtonState::Pressed,
            });
        }
    }

    pub(crate) fn release(&mut self, chord: Chord) {
        for &code in chord.keys().iter().rev() {
            self.steps.push_back(Step::Key {
                code,
                state: ButtonState::Released,
            });
        }
        self.settle();
    }

    pub(crate) fn pointer(&mut self, at: DVec2) {
        self.steps.push_back(Step::Move(at));
        self.settle();
    }

    pub(crate) fn click(&mut self, at: DVec2, button: MouseButton, modifier: ClickModifier) {
        self.steps.push_back(Step::Move(at));
        if modifier == ClickModifier::Shift {
            self.steps.push_back(Step::Key {
                code: CLICK_MODIFIER,
                state: ButtonState::Pressed,
            });
        }
        for state in [ButtonState::Pressed, ButtonState::Released] {
            self.steps.push_back(Step::Button { button, state });
        }
        if modifier == ClickModifier::Shift {
            self.steps.push_back(Step::Key {
                code: CLICK_MODIFIER,
                state: ButtonState::Released,
            });
        }
        self.settle();
    }

    pub(crate) fn scroll(&mut self, notches: f32) {
        self.steps.push_back(Step::Scroll(notches));
        self.settle();
    }

    pub(crate) fn type_text(&mut self, text: &str) {
        for character in text.chars() {
            for state in [ButtonState::Pressed, ButtonState::Released] {
                self.steps.push_back(Step::Character { character, state });
            }
        }
        self.settle();
    }

    fn settle(&mut self) {
        self.steps.push_back(Step::Wait(1));
    }

    pub(crate) fn step(&mut self, writers: &mut InputWriters) {
        while let Some(step) = self.steps.pop_front() {
            match step {
                Step::Wait(0) => continue,
                Step::Wait(frames) => self.steps.push_front(Step::Wait(frames.saturating_sub(1))),
                step => writers.write(step),
            }
            return;
        }
    }
}

impl InputWriters<'_, '_> {
    fn write(&mut self, step: Step) {
        let (window, settings) = *self.window;
        match step {
            Step::Key { code, state } => {
                let logical = key_name::logical_key(code);
                self.keyboard.write(KeyboardInput {
                    key_code: code,
                    logical_key: logical.key,
                    state,
                    text: logical
                        .text
                        .filter(|_| state == ButtonState::Pressed)
                        .map(Into::into),
                    repeat: false,
                    window,
                });
            }
            Step::Character { character, state } => {
                let mut buffer = [0; 4];
                let text: &str = character.encode_utf8(&mut buffer);
                self.keyboard.write(KeyboardInput {
                    key_code: key_name::typed_code(character),
                    logical_key: Key::Character(text.into()),
                    state,
                    text: (state == ButtonState::Pressed).then(|| text.into()),
                    repeat: false,
                    window,
                });
            }
            Step::Button { button, state } => {
                self.buttons.write(MouseButtonInput {
                    button,
                    state,
                    window,
                });
            }
            Step::Move(at) => {
                let logical = at / f64::from(settings.scale_factor());
                self.cursor.write(CursorMoved {
                    window,
                    position: logical.as_vec2(),
                    delta: None,
                });
            }
            Step::Scroll(notches) => {
                self.wheel.write(MouseWheel {
                    unit: MouseScrollUnit::Line,
                    x: 0.0,
                    y: notches,
                    window,
                    phase: TouchPhase::Moved,
                });
            }
            Step::Wait(_) => {}
        }
    }
}
