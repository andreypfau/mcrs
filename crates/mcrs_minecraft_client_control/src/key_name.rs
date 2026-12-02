use bevy_input::keyboard::Key;
use bevy_input::keyboard::KeyCode;
use bevy_input::keyboard::NativeKey;
use bevy_input::keyboard::NativeKeyCode;
use serde::Deserialize;
use serde::de;
use serde::de::value::StrDeserializer;

const LETTERS: [KeyCode; 26] = [
    KeyCode::KeyA,
    KeyCode::KeyB,
    KeyCode::KeyC,
    KeyCode::KeyD,
    KeyCode::KeyE,
    KeyCode::KeyF,
    KeyCode::KeyG,
    KeyCode::KeyH,
    KeyCode::KeyI,
    KeyCode::KeyJ,
    KeyCode::KeyK,
    KeyCode::KeyL,
    KeyCode::KeyM,
    KeyCode::KeyN,
    KeyCode::KeyO,
    KeyCode::KeyP,
    KeyCode::KeyQ,
    KeyCode::KeyR,
    KeyCode::KeyS,
    KeyCode::KeyT,
    KeyCode::KeyU,
    KeyCode::KeyV,
    KeyCode::KeyW,
    KeyCode::KeyX,
    KeyCode::KeyY,
    KeyCode::KeyZ,
];

const DIGITS: [KeyCode; 10] = [
    KeyCode::Digit0,
    KeyCode::Digit1,
    KeyCode::Digit2,
    KeyCode::Digit3,
    KeyCode::Digit4,
    KeyCode::Digit5,
    KeyCode::Digit6,
    KeyCode::Digit7,
    KeyCode::Digit8,
    KeyCode::Digit9,
];

const LOWER_LETTERS: &str = "abcdefghijklmnopqrstuvwxyz";
const UPPER_LETTERS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";

const DIGIT_TEXT: &str = "0123456789";

struct KnownKey {
    code: KeyCode,
    produces: Produces,
}

