//! Companion app: reads the running game and drives the DualSense.
//! It opens the game read-only, so it can't change the game or its saves.
#![cfg_attr(not(test), windows_subsystem = "windows")]

mod drive;
mod game;
mod hide;
mod pad;
mod process;
mod shared;
mod window;

use std::fs::{self, File};
use std::io;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::thread;

use eframe::egui;
use feedback::Config;
use process::Process;
use shared::{CONFIG, PAD_READY, QUIT, START_GAME, lock, log};

const GAME: &str = "eldenring.exe";

fn main() -> eframe::Result {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() == Some(hide::GUARD) {
        hide::run_guard(&args.next().unwrap_or_default());
        return Ok(());
    }

    let exe = std::env::current_exe().unwrap_or_default();
    // Two copies would fight over the controller. The lock ends with us.
    let instance = File::create(exe.with_extension("lock"));
    if instance.as_ref().is_ok_and(|f| f.try_lock().is_err()) {
        return Ok(());
    }

    let path = exe.with_file_name("er_dualsense.toml");
    let config = load_config(&path);
    *lock(&CONFIG) = Some(config.clone());
    if matches!(Process::open(GAME), Ok(Some(_))) {
        if config.virtual_pad {
            log("Elden Ring was already running. If the camera spins, unplug the \
                 controller, wait a few seconds and plug it back in.".into());
        }
    } else if !config.game_path.trim().is_empty() {
        START_GAME.store(true, Ordering::Relaxed);
    }

    let mut threads = vec![thread::spawn(drive::run)];
    if config.virtual_pad {
        threads.push(thread::spawn(|| pad::run(&QUIT, &PAD_READY)));
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([520.0, 680.0]),
        ..Default::default()
    };
    let result = eframe::run_native(
        "Elden Ring DualSense",
        options,
        Box::new(|_| Ok(Box::new(window::Window::new(config, path)))),
    );
    // Release the triggers and unhide the controller before exiting.
    QUIT.store(true, Ordering::Relaxed);
    for t in threads {
        let _ = t.join();
    }
    result
}

fn load_config(path: &Path) -> Config {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) => {
            log(format!("Using default settings ({e})."));
            return Config::default();
        }
    };
    toml::from_str(&text).unwrap_or_else(|e| {
        // Keep the broken file, since saving would replace it.
        let backup = path.with_extension("toml.bak");
        let _ = fs::copy(path, &backup);
        log(format!("Settings file has a mistake, so defaults are in use. Copy kept at {}: {e}", backup.display()));
        Config::default()
    })
}

fn save_config(path: &Path, config: &Config) -> io::Result<()> {
    let text = toml::to_string(config).map_err(io::Error::other)?;
    // Replace in one step, so a crash can't leave half a file.
    let partial = path.with_extension("toml.new");
    fs::write(&partial, text)?;
    fs::rename(partial, path)
}
