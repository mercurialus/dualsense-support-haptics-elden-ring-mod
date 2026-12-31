//! Background loop: follows the game and drives the triggers, motors and light.
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::Ordering;
use std::thread::sleep;
use std::time::{Duration, Instant};

use dualsense::{Controller, Output};
use feedback::Engine;
use haptics::Actuators;

use crate::game::{Game, Globals};
use crate::process::Process;
use crate::shared::{self, PAD_READY, PREVIEW, QUIT, START_GAME, STATUS, Status, lock, log};
use crate::{GAME, pad};

const TICK: Duration = Duration::from_millis(10);
const RETRY: Duration = Duration::from_secs(2);
/// Re-send unchanged output this often, in case something overwrote it.
const REFRESH: Duration = Duration::from_millis(500);

pub fn run() {
    let mut engine = Engine::new(shared::config());
    let mut controller: Option<Controller> = None;
    let mut game: Option<Game<Process>> = None;
    let mut actuators: Option<Actuators> = None;
    let mut next_actuators = Instant::now();
    let (mut next_controller, mut next_game) = (Instant::now(), Instant::now());
    let (mut sent, mut sent_at) = (Output::default(), Instant::now());
    let (mut last, mut previewing) = (Instant::now(), false);
    let (mut failures, mut weapon_error) = (0, None);

    while !QUIT.load(Ordering::Relaxed) {
        sleep(TICK);
        let now = Instant::now();
        let config = shared::config();

        if controller.is_none() && now >= next_controller {
            controller = Controller::open().ok().flatten();
            // Over Bluetooth, the first report switches it to full, constant input.
            if controller.as_mut().is_some_and(|c| c.send(&Output::default()).is_err()) {
                controller = None;
            }
            next_controller = now + RETRY;
            sent = Output::default();
        }
        if game.as_ref().is_some_and(|g| !g.memory().is_running()) {
            log("The game closed.".into());
            game = None;
            pad::clear_game_vibration(); // in case it closed mid-rumble
        }
        if game.is_none() && now >= next_game {
            next_game = now + RETRY;
            match attach() {
                Ok(found) => {
                    failures = 0;
                    if found.is_some() {
                        log("Connected to the game.".into());
                    }
                    game = found;
                }
                Err(e) => {
                    // Normal for a few seconds while the game starts.
                    failures += 1;
                    if failures == 10 {
                        log(format!("Still can't read the game: {e}"));
                    }
                }
            }
        }
        let ready = PAD_READY.load(Ordering::Relaxed) || !config.virtual_pad;
        if ready && START_GAME.swap(false, Ordering::Relaxed) && game.is_none() {
            launch(&config.game_path, config.playstation_icons);
        }

        let player = game.as_mut().and_then(Game::player);
        if let Some(g) = &game
            && player.is_some()
            && g.weapon_error != weapon_error
        {
            weapon_error = g.weapon_error.clone();
            if let Some(e) = &weapon_error {
                log(format!("Weapon feel may be wrong: {e}"));
            }
        }

        let scene = preview();
        if scene.is_some() != previewing {
            previewing = scene.is_some();
            engine.tick(None, 0.0); // don't react to the jump between the two
        }
        engine.set_config(config.clone());
        let mut output = engine.tick(scene.or(player), last.elapsed().as_secs_f32());
        last = Instant::now();
        let vibration = pad::game_vibration()
            .map(|v| (f32::from(v) * config.game_vibration_strength).clamp(0.0, 255.0) as u8);
        output.rumble_strong = output.rumble_strong.max(vibration[0]);
        output.rumble_weak = output.rumble_weak.max(vibration[1]);

        // The actuators only exist as a USB audio device.
        let detailed = config.detailed_haptics && controller.as_ref().is_some_and(|c| !c.is_bluetooth());
        if !detailed || actuators.as_ref().is_some_and(Actuators::failed) {
            actuators = None;
        } else if actuators.is_none() && now >= next_actuators {
            next_actuators = now + RETRY;
            actuators = Actuators::open().ok();
            if actuators.is_some() {
                log("Detailed haptics ready.".into());
            }
        }
        if let Some(a) = &actuators {
            a.play(engine.cues());
            a.sustain(engine.charging(), vibration.map(|v| f32::from(v) / 255.0));
            // Plain rumble would switch the actuators over to motor emulation.
            (output.rumble_strong, output.rumble_weak) = (0, 0);
        }

        // While idle, leave the controller alone.
        let refresh = output != Output::default() && sent_at.elapsed() > REFRESH;
        if let Some(c) = &mut controller
            && (output != sent || refresh)
        {
            if c.send(&output).is_ok() {
                (sent, sent_at) = (output, Instant::now());
            } else {
                controller = None;
            }
        }
        *lock(&STATUS) = Status {
            controller: controller.as_ref().map(|c| if c.is_bluetooth() { "Bluetooth" } else { "USB" }),
            detailed_haptics: actuators.is_some(),
            game_running: game.is_some(),
            player,
        };
    }
}