enum Produces {
    Named(Key),
    Text(&'static str),
    NamedText { key: Key, text: &'static str },
}

const fn named(code: KeyCode, key: Key) -> KnownKey {
    KnownKey {
        code,
        produces: Produces::Named(key),
    }
}

const fn printable(code: KeyCode, text: &'static str) -> KnownKey {
    KnownKey {
        code,
        produces: Produces::Text(text),
    }
}

const KNOWN_KEYS: [KnownKey; 48] = [
    named(KeyCode::Escape, Key::Escape),
    named(KeyCode::Enter, Key::Enter),
    named(KeyCode::NumpadEnter, Key::Enter),
    named(KeyCode::Tab, Key::Tab),
    named(KeyCode::Backspace, Key::Backspace),
    named(KeyCode::Delete, Key::Delete),
    named(KeyCode::Insert, Key::Insert),
    named(KeyCode::Home, Key::Home),
    named(KeyCode::End, Key::End),
    named(KeyCode::PageUp, Key::PageUp),
    named(KeyCode::PageDown, Key::PageDown),
    named(KeyCode::ArrowUp, Key::ArrowUp),
    named(KeyCode::ArrowDown, Key::ArrowDown),
    named(KeyCode::ArrowLeft, Key::ArrowLeft),
    named(KeyCode::ArrowRight, Key::ArrowRight),
    named(KeyCode::ShiftLeft, Key::Shift),
    named(KeyCode::ShiftRight, Key::Shift),
    named(KeyCode::ControlLeft, Key::Control),
    named(KeyCode::ControlRight, Key::Control),
    named(KeyCode::AltLeft, Key::Alt),
    named(KeyCode::AltRight, Key::Alt),
    named(KeyCode::SuperLeft, Key::Super),
    named(KeyCode::SuperRight, Key::Super),
    named(KeyCode::CapsLock, Key::CapsLock),
    named(KeyCode::F1, Key::F1),
    named(KeyCode::F2, Key::F2),
    named(KeyCode::F3, Key::F3),
    named(KeyCode::F4, Key::F4),
    named(KeyCode::F5, Key::F5),
    named(KeyCode::F6, Key::F6),
    named(KeyCode::F7, Key::F7),
    named(KeyCode::F8, Key::F8),
    named(KeyCode::F9, Key::F9),
    named(KeyCode::F10, Key::F10),
    named(KeyCode::F11, Key::F11),
    named(KeyCode::F12, Key::F12),
    KnownKey {
        code: KeyCode::Space,
        produces: Produces::NamedText {
            key: Key::Space,
            text: " ",
        },
    },
    printable(KeyCode::Minus, "-"),
    printable(KeyCode::Equal, "="),
    printable(KeyCode::BracketLeft, "["),
    printable(KeyCode::BracketRight, "]"),
    printable(KeyCode::Backslash, "\\"),
    printable(KeyCode::Semicolon, ";"),
    printable(KeyCode::Quote, "'"),
    printable(KeyCode::Backquote, "`"),
    printable(KeyCode::Comma, ","),
    printable(KeyCode::Period, "."),
    printable(KeyCode::Slash, "/"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shift {
    Up,
    Down,
}

pub(crate) struct LogicalKey {
    pub(crate) key: Key,
    pub(crate) text: Option<&'static str>,
}

pub(crate) fn key_code(name: &str) -> Option<KeyCode> {
    let mut chars = name.chars();
    match (chars.next(), chars.next()) {
        (Some(character), None) => char_code(character),
        _ => KeyCode::deserialize(StrDeserializer::<de::value::Error>::new(name))
            .ok()
            .or_else(|| any_case(name)),
    }
}

fn any_case(name: &str) -> Option<KeyCode> {
    KNOWN_KEYS
        .map(|key| key.code)
        .into_iter()
        .chain(LETTERS)
        .chain(DIGITS)
        .find(|code| format!("{code:?}").eq_ignore_ascii_case(name))
}

pub(crate) fn char_code(character: char) -> Option<KeyCode> {
    let letter = LOWER_LETTERS.find(character.to_ascii_lowercase());
    let digit = DIGIT_TEXT.find(character);
    match (letter, digit) {
        (Some(index), _) => LETTERS.get(index).copied(),
        (None, Some(index)) => DIGITS.get(index).copied(),
        (None, None) => KNOWN_KEYS
            .iter()
            .find(|key| key.text().is_some_and(|text| text.starts_with(character)))
            .map(|key| key.code),
    }
}

pub(crate) fn typed_code(character: char) -> KeyCode {
    char_code(character).unwrap_or(KeyCode::Unidentified(NativeKeyCode::Unidentified))
}

pub(crate) fn logical_key(code: KeyCode, shift: Shift) -> LogicalKey {
    let letter = LETTERS.iter().position(|letter| *letter == code);
    let digit = DIGITS.iter().position(|digit| *digit == code);
    let text = match (letter, digit) {
        (Some(index), _) => match shift {
            Shift::Up => LOWER_LETTERS,
            Shift::Down => UPPER_LETTERS,
        }
        .get(index..=index),
        (None, Some(index)) => DIGIT_TEXT.get(index..=index),
        (None, None) => None,
    };
    if let Some(text) = text {
        return LogicalKey::text(text);
    }
    match KNOWN_KEYS
        .iter()
        .find(|key| key.code == code)
        .map(|key| &key.produces)
    {
        Some(Produces::Named(key)) => LogicalKey {
            key: key.clone(),
            text: None,
        },
        Some(Produces::Text(text)) => LogicalKey::text(text),
        Some(Produces::NamedText { key, text }) => LogicalKey {
            key: key.clone(),
            text: Some(text),
        },
        None => LogicalKey {
            key: Key::Unidentified(NativeKey::Unidentified),
            text: None,
        },
    }
}

impl KnownKey {
    fn text(&self) -> Option<&'static str> {
        match self.produces {
            Produces::Named(_) => None,
            Produces::Text(text) | Produces::NamedText { text, .. } => Some(text),
        }
    }
}

impl LogicalKey {
    fn text(text: &'static str) -> Self {
        Self {
            key: Key::Character(text.into()),
            text: Some(text),
        }
    }
}
