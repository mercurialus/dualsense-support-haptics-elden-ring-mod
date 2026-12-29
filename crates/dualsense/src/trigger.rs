/// Adaptive trigger effect. Positions are zones along the pull (0 = released,
/// 9 = fully pressed); strengths are 0-8, with 0 meaning no effect.
/// Out-of-range values are clamped to what the firmware accepts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Trigger {
    #[default]
    Off,
    /// Constant resistance from `start` onward.
    Resist { start: u8, strength: u8 },
    /// Resistance between two points, then a sudden release.
    Click { start: u8, end: u8, strength: u8 },
    /// Tension that snaps back, like a bowstring.
    Bow { start: u8, end: u8, strength: u8, snap: u8 },
    /// Vibration from `start` onward, `hz` pulses per second.
    Vibrate { start: u8, strength: u8, hz: u8 },
}

impl Trigger {
    pub fn encode(self) -> [u8; 11] {
        let mut b = [0u8; 11];
        b[0] = 0x05; // off
        match self {
            Trigger::Resist { start, strength } if strength > 0 => {
                b[0] = 0x21;
                zones(&mut b, start, strength);
            }
            Trigger::Vibrate { start, strength, hz } if strength > 0 && hz > 0 => {
                b[0] = 0x26;
                zones(&mut b, start, strength);
                b[9] = hz;
            }
            Trigger::Click { start, end, strength } if strength > 0 => {
                let start = start.clamp(2, 7);
                b[0] = 0x25;
                b[1..3].copy_from_slice(&span(start, end));
                b[3] = strength.min(8) - 1;
            }
            Trigger::Bow { start, end, strength, snap } if strength > 0 && snap > 0 => {
                b[0] = 0x22;
                b[1..3].copy_from_slice(&span(start.min(7), end));
                b[3] = (strength.min(8) - 1) | ((snap.min(8) - 1) << 3);
            }
            _ => {}
        }
        b
    }
}

/// Bits for the start and end zone.
fn span(start: u8, end: u8) -> [u8; 2] {
    let end = end.clamp(start + 1, 8);
    ((1u16 << start) | (1u16 << end)).to_le_bytes()
}

/// Bitmask of active zones, then a 3-bit strength for each.
fn zones(b: &mut [u8; 11], start: u8, strength: u8) {
    let level = u32::from(strength.min(8) - 1);
    let (mut active, mut levels) = (0u16, 0u32);
    for zone in start.min(9)..10 {
        active |= 1 << zone;
        levels |= level << (3 * zone);
    }
    b[1..3].copy_from_slice(&active.to_le_bytes());
    b[3..7].copy_from_slice(&levels.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_encodings() {
        assert_eq!(Trigger::Off.encode(), [5, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(
            Trigger::Resist { start: 0, strength: 8 }.encode(),
            [0x21, 0xFF, 0x03, 0xFF, 0xFF, 0xFF, 0x3F, 0, 0, 0, 0]
        );
        assert_eq!(
            Trigger::Click { start: 2, end: 5, strength: 8 }.encode(),
            [0x25, 0x24, 0, 7, 0, 0, 0, 0, 0, 0, 0]
        );
        assert_eq!(
            Trigger::Vibrate { start: 9, strength: 1, hz: 30 }.encode(),
            [0x26, 0, 2, 0, 0, 0, 0, 0, 0, 30, 0]
        );
        assert_eq!(
            Trigger::Bow { start: 1, end: 6, strength: 5, snap: 8 }.encode(),
            [0x22, 0x42, 0, 0x3C, 0, 0, 0, 0, 0, 0, 0]
        );
    }

    #[test]
    fn extreme_values_never_panic() {
        for v in [0, 1, 8, 9, 255] {
            for w in [0, 1, 8, 9, 255] {
                Trigger::Resist { start: v, strength: w }.encode();
                Trigger::Click { start: v, end: w, strength: v }.encode();
                Trigger::Bow { start: v, end: w, strength: v, snap: w }.encode();
                Trigger::Vibrate { start: v, strength: w, hz: v }.encode();
            }
        }
    }
}
