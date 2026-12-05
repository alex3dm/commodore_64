//! Клавиатурная матрица C64.

/// Клавиши, которые есть на C64.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    A, B, C, D, E, F, G, H, I, J, K, L, M, N, O, P, Q, R, S, T, U, V, W, X, Y, Z,
    Num0, Num1, Num2, Num3, Num4, Num5, Num6, Num7, Num8, Num9,
    Return, Space, ShiftLeft, ShiftRight, Commodore, Ctrl, RunStop,
    Delete, CursorRight, CursorDown, Home, F1, F3, F5, F7,
    Plus, Minus, Star, Slash, Equal, Colon, Semicolon, Comma, Period, At,
    Pound, ArrowUp, ArrowLeft, Restore,
}

pub struct Keyboard {
    matrix: [[bool; 8]; 8],
    restore: bool,
}

impl Keyboard {
    pub fn new() -> Self {
        Self {
            matrix: [[false; 8]; 8],
            restore: false,
        }
    }

    pub fn reset(&mut self) {
        self.matrix = [[false; 8]; 8];
        self.restore = false;
    }

    pub fn set_key(&mut self, key: Key, pressed: bool) {
        if key == Key::Restore {
            self.restore = pressed;
            return;
        }
        if let Some((column, row)) = position(key) {
            self.matrix[column][row] = pressed;
        }
    }

    /// Активные низкие биты строк для выбранных низким уровнем колонок.
    pub fn rows(&self, selected_columns: u8) -> u8 {
        let mut pressed = 0u8;
        for column in 0..8 {
            if selected_columns & (1 << column) == 0 {
                continue;
            }
            for row in 0..8 {
                if self.matrix[column][row] {
                    pressed |= 1 << row;
                }
            }
        }
        !pressed
    }

    pub fn take_restore(&mut self) -> bool {
        std::mem::take(&mut self.restore)
    }
}

impl Default for Keyboard {
    fn default() -> Self {
        Self::new()
    }
}

