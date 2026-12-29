use hidapi::{HidDevice, HidError};

/// Buttons, sticks and triggers at one moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Input {
    /// 0 = left or up, 255 = right or down.
    pub left: [u8; 2],
    pub right: [u8; 2],
    pub l2: u8,
    pub r2: u8,
    /// Clockwise from up in eighths of a turn; 8 = released.
    pub dpad: u8,
    pub buttons: Buttons,
    /// Raw accelerometer reading; about 8192 is 1 g. Zero if not reported.
    pub accel: [i16; 3],
}

/// Button bits as the controller sends them, without the d-pad.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Buttons(u32);

impl Buttons {
    pub const SQUARE: u32 = 0x10;
    pub const CROSS: u32 = 0x20;
    pub const CIRCLE: u32 = 0x40;
    pub const TRIANGLE: u32 = 0x80;
    pub const L1: u32 = 0x01 << 8;
    pub const R1: u32 = 0x02 << 8;
    pub const CREATE: u32 = 0x10 << 8;
    pub const OPTIONS: u32 = 0x20 << 8;
    pub const L3: u32 = 0x40 << 8;
    pub const R3: u32 = 0x80 << 8;
    pub const TOUCHPAD: u32 = 0x02 << 16;

    pub fn has(self, button: u32) -> bool {
        self.0 & button != 0
    }
}

impl Default for Input {
    fn default() -> Self {
        Self { left: [128; 2], right: [128; 2], l2: 0, r2: 0, dpad: 8, buttons: Buttons(0), accel: [0; 3] }
    }
}

impl Input {
    pub fn decode(report: &[u8], bluetooth: bool) -> Option<Self> {
        let (sticks, l2, r2, b) = match (report.first()?, bluetooth) {
            (0x01, false) if report.len() >= 11 => (&report[1..5], report[5], report[6], &report[8..11]),
            // Bluetooth, after the first output report has been sent.
            (0x31, true) if report.len() >= 12 => (&report[2..6], report[6], report[7], &report[9..12]),
            // Bluetooth, before that: a shorter layout.
            (0x01, true) if report.len() >= 10 => (&report[1..5], report[8], report[9], &report[5..8]),
            _ => return None,
        };
        let accel = match report[0] {
            0x01 => report.get(22..28),
            _ => report.get(23..29),
        };
        Some(Self {
            left: [sticks[0], sticks[1]],
            right: [sticks[2], sticks[3]],
            l2,
            r2,
            dpad: b[0] & 0x0F,
            buttons: Buttons(u32::from_le_bytes([b[0] & 0xF0, b[1], b[2], 0])),
            accel: accel.map_or([0; 3], |a| {
                [0, 2, 4].map(|i| i16::from_le_bytes([a[i], a[i + 1]]))
            }),
        })
    }
}

/// Reads input on its own handle, independent of `Controller`.
pub struct Reader {
    device: HidDevice,
    bluetooth: bool,
}

impl Reader {
    pub fn open() -> Result<Option<Self>, HidError> {
        Ok(crate::open_device()?.map(|(device, bluetooth)| Self { device, bluetooth }))
    }

    /// Waits for the next input. `None` if nothing usable arrived in time.
    pub fn read(&self, timeout_ms: i32) -> Result<Option<Input>, HidError> {
        let mut report = [0; 128];
        let len = self.device.read_timeout(&mut report, timeout_ms)?;
        Ok(Input::decode(&report[..len], self.bluetooth))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_layouts_agree() {
        // Real idle bytes from a USB DualSense, with circle, L1 and R2 added.
        let usb = [1, 0x7F, 0x7E, 0x81, 0x7D, 0, 0xFF, 0x21, 0x48, 0x09, 0x02, 0];
        let full = [0x31, 0, 0x7F, 0x7E, 0x81, 0x7D, 0, 0xFF, 0x21, 0x48, 0x09, 0x02];
        let short = [1, 0x7F, 0x7E, 0x81, 0x7D, 0x48, 0x09, 0x02, 0, 0xFF];
        let input = Input::decode(&usb, false).unwrap();
        assert_eq!((input.left, input.right), ([0x7F, 0x7E], [0x81, 0x7D]));
        assert_eq!((input.l2, input.r2, input.dpad), (0, 255, 8));
        assert!(input.buttons.has(Buttons::CIRCLE) && input.buttons.has(Buttons::L1));
        assert!(input.buttons.has(Buttons::TOUCHPAD) && !input.buttons.has(Buttons::CROSS));
        assert_eq!(Input::decode(&full, true), Some(input));
        assert_eq!(Input::decode(&short, true), Some(input));
        assert_eq!(Input::decode(&[], false), None);
        assert_eq!(Input::decode(&[1, 2], false), None);
    }
}
