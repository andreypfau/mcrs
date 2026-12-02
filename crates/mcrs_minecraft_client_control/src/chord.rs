use bevy_input::keyboard::KeyCode;
use bevy_input::keyboard::NativeKeyCode;

use crate::key_name;

pub(crate) const MAX_CHORD: usize = 4;

const UNUSED: KeyCode = KeyCode::Unidentified(NativeKeyCode::Unidentified);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ChordError {
    UnknownKey,
    TooManyKeys,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chord {
    keys: [KeyCode; MAX_CHORD],
    len: usize,
}

impl Chord {
    pub(crate) fn parse(list: &str) -> Result<Self, ChordError> {
        let mut chord = Self {
            keys: [UNUSED; MAX_CHORD],
            len: 0,
        };
        for name in list.split('+') {
            let code = key_name::key_code(name).ok_or(ChordError::UnknownKey)?;
            let slot = chord
                .keys
                .get_mut(chord.len)
                .ok_or(ChordError::TooManyKeys)?;
            *slot = code;
            chord.len = chord.len.saturating_add(1);
        }
        Ok(chord)
    }

    #[must_use]
    pub fn keys(&self) -> &[KeyCode] {
        self.keys.get(..self.len).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chord_reads_its_key_names_in_order() {
        let cases: [(&str, Result<&[KeyCode], ChordError>); 8] = [
            ("F3+F4", Ok(&[KeyCode::F3, KeyCode::F4])),
            (
                "e+KeyE+1+Digit1",
                Ok(&[
                    KeyCode::KeyE,
                    KeyCode::KeyE,
                    KeyCode::Digit1,
                    KeyCode::Digit1,
                ]),
            ),
            ("ShiftLeft+Slash", Ok(&[KeyCode::ShiftLeft, KeyCode::Slash])),
            ("A+B+C+D+E", Err(ChordError::TooManyKeys)),
            (
                "escape+f3+shiftleft",
                Ok(&[KeyCode::Escape, KeyCode::F3, KeyCode::ShiftLeft]),
            ),
            ("keye+DIGIT1", Ok(&[KeyCode::KeyE, KeyCode::Digit1])),
            ("KeyEE", Err(ChordError::UnknownKey)),
            ("F3+", Err(ChordError::UnknownKey)),
        ];
        for (list, expected) in cases {
            let chord = Chord::parse(list);
            assert_eq!(
                chord.as_ref().map(Chord::keys).map_err(|error| *error),
                expected,
                "{list:?}"
            );
        }
    }
}
