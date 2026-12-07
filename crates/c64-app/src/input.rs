//! Маппинг физических клавиш Mac в клавиши C64.

use std::collections::{HashMap, HashSet};

use c64_core::joystick::{JoystickButton, JoystickPort};
use c64_core::keyboard::{Key, Keyboard};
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

        Digit0 if shift => &[Key::ShiftLeft, Key::Num9], // )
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
        Digit9 if shift => &[Key::ShiftLeft, Key::Num8], // (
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
        F10 => &[Key::Restore],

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

/// Клавиши Mac, которым на C64 соответствует отдельная не-shift клавиша.
/// Физический Shift для них нужно погасить: иначе KERNAL увидит Shift+клавиша
/// и напечатает другой символ (`Shift+8` даёт `@` вместо `*`).
fn suppresses_physical_shift(code: KeyCode) -> bool {
    matches!(
        code,
        KeyCode::Digit2 | KeyCode::Digit8 | KeyCode::Equal | KeyCode::Semicolon
    )
}

/// Учёт нажатых физических клавиш.
///
/// Хранит маппинг, выбранный в момент нажатия: отпускание клавиши не зависит
/// от того, нажат ли сейчас Shift. Счётчики нужны, когда одну клавишу C64
/// включает несколько источников (физический и синтетический Shift, левый
/// и правый Ctrl).
#[derive(Default)]
pub struct KeyTracker {
    held: HashMap<KeyCode, &'static [Key]>,
    counts: HashMap<Key, u32>,
    suppressed_shift: HashSet<KeyCode>,
}

impl KeyTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn press(&mut self, code: KeyCode, shift: bool, keyboard: &mut Keyboard) {
        // Auto-repeat и повторные события не должны увеличивать счётчик.
        if self.held.contains_key(&code) {
            return;
        }

        let keys = keys_for(code, shift);
        if keys.is_empty() {
            return;
        }
        self.held.insert(code, keys);

        let suppress = shift && suppresses_physical_shift(code);
        if suppress {
            keyboard.set_key(Key::ShiftLeft, false);
            keyboard.set_key(Key::ShiftRight, false);
            self.suppressed_shift.insert(code);
        }

        for &key in keys {
            let count = self.counts.entry(key).or_insert(0);
            *count += 1;
            if *count == 1 {
                keyboard.set_key(key, true);
            }
        }
    }

    /// Отпускает все клавиши, например при переключении режима ввода.
    pub fn release_all(&mut self, keyboard: &mut Keyboard) {
        for keys in self.held.drain().map(|(_, keys)| keys) {
            for key in keys {
                keyboard.set_key(*key, false);
            }
        }
        self.counts.clear();
        self.suppressed_shift.clear();
    }

    pub fn release(&mut self, code: KeyCode, keyboard: &mut Keyboard) {
        let Some(keys) = self.held.remove(&code) else {
            return;
        };
        let suppressed = self.suppressed_shift.remove(&code);

        for key in keys {
            let Some(count) = self.counts.get_mut(key) else {
                continue;
            };
            *count -= 1;
            let released = *count == 0;
            if released {
                self.counts.remove(key);
                keyboard.set_key(*key, false);
            }
        }

        // Если физический Shift всё ещё удерживается, вернуть его на C64
        // после отпускания клавиши, для которой он был погашен.
        if suppressed {
            if self.counts.get(&Key::ShiftLeft).copied().unwrap_or(0) > 0 {
                keyboard.set_key(Key::ShiftLeft, true);
            }
            if self.counts.get(&Key::ShiftRight).copied().unwrap_or(0) > 0 {
                keyboard.set_key(Key::ShiftRight, true);
            }
        }
    }
}