fn preview() -> Option<feedback::Snapshot> {
    let mut preview = lock(&PREVIEW);
    let (scene, start) = (*preview)?;
    let snapshot = scene.at(start.elapsed().as_secs_f32());
    if snapshot.is_none() {
        *preview = None;
    }
    snapshot
}

fn attach() -> Result<Option<Game<Process>>, String> {
    let Some(process) = Process::open(GAME).map_err(|e| e.to_string())? else {
        return Ok(None);
    };
    let globals = Globals::find_in(&process, process.base)
        .ok_or("still starting, or an unsupported game version")?;
    let base = process.base;
    Ok(Some(Game::new(process, base, globals)))
}

/// The command that starts the game, through the me3 mod loader for the icons.
fn game_command(game: &Path, me3: Option<(&Path, &Path)>) -> Command {
    let Some((me3, profile)) = me3 else { return Command::new(game) };
    let mut command = Command::new(me3);
    command
        .args(["launch", "--game", "eldenring", "--skip-steam-init", "true", "--no-mem-patch", "true"])
        // The game crashes on start with both of these me3 extras on.
        .args(["--show-logos", "true", "--no-boot-boost", "true", "--exe"])
        .arg(game)
        .arg("--profile")
        .arg(profile)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    command
}

fn launch(path: &str, icons: bool) {
    let path = Path::new(path.trim());
    let folder = path.parent().unwrap_or(Path::new("."));
    let here = std::env::current_exe().unwrap_or_default();
    let (me3, profile) = (here.with_file_name("me3").join("me3.exe"), here.with_file_name("icons.me3"));
    let found = me3.is_file() && profile.is_file();
    if icons && !found {
        log("PlayStation icons are off: me3 or icons.me3 is missing next to the app.".into());
    }
    let mut command = game_command(path, (icons && found).then_some((&me3, &profile)));
    match command.current_dir(folder).spawn() {
        Ok(_) => log("Starting Elden Ring...".into()),
        Err(e) => log(format!("Couldn't start {}: {e}", path.display())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_the_game_directly_or_through_me3() {
        let game = Path::new(r"C:\a b\eldenring.exe");
        let direct = game_command(game, None);
        assert_eq!((direct.get_program(), direct.get_args().count()), (game.as_os_str(), 0));
        let (me3, profile) = (Path::new("me3.exe"), Path::new("icons.me3"));
        let modded = game_command(game, Some((me3, profile)));
        let args: Vec<_> = modded.get_args().collect();
        assert_eq!(modded.get_program(), me3);
        assert_eq!(args[0], "launch");
        assert!(args.windows(2).any(|w| w == ["--exe".as_ref(), game.as_os_str()]));
        assert!(args.windows(2).any(|w| w == ["--profile".as_ref(), profile.as_os_str()]));
    }
}
