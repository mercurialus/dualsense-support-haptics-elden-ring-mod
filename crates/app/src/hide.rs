//! Hides the real DualSense from other programs while we run, using HidHide.
//! Without this the game also reads it as a generic gamepad and mistakes the
//! triggers for the right stick, which spins the camera.
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};

const CLI: &str = r"C:\Program Files\Nefarius Software Solutions\HidHide\x64\HidHideCLI.exe";

/// The devices we have hidden. Unhides them when dropped.
#[derive(Default)]
pub struct Hidden(Vec<String>);

impl Hidden {
    /// Hides every connected DualSense from all programs except registered
    /// ones. They stay hidden while unplugged, so that no other program can
    /// grab one as it reconnects.
    pub fn add_connected(&mut self) -> Result<(), String> {
        if !Path::new(CLI).exists() {
            return Err("HidHide is not installed".into());
        }
        let me = std::env::current_exe().map_err(|e| e.to_string())?;
        cli(&["--app-reg", &me.to_string_lossy()])?;
        for device in dualsense_paths(&cli(&["--dev-gaming"])?) {
            if !self.0.contains(&device) {
                cli(&["--dev-hide", &device])?;
                self.0.push(device);
            }
        }
        cli(&["--cloak-on"])?;
        Ok(())
    }
}

impl Drop for Hidden {
    fn drop(&mut self) {
        for device in &self.0 {
            if let Err(e) = cli(&["--dev-unhide", device]) {
                eprintln!("Couldn't unhide the controller: {e}");
            }
        }
    }
}

fn cli(args: &[&str]) -> Result<String, String> {
    let output = Command::new(CLI)
        .args(args)
        .stdin(Stdio::null())
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .output()
        .map_err(|e| e.to_string())?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        let error = String::from_utf8_lossy(&output.stderr);
        Err(format!("HidHide {} failed: {}", args[0], error.trim()))
    }
}

/// Picks the DualSense instance paths out of HidHide's JSON device list.
fn dualsense_paths(json: &str) -> Vec<String> {
    json.split("\"deviceInstancePath\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').nth(1))
        .map(|path| path.replace(r"\\", r"\"))
        .filter(|path| {
            // USB paths use "PID_0CE6", Bluetooth ones "PID&0CE6".
            let path = path.to_uppercase().replace("PID&", "PID_");
            path.contains("054C") && (path.contains("PID_0CE6") || path.contains("PID_0DF2"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_only_the_dualsense() {
        let json = r#"[ { "devices" : [
            { "deviceInstancePath" : "HID\\VID_054C&PID_0CE6&MI_03\\8&1&0&0000" , "x" : "" },
            { "deviceInstancePath" : "HID\\{00001124}_VID&0002054C_PID&0CE6\\9&3" },
            { "deviceInstancePath" : "HID\\VID_045E&PID_028E&IG_00\\3&2" } ] } ]"#;
        assert_eq!(
            dualsense_paths(json),
            [r"HID\VID_054C&PID_0CE6&MI_03\8&1&0&0000", r"HID\{00001124}_VID&0002054C_PID&0CE6\9&3"]
        );
    }
}