/// Клавиши джойстика в режиме F12.
pub fn joystick_button(code: KeyCode) -> Option<(JoystickPort, JoystickButton)> {
    use KeyCode::*;
    Some(match code {
        ArrowUp => (JoystickPort::Two, JoystickButton::Up),
        ArrowDown => (JoystickPort::Two, JoystickButton::Down),
        ArrowLeft => (JoystickPort::Two, JoystickButton::Left),
        ArrowRight => (JoystickPort::Two, JoystickButton::Right),
        Space => (JoystickPort::Two, JoystickButton::Fire),
        KeyW => (JoystickPort::One, JoystickButton::Up),
        KeyA => (JoystickPort::One, JoystickButton::Left),
        KeyS => (JoystickPort::One, JoystickButton::Down),
        KeyD => (JoystickPort::One, JoystickButton::Right),
        Tab => (JoystickPort::One, JoystickButton::Fire),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use c64_core::keyboard::Keyboard;

    #[test]
    fn mac_mapping_covers_basic_keys() {
        assert_eq!(keys_for(KeyCode::KeyP, false), &[Key::P][..]);
        assert_eq!(keys_for(KeyCode::Space, false), &[Key::Space][..]);
        assert_eq!(keys_for(KeyCode::Enter, false), &[Key::Return][..]);
        assert_eq!(keys_for(KeyCode::Equal, true), &[Key::Plus][..]);
        assert_eq!(keys_for(KeyCode::Semicolon, true), &[Key::Colon][..]);
        assert_eq!(
            keys_for(KeyCode::Digit9, true),
            &[Key::ShiftLeft, Key::Num8][..]
        );
        assert_eq!(
            keys_for(KeyCode::Digit0, true),
            &[Key::ShiftLeft, Key::Num9][..]
        );
        assert_eq!(keys_for(KeyCode::F10, false), &[Key::Restore][..]);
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

    #[test]
    fn joystick_mapping_covers_both_ports() {
        assert_eq!(
            joystick_button(KeyCode::ArrowUp),
            Some((JoystickPort::Two, JoystickButton::Up))
        );
        assert_eq!(
            joystick_button(KeyCode::Space),
            Some((JoystickPort::Two, JoystickButton::Fire))
        );
        assert_eq!(
            joystick_button(KeyCode::KeyW),
            Some((JoystickPort::One, JoystickButton::Up))
        );
        assert_eq!(
            joystick_button(KeyCode::Tab),
            Some((JoystickPort::One, JoystickButton::Fire))
        );
        assert_eq!(joystick_button(KeyCode::KeyQ), None);
    }

    #[test]
    fn release_all_clears_held_keys() {
        let mut tracker = KeyTracker::new();
        let mut keyboard = Keyboard::new();
        tracker.press(KeyCode::KeyA, false, &mut keyboard);
        tracker.release_all(&mut keyboard);
        assert_eq!(keyboard.rows(0xFF), 0xFF);
    }

    #[test]
    fn release_uses_mapping_from_press() {
        let mut tracker = KeyTracker::new();
        let mut keyboard = Keyboard::new();

        tracker.press(KeyCode::Equal, true, &mut keyboard);
        assert_eq!(keyboard.rows(0xFF) & 0x01, 0, "Shift+= должен нажать Plus");

        // Shift отпущен раньше '='; отпускание должно снять именно Plus.
        tracker.release(KeyCode::Equal, &mut keyboard);
        assert_eq!(keyboard.rows(0xFF), 0xFF);
    }

    #[test]
    fn synthetic_shift_is_released_only_with_its_arrow() {
        let mut tracker = KeyTracker::new();
        let mut keyboard = Keyboard::new();

        tracker.press(KeyCode::ShiftLeft, false, &mut keyboard);
        tracker.press(KeyCode::ArrowLeft, false, &mut keyboard);
        tracker.release(KeyCode::ArrowLeft, &mut keyboard);

        // Физический Shift ещё держится, синтетический уже нет.
        assert_eq!(keyboard.rows(0xFF), !(1 << 7));

        tracker.release(KeyCode::ShiftLeft, &mut keyboard);
        assert_eq!(keyboard.rows(0xFF), 0xFF);
    }

    #[test]
    fn dedicated_symbol_keys_suppress_physical_shift() {
        // (клавиша Mac, строка C64-клавиши, которую она должна нажать)
        let cases = [
            (KeyCode::Digit2, 6),    // At
            (KeyCode::Digit8, 1),    // Star
            (KeyCode::Equal, 0),     // Plus
            (KeyCode::Semicolon, 5), // Colon
        ];
        for (code, row) in cases {
            let mut tracker = KeyTracker::new();
            let mut keyboard = Keyboard::new();
            tracker.press(KeyCode::ShiftLeft, false, &mut keyboard);
            tracker.press(code, true, &mut keyboard);
            assert_eq!(keyboard.rows(0xFF), !(1 << row), "{code:?}");
            tracker.release(code, &mut keyboard);
            assert_eq!(
                keyboard.rows(0xFF),
                !(1 << 7),
                "{code:?}: физический Shift должен вернуться"
            );
            tracker.release(KeyCode::ShiftLeft, &mut keyboard);
            assert_eq!(keyboard.rows(0xFF), 0xFF);
        }
    }

    #[test]
    fn uppercase_keeps_physical_shift() {
        let mut tracker = KeyTracker::new();
        let mut keyboard = Keyboard::new();
        tracker.press(KeyCode::ShiftLeft, false, &mut keyboard);
        tracker.press(KeyCode::KeyA, true, &mut keyboard);
        assert_eq!(keyboard.rows(0xFF), !((1 << 7) | (1 << 2)));
    }

    #[test]
    fn repeated_press_does_not_leak_held_key() {
        let mut tracker = KeyTracker::new();
        let mut keyboard = Keyboard::new();

        tracker.press(KeyCode::KeyA, false, &mut keyboard);
        tracker.press(KeyCode::KeyA, false, &mut keyboard); // auto-repeat
        tracker.release(KeyCode::KeyA, &mut keyboard);

        assert_eq!(keyboard.rows(0xFF), 0xFF);
    }

    #[test]
    fn two_physical_keys_share_one_c64_key() {
        let mut tracker = KeyTracker::new();
        let mut keyboard = Keyboard::new();

        tracker.press(KeyCode::ControlLeft, false, &mut keyboard);
        tracker.press(KeyCode::ControlRight, false, &mut keyboard);
        tracker.release(KeyCode::ControlLeft, &mut keyboard);

        assert_eq!(keyboard.rows(0xFF), !(1 << 2), "Ctrl ещё держится правым");

        tracker.release(KeyCode::ControlRight, &mut keyboard);
        assert_eq!(keyboard.rows(0xFF), 0xFF);
    }
}