fn position(key: Key) -> Option<(usize, usize)> {
    use Key::*;
    Some(match key {
        Delete => (0, 0),
        Return => (0, 1),
        CursorRight => (0, 2),
        F7 => (0, 3),
        F1 => (0, 4),
        F3 => (0, 5),
        F5 => (0, 6),
        CursorDown => (0, 7),

        Num3 => (1, 0),
        W => (1, 1),
        A => (1, 2),
        Num4 => (1, 3),
        Z => (1, 4),
        S => (1, 5),
        E => (1, 6),
        ShiftLeft => (1, 7),

        Num5 => (2, 0),
        R => (2, 1),
        D => (2, 2),
        Num6 => (2, 3),
        C => (2, 4),
        F => (2, 5),
        T => (2, 6),
        X => (2, 7),

        Num7 => (3, 0),
        Y => (3, 1),
        G => (3, 2),
        Num8 => (3, 3),
        B => (3, 4),
        H => (3, 5),
        U => (3, 6),
        V => (3, 7),

        Num9 => (4, 0),
        I => (4, 1),
        J => (4, 2),
        Num0 => (4, 3),
        M => (4, 4),
        K => (4, 5),
        O => (4, 6),
        N => (4, 7),

        Plus => (5, 0),
        P => (5, 1),
        L => (5, 2),
        Minus => (5, 3),
        Period => (5, 4),
        Colon => (5, 5),
        At => (5, 6),
        Comma => (5, 7),

        Pound => (6, 0),
        Star => (6, 1),
        Semicolon => (6, 2),
        Home => (6, 3),
        ShiftRight => (6, 4),
        Equal => (6, 5),
        ArrowUp => (6, 6),
        Slash => (6, 7),

        Num1 => (7, 0),
        ArrowLeft => (7, 1),
        Ctrl => (7, 2),
        Num2 => (7, 3),
        Space => (7, 4),
        Commodore => (7, 5),
        Q => (7, 6),
        RunStop => (7, 7),

        Restore => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matrix_positions_match_c64() {
        let mut keyboard = Keyboard::new();
        keyboard.set_key(Key::A, true);
        assert_eq!(keyboard.rows(0b0000_0010), 0b1111_1011);

        let mut keyboard = Keyboard::new();
        keyboard.set_key(Key::Space, true);
        assert_eq!(keyboard.rows(0b1000_0000), 0b1110_1111);

        let mut keyboard = Keyboard::new();
        keyboard.set_key(Key::Return, true);
        assert_eq!(keyboard.rows(0b0000_0001), 0b1111_1101);
    }

    #[test]
    fn matrix_positions_match_c64_wiki() {
        use Key::*;
        let expected: [(Key, usize, usize); 64] = [
            (Delete, 0, 0),
            (Return, 0, 1),
            (CursorRight, 0, 2),
            (F7, 0, 3),
            (F1, 0, 4),
            (F3, 0, 5),
            (F5, 0, 6),
            (CursorDown, 0, 7),
            (Num3, 1, 0),
            (W, 1, 1),
            (A, 1, 2),
            (Num4, 1, 3),
            (Z, 1, 4),
            (S, 1, 5),
            (E, 1, 6),
            (ShiftLeft, 1, 7),
            (Num5, 2, 0),
            (R, 2, 1),
            (D, 2, 2),
            (Num6, 2, 3),
            (C, 2, 4),
            (F, 2, 5),
            (T, 2, 6),
            (X, 2, 7),
            (Num7, 3, 0),
            (Y, 3, 1),
            (G, 3, 2),
            (Num8, 3, 3),
            (B, 3, 4),
            (H, 3, 5),
            (U, 3, 6),
            (V, 3, 7),
            (Num9, 4, 0),
            (I, 4, 1),
            (J, 4, 2),
            (Num0, 4, 3),
            (M, 4, 4),
            (K, 4, 5),
            (O, 4, 6),
            (N, 4, 7),
            (Plus, 5, 0),
            (P, 5, 1),
            (L, 5, 2),
            (Minus, 5, 3),
            (Period, 5, 4),
            (Colon, 5, 5),
            (At, 5, 6),
            (Comma, 5, 7),
            (Pound, 6, 0),
            (Star, 6, 1),
            (Semicolon, 6, 2),
            (Home, 6, 3),
            (ShiftRight, 6, 4),
            (Equal, 6, 5),
            (ArrowUp, 6, 6),
            (Slash, 6, 7),
            (Num1, 7, 0),
            (ArrowLeft, 7, 1),
            (Ctrl, 7, 2),
            (Num2, 7, 3),
            (Space, 7, 4),
            (Commodore, 7, 5),
            (Q, 7, 6),
            (RunStop, 7, 7),
        ];

        let mut used = [[false; 8]; 8];
        for (key, column, row) in expected {
            assert_eq!(position(key), Some((column, row)), "{key:?}");
            assert!(!used[column][row], "позиция ({column},{row}) занята дважды");
            used[column][row] = true;
        }
        assert!(
            used.iter().flatten().all(|&occupied| occupied),
            "должны быть заняты все 64 позиции"
        );
    }

    #[test]
    fn scan_is_active_low_and_multiple_keys_combine() {
        let mut keyboard = Keyboard::new();
        keyboard.set_key(Key::A, true);
        keyboard.set_key(Key::S, true);
        assert_eq!(keyboard.rows(0b0000_0010), 0b1101_1011);

        keyboard.set_key(Key::Space, true);
        assert_eq!(keyboard.rows(0b1000_0010), 0b1100_1011);

        keyboard.set_key(Key::A, false);
        keyboard.set_key(Key::S, false);
        assert_eq!(keyboard.rows(0b0000_0010), 0xFF);
    }

    #[test]
    fn restore_is_edge() {
        let mut keyboard = Keyboard::new();
        keyboard.set_key(Key::Restore, true);
        assert!(keyboard.take_restore());
        assert!(!keyboard.take_restore());
    }
}
