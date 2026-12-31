//! Presents the DualSense to the game as an Xbox 360 controller, using ViGEmBus.
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::thread::sleep;
use std::time::Duration;

use dualsense::{Buttons, Input, Reader};
use vigem_client::{Client, TargetId, XButtons, XGamepad, Xbox360Wired};

use crate::hide::Hidden;
use crate::shared::log;

/// The vibration the game is asking for: strong motor, then weak.
static VIBRATION: AtomicU16 = AtomicU16::new(0);

pub fn game_vibration() -> [u8; 2] {
    VIBRATION.load(Ordering::Relaxed).to_le_bytes()
}

pub fn clear_game_vibration() {
    VIBRATION.store(0, Ordering::Relaxed);
}

/// Runs until `quit`. Sets `ready` once the controller is safe for the game to
/// use: the real one is hidden and the virtual one is plugged in.
pub fn run(quit: &AtomicBool, ready: &AtomicBool) {
    let mut xbox = match plug_in() {
        Ok(xbox) => xbox,
        Err(e) => {
            log(format!("No virtual Xbox controller ({e}). Is ViGEmBus installed?"));
            return;
        }
    };
    log("Virtual Xbox controller ready.".into());
    match xbox.request_notification() {
        // The thread ends by itself when the virtual controller is unplugged.
        Ok(request) => drop(request.spawn_thread(|_, v| {
            VIBRATION.store(u16::from_le_bytes([v.large_motor, v.small_motor]), Ordering::Relaxed);
        })),
        Err(e) => log(format!("The game's own vibration won't be passed on ({e}).")),
    }
    let mut hidden = Hidden::default();
    while !quit.load(Ordering::Relaxed) {
        if !matches!(Reader::open(), Ok(Some(_))) {
            sleep(Duration::from_millis(200));
            continue;
        }
        let result = hidden.add_connected();
        // Open it again, now that we are on HidHide's allowed list.
        let Ok(Some(reader)) = Reader::open() else { continue };
        match result {
            Ok(()) => {
                log("DualSense connected, and hidden from the game.".into());
                ready.store(true, Ordering::Relaxed);
            }
            Err(e) => log(format!("DualSense connected, but not hidden ({e}). The camera may spin.")),
        }
        let mut silent = 0;
        while !quit.load(Ordering::Relaxed) {
            match reader.read(50) {
                Ok(Some(input)) => {
                    silent = 0;
                    let _ = xbox.update(&to_xbox(&input));
                }
                // It reports constantly, so silence means the Bluetooth signal
                // dropped. Let go of everything rather than keep running.
                Ok(None) => {
                    silent += 1;
                    if silent == 4 {
                        let _ = xbox.update(&XGamepad::default());
                    }
                }
                Err(_) => break,
            }
        }
        // Don't leave a stick or button held after a disconnect.
        let _ = xbox.update(&XGamepad::default());
    }
}

fn plug_in() -> Result<Xbox360Wired<Client>, vigem_client::Error> {
    let mut xbox = Xbox360Wired::new(Client::connect()?, TargetId::XBOX360_WIRED);
    xbox.plugin()?;
    xbox.wait_ready()?;
    Ok(xbox)
}

fn to_xbox(input: &Input) -> XGamepad {
    let mut raw = match input.dpad {
        0 => XButtons::UP,
        1 => XButtons::UP | XButtons::RIGHT,
        2 => XButtons::RIGHT,
        3 => XButtons::RIGHT | XButtons::DOWN,
        4 => XButtons::DOWN,
        5 => XButtons::DOWN | XButtons::LEFT,
        6 => XButtons::LEFT,
        7 => XButtons::LEFT | XButtons::UP,
        _ => 0,
    };
    for (from, to) in [
        (Buttons::CROSS, XButtons::A),
        (Buttons::CIRCLE, XButtons::B),
        (Buttons::SQUARE, XButtons::X),
        (Buttons::TRIANGLE, XButtons::Y),
        (Buttons::L1, XButtons::LB),
        (Buttons::R1, XButtons::RB),
        (Buttons::L3, XButtons::LTHUMB),
        (Buttons::R3, XButtons::RTHUMB),
        (Buttons::OPTIONS, XButtons::START),
        (Buttons::CREATE | Buttons::TOUCHPAD, XButtons::BACK),
    ] {
        if input.buttons.has(from) {
            raw |= to;
        }
    }
    let axis = |v: u8| (i32::from(v) * 257 - 32768) as i16;
    XGamepad {
        buttons: XButtons { raw },
        left_trigger: input.l2,
        right_trigger: input.r2,
        thumb_lx: axis(input.left[0]),
        thumb_ly: !axis(input.left[1]), // Xbox has up as positive
        thumb_rx: axis(input.right[0]),
        thumb_ry: !axis(input.right[1]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resting_and_pulled_triggers_never_move_the_camera() {
        for (l2, r2) in [(0, 0), (255, 0), (0, 255), (255, 255)] {
            let x = to_xbox(&Input { l2, r2, ..Input::default() });
            assert!(x.thumb_rx.abs() < 400 && x.thumb_ry.abs() < 400);
            assert_eq!((x.left_trigger, x.right_trigger, x.buttons.raw), (l2, r2, 0));
        }
    }

    #[test]
    fn sticks_reach_full_range_with_up_positive() {
        let x = to_xbox(&Input { left: [0, 0], right: [255, 255], dpad: 1, ..Input::default() });
        assert_eq!((x.thumb_lx, x.thumb_ly), (i16::MIN, i16::MAX));
        assert_eq!((x.thumb_rx, x.thumb_ry), (i16::MAX, i16::MIN));
        assert_eq!(x.buttons.raw, XButtons::UP | XButtons::RIGHT);
    }
}
