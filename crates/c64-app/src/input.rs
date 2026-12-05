//! Маппинг физических клавиш Mac в клавиши C64.

use c64_core::keyboard::Key;
use winit::keyboard::KeyCode;

pub fn keys_for(code: KeyCode, shift: bool) -> &'static [Key] {
    use KeyCode::*;
    match code {
        KeyA => &[Key::A],
        KeyB => &[Key::B],
        KeyC => &[Key::C],
        KeyD => &[Key::D],
        KeyE => &[Key::E],
        KeyF => &[Key::F],
        KeyG => &[Key::G],
        KeyH => &[Key::H],
        KeyI => &[Key::I],
        KeyJ => &[Key::J],
        KeyK => &[Key::K],
        KeyL => &[Key::L],
        KeyM => &[Key::M],
        KeyN => &[Key::N],
        KeyO => &[Key::O],
        KeyP => &[Key::P],
        KeyQ => &[Key::Q],
        KeyR => &[Key::R],
        KeyS => &[Key::S],
        KeyT => &[Key::T],
        KeyU => &[Key::U],
        KeyV => &[Key::V],
        KeyW => &[Key::W],
        KeyX => &[Key::X],
        KeyY => &[Key::Y],
        KeyZ => &[Key::Z],

        Digit0 => &[Key::Num0],
        Digit1 => &[Key::Num1],
        Digit2 if shift => &[Key::At],
        Digit2 => &[Key::Num2],
        Digit3 => &[Key::Num3],
        Digit4 => &[Key::Num4],
        Digit5 => &[Key::Num5],
        Digit6 => &[Key::Num6],
        Digit7 => &[Key::Num7],
        Digit8 if shift => &[Key::Star],
        Digit8 => &[Key::Num8],
        Digit9 => &[Key::Num9],

        Enter => &[Key::Return],
        Space => &[Key::Space],
        Backspace | Delete => &[Key::Delete],
        Escape | F9 => &[Key::RunStop],
        ShiftLeft => &[Key::ShiftLeft],
        ShiftRight => &[Key::ShiftRight],
        ControlLeft | ControlRight => &[Key::Ctrl],
        AltLeft | AltRight => &[Key::Commodore],
        Home => &[Key::Home],

        ArrowDown => &[Key::CursorDown],
        ArrowRight => &[Key::CursorRight],
        ArrowUp => &[Key::ShiftLeft, Key::CursorDown],
        ArrowLeft => &[Key::ShiftLeft, Key::CursorRight],

        F1 => &[Key::F1],
        F3 => &[Key::F3],
        F5 => &[Key::F5],
        F7 => &[Key::F7],
        F2 => &[Key::ShiftLeft, Key::F1],
        F4 => &[Key::ShiftLeft, Key::F3],
        F6 => &[Key::ShiftLeft, Key::F5],
        F8 => &[Key::ShiftLeft, Key::F7],

        Equal if shift => &[Key::Plus],
        Equal => &[Key::Equal],
        Minus => &[Key::Minus],
        Semicolon if shift => &[Key::Colon],
        Semicolon => &[Key::Semicolon],
        Comma => &[Key::Comma],
        Period => &[Key::Period],
        Slash => &[Key::Slash],
        Quote if shift => &[Key::ShiftLeft, Key::Num2],

        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mac_mapping_covers_basic_keys() {
        assert_eq!(keys_for(KeyCode::KeyP, false), &[Key::P][..]);
        assert_eq!(keys_for(KeyCode::Space, false), &[Key::Space][..]);
        assert_eq!(keys_for(KeyCode::Enter, false), &[Key::Return][..]);
        assert_eq!(keys_for(KeyCode::Equal, true), &[Key::Plus][..]);
        assert_eq!(keys_for(KeyCode::Semicolon, true), &[Key::Colon][..]);
    }

    #[test]
    fn arrows_use_shifted_cursor_keys() {
        assert_eq!(keys_for(KeyCode::ArrowDown, false), &[Key::CursorDown][..]);
        assert_eq!(
            keys_for(KeyCode::ArrowLeft, false),
            &[Key::ShiftLeft, Key::CursorRight][..]
        );
    }

    #[test]
    fn function_keys_use_shift_for_even_numbers() {
        assert_eq!(
            keys_for(KeyCode::F4, false),
            &[Key::ShiftLeft, Key::F3][..]
        );
        assert_eq!(keys_for(KeyCode::F3, false), &[Key::F3][..]);
    }

    #[test]
    fn unknown_key_maps_to_nothing() {
        assert!(keys_for(KeyCode::Tab, false).is_empty());
    }
}
