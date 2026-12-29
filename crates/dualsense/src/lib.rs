//! DualSense input, adaptive triggers, rumble and light bar over USB or Bluetooth.
mod input;
mod report;
mod trigger;

pub use input::{Buttons, Input, Reader};
pub use report::{Output, bluetooth_report, usb_report};
pub use trigger::Trigger;

use hidapi::{BusType, HidApi, HidDevice, HidError};

const SONY: u16 = 0x054C;
const PRODUCTS: [u16; 2] = [0x0CE6, 0x0DF2]; // DualSense, DualSense Edge

fn open_device() -> Result<Option<(HidDevice, bool)>, HidError> {
    let api = HidApi::new()?;
    let Some(info) = api.device_list().find(|d| {
        d.vendor_id() == SONY
            && PRODUCTS.contains(&d.product_id())
            && d.usage_page() == 1
            && d.usage() == 5
    }) else {
        return Ok(None);
    };
    Ok(Some((info.open_device(&api)?, matches!(info.bus_type(), BusType::Bluetooth))))
}

pub struct Controller {
    device: HidDevice,
    bluetooth: bool,
    sequence: u8,
    first: bool,
    rumbling: bool,
}

impl Controller {
    /// Opens the first connected DualSense, or `None` if there isn't one.
    pub fn open() -> Result<Option<Self>, HidError> {
        Ok(open_device()?.map(|(device, bluetooth)| Self {
            device,
            bluetooth,
            sequence: 0,
            first: true,
            rumbling: false,
        }))
    }

    pub fn is_bluetooth(&self) -> bool {
        self.bluetooth
    }

    pub fn send(&mut self, output: &Output) -> Result<(), HidError> {
        // Only claim the motors while we use them (plus one report to stop
        // them), so the game's own vibration isn't constantly overwritten.
        let active = output.rumble_strong > 0 || output.rumble_weak > 0;
        let common = output.encode(active || self.rumbling, self.first);
        if self.bluetooth {
            self.device.write(&bluetooth_report(&common, self.sequence))?;
            self.sequence = (self.sequence + 1) & 0x0F;
        } else {
            self.device.write(&usb_report(&common))?;
        }
        self.rumbling = active;
        self.first = false;
        Ok(())
    }
}

impl Drop for Controller {
    fn drop(&mut self) {
        // Never leave the triggers stiff or the motors running.
        self.rumbling = true;
        let _ = self.send(&Output::default());
    }
}
