//! State shared between the window and the background threads.
use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use feedback::{Config, Preview, Snapshot};

pub static QUIT: AtomicBool = AtomicBool::new(false);
/// The controller is safe for the game to use.
pub static PAD_READY: AtomicBool = AtomicBool::new(false);
/// Someone asked for the game to be started.
pub static START_GAME: AtomicBool = AtomicBool::new(false);

pub static CONFIG: Mutex<Option<Config>> = Mutex::new(None);
pub static PREVIEW: Mutex<Option<(Preview, Instant)>> = Mutex::new(None);
pub static STATUS: Mutex<Status> = Mutex::new(Status::new());
static LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());

#[derive(Clone, Debug)]
pub struct Status {
    /// "USB" or "Bluetooth".
    pub controller: Option<&'static str>,
    pub detailed_haptics: bool,
    pub game_running: bool,
    pub player: Option<Snapshot>,
}

impl Status {
    const fn new() -> Self {
        Self { controller: None, detailed_haptics: false, game_running: false, player: None }
    }
}

/// Locks, carrying on even if another thread panicked while holding it.
pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn config() -> Config {
    lock(&CONFIG).clone().unwrap_or_default()
}

pub fn log(line: String) {
    let mut log = lock(&LOG);
    if log.len() >= 100 {
        log.remove(0);
    }
    log.push(line);
}

pub fn log_lines() -> Vec<String> {
    lock(&LOG).clone()
}
