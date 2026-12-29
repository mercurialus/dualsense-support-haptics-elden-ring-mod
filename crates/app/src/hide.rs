//! Hides the real DualSense from other programs while we run, using HidHide.
//! Without this the game also reads it as a generic gamepad and mistakes the
//! triggers for the right stick, which spins the camera.
use std::io;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::Duration;

const CLI: &str = r"C:\Program Files\Nefarius Software Solutions\HidHide\x64\HidHideCLI.exe";

/// First argument that makes this program act as the unhide helper.
pub const GUARD: &str = "--unhide-on-exit";
const NO_WINDOW: u32 = 0x0800_0000;

/// The devices we have hidden, each with the helper that will unhide it when
/// this is dropped or the app ends in any other way.
#[derive(Default)]
pub struct Hidden(Vec<(String, Child)>);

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
            if !self.0.iter().any(|(hidden, _)| *hidden == device) {
                let guard = guard(&device)?;
                self.0.push((device.clone(), guard));
                cli(&["--dev-hide", &device])?;
            }
        }
        cli(&["--cloak-on"])?;
        Ok(())
    }
}

impl Drop for Hidden {
    fn drop(&mut self) {
        for (_, guard) in &mut self.0 {
            drop(guard.stdin.take());
            let _ = guard.wait();
        }
    }
}

/// Starts another copy of this program that unhides `device` once we end.
fn guard(device: &str) -> Result<Child, String> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    Command::new(me)
        .args([GUARD, device])
        .stdin(Stdio::piped())
        .creation_flags(NO_WINDOW)
        .spawn()
        .map_err(|e| format!("couldn't start the unhide helper: {e}"))
}

/// The helper's side. Its input closes when the app ends, even if it crashes
/// or is killed, so the controller can't be left hidden.
pub fn run_guard(device: &str) {
    let _ = io::copy(&mut io::stdin(), &mut io::sink());
    for _ in 0..5 {
        if cli(&["--dev-unhide", device]).is_ok() {
            return;
        }
        sleep(Duration::from_millis(500));
    }
}

fn cli(args: &[&str]) -> Result<String, String> {
    let output = Command::new(CLI)
        .args(args)
        .stdin(Stdio::null())
        .creation_flags(NO_WINDOW)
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
