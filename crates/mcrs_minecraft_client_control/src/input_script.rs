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
use crate::key_name::Shift;
use crate::request::ClickModifier;

const CLICK_MODIFIER: KeyCode = KeyCode::ShiftLeft;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    Key {
        code: KeyCode,
        state: ButtonState,
        shift: Shift,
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

#[derive(Clone, Copy)]
struct HeldKey {
    code: KeyCode,
    shift: Shift,
}

#[derive(Default)]
pub(crate) struct InputScript {
    steps: VecDeque<Step>,
    held: Vec<HeldKey>,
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
            self.push_key(code, ButtonState::Pressed);
        }
    }

    pub(crate) fn release(&mut self, chord: Chord) {
        for &code in chord.keys().iter().rev() {
            self.push_key(code, ButtonState::Released);
        }
        self.settle();
    }

    fn push_key(&mut self, code: KeyCode, state: ButtonState) {
        let current = if self.is_held(KeyCode::ShiftLeft) || self.is_held(KeyCode::ShiftRight) {
            Shift::Down
        } else {
            Shift::Up
        };
        let held = self.held.iter().find(|held| held.code == code).copied();
        match state {
            ButtonState::Pressed => {
                self.steps.push_back(Step::Key {
                    code,
                    state,
                    shift: current,
                });
                if held.is_none() {
                    self.held.push(HeldKey {
                        code,
                        shift: current,
                    });
                }
            }
            ButtonState::Released => {
                let shift = held.map_or(current, |held| held.shift);
                self.steps.push_back(Step::Key { code, state, shift });
                self.held.retain(|held| held.code != code);
            }
        }
    }

    fn is_held(&self, code: KeyCode) -> bool {
        self.held.iter().any(|held| held.code == code)
    }

    pub(crate) fn pointer(&mut self, at: DVec2) {
        self.steps.push_back(Step::Move(at));
        self.settle();
    }

    pub(crate) fn click(&mut self, at: DVec2, button: MouseButton, modifier: ClickModifier) {
        self.steps.push_back(Step::Move(at));
        let shifted = modifier == ClickModifier::Shift;
        let release_modifier = shifted && !self.is_held(CLICK_MODIFIER);
        if shifted {
            self.push_key(CLICK_MODIFIER, ButtonState::Pressed);
        }
        for state in [ButtonState::Pressed, ButtonState::Released] {
            self.steps.push_back(Step::Button { button, state });
        }
        if release_modifier {
            self.push_key(CLICK_MODIFIER, ButtonState::Released);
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
            Step::Key { code, state, shift } => {
                let logical = key_name::logical_key(code, shift);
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

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(script: &InputScript) -> Vec<(KeyCode, ButtonState, Shift)> {
        script
            .steps
            .iter()
            .filter_map(|step| match step {
                Step::Key { code, state, shift } => Some((*code, *state, *shift)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_shift_click_keeps_a_held_shift_and_shift_chords_capitalise_letters() {
        let at = DVec2::ZERO;
        let mut held = InputScript::default();
        held.press(Chord::parse("ShiftLeft").unwrap());
        held.click(at, MouseButton::Left, ClickModifier::Shift);
        assert_eq!(
            keys(&held),
            [
                (KeyCode::ShiftLeft, ButtonState::Pressed, Shift::Up),
                (KeyCode::ShiftLeft, ButtonState::Pressed, Shift::Down),
            ],
            "a click presses shift again and does not release a shift the caller holds"
        );

        let mut free = InputScript::default();
        free.click(at, MouseButton::Left, ClickModifier::Shift);
        assert_eq!(
            keys(&free),
            [
                (KeyCode::ShiftLeft, ButtonState::Pressed, Shift::Up),
                (KeyCode::ShiftLeft, ButtonState::Released, Shift::Up),
            ],
            "a release carries the shift of its press"
        );

        let mut chord = InputScript::default();
        chord.key(Chord::parse("ShiftLeft+E").unwrap(), 1);
        chord.key(Chord::parse("E").unwrap(), 1);
        let shifts: Vec<Shift> = keys(&chord)
            .into_iter()
            .filter(|(code, state, _)| *code == KeyCode::KeyE && *state == ButtonState::Pressed)
            .map(|(_, _, shift)| shift)
            .collect();
        assert_eq!(
            shifts,
            [Shift::Down, Shift::Up],
            "shift applies to its chord only"
        );

        let mut crossed = InputScript::default();
        crossed.press(Chord::parse("ShiftLeft").unwrap());
        crossed.press(Chord::parse("E").unwrap());
        crossed.release(Chord::parse("ShiftLeft").unwrap());
        crossed.release(Chord::parse("E").unwrap());
        assert_eq!(
            keys(&crossed).last(),
            Some(&(KeyCode::KeyE, ButtonState::Released, Shift::Down)),
            "a key released after its shift still releases the shifted key"
        );
    }
}
