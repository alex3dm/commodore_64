//! Джойстики C64: два порта, активные низкие линии.

/// Порт джойстика: первый на CIA1 PB, второй на CIA1 PA.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JoystickPort {
    One,
    Two,
}

/// Кнопки джойстика; биты соответствуют линиям CIA1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JoystickButton {
    Up,
    Down,
    Left,
    Right,
    Fire,
}

pub struct Joystick {
    ports: [u8; 2],
}

impl Joystick {
    pub fn new() -> Self {
        Self { ports: [0xFF; 2] }
    }

    pub fn reset(&mut self) {
        self.ports = [0xFF; 2];
    }

    pub fn set(&mut self, port: JoystickPort, button: JoystickButton, pressed: bool) {
        let index = match port {
            JoystickPort::One => 0,
            JoystickPort::Two => 1,
        };
        let bit = match button {
            JoystickButton::Up => 0,
            JoystickButton::Down => 1,
            JoystickButton::Left => 2,
            JoystickButton::Right => 3,
            JoystickButton::Fire => 4,
        };
        if pressed {
            self.ports[index] &= !(1 << bit);
        } else {
            self.ports[index] |= 1 << bit;
        }
    }

    pub fn state(&self, port: JoystickPort) -> u8 {
        self.ports[match port {
            JoystickPort::One => 0,
            JoystickPort::Two => 1,
        }]
    }
}

impl Default for Joystick {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_is_active_low_ff() {
        let joystick = Joystick::new();
        assert_eq!(joystick.state(JoystickPort::One), 0xFF);
        assert_eq!(joystick.state(JoystickPort::Two), 0xFF);
    }

    #[test]
    fn buttons_clear_their_bits_and_combine() {
        let mut joystick = Joystick::new();
        joystick.set(JoystickPort::Two, JoystickButton::Up, true);
        joystick.set(JoystickPort::Two, JoystickButton::Left, true);
        joystick.set(JoystickPort::Two, JoystickButton::Fire, true);
        assert_eq!(joystick.state(JoystickPort::Two), 0b1110_1010);

        joystick.set(JoystickPort::Two, JoystickButton::Up, false);
        assert_eq!(joystick.state(JoystickPort::Two), 0b1110_1011);
        assert_eq!(joystick.state(JoystickPort::One), 0xFF);
    }

    #[test]
    fn reset_releases_all_buttons() {
        let mut joystick = Joystick::new();
        joystick.set(JoystickPort::One, JoystickButton::Down, true);
        joystick.reset();
        assert_eq!(joystick.state(JoystickPort::One), 0xFF);
    }
}
