use crate::Trigger;

/// Everything we drive on the controller at one moment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Output {
    pub l2: Trigger,
    pub r2: Trigger,
    /// Low-frequency (left) motor.
    pub rumble_strong: u8,
    /// High-frequency (right) motor.
    pub rumble_weak: u8,
    /// Light bar colour; `None` leaves it alone.
    pub light: Option<[u8; 3]>,
}

impl Output {
    /// The 47-byte block shared by the USB and Bluetooth reports.
    pub(crate) fn encode(&self, drive_motors: bool, setup_light: bool) -> [u8; 47] {
        let mut c = [0u8; 47];
        c[0] = 0x04 | 0x08; // update both triggers
        if drive_motors {
            c[0] |= 0x01 | 0x02;
            c[2] = self.rumble_weak;
            c[3] = self.rumble_strong;
        }
        c[10..21].copy_from_slice(&self.r2.encode());
        c[21..32].copy_from_slice(&self.l2.encode());
        if let Some(rgb) = self.light {
            c[1] |= 0x04;
            if setup_light {
                c[38] |= 0x02;
                c[41] = 0x02; // end the blue connection animation
            }
            c[44..47].copy_from_slice(&rgb);
        }
        c
    }
}

pub fn usb_report(common: &[u8; 47]) -> [u8; 48] {
    let mut r = [0u8; 48];
    r[0] = 0x02;
    r[1..].copy_from_slice(common);
    r
}

pub fn bluetooth_report(common: &[u8; 47], sequence: u8) -> [u8; 78] {
    let mut r = [0u8; 78];
    r[0] = 0x31;
    r[1] = sequence << 4;
    r[2] = 0x10;
    r[3..50].copy_from_slice(common);
    let crc = crc32(std::iter::once(0xA2).chain(r[..74].iter().copied()));
    r[74..].copy_from_slice(&crc.to_le_bytes());
    r
}

fn crc32(bytes: impl Iterator<Item = u8>) -> u32 {
    !bytes.fold(!0u32, |mut crc, b| {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xEDB8_8320 & (crc & 1).wrapping_neg());
        }
        crc
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_matches_standard_check_value() {
        assert_eq!(crc32(b"123456789".iter().copied()), 0xCBF4_3926);
    }

    #[test]
    fn layout() {
        let out = Output {
            l2: Trigger::Resist { start: 0, strength: 1 },
            r2: Trigger::Click { start: 2, end: 5, strength: 8 },
            rumble_strong: 200,
            rumble_weak: 100,
            light: Some([1, 2, 3]),
        };
        let usb = usb_report(&out.encode(true, false));
        assert_eq!((usb[0], usb[1], usb[3], usb[4]), (0x02, 0x0F, 100, 200));
        assert_eq!((usb[11], usb[22]), (0x25, 0x21));
        assert_eq!(usb[45..48], [1, 2, 3]);
        let bt = bluetooth_report(&out.encode(true, false), 5);
        assert_eq!(bt[..3], [0x31, 0x50, 0x10]);
        assert_eq!((bt[13], bt[24]), (0x25, 0x21));
    }
}
