# Elden Ring DualSense

Adaptive triggers, detailed haptics and a health light bar for the DualSense.
Bluetooth has everything except detailed haptics: effects use plain rumble, and
footsteps and hoofbeats are left out. Offline play only.

This is a companion app that runs beside the game. It only reads the game's
memory, and no game files or saves are changed. The optional PlayStation button
icons are different: they start the game through the me3 mod loader, which loads
its own code into the game.

It also shows the DualSense to the game as an Xbox controller. The game would
otherwise mistake L2/R2 for the right stick, which spins the camera. This needs
ViGEmBus and HidHide. While the app runs, the real DualSense is hidden from
programs not on HidHide's allowed list; it is unhidden when the app closes.

## Use

1. Close DS4Windows, DSX and Steam Input for this controller.
2. Connect the DualSense by USB or Bluetooth, then run `dist\er_dualsense.exe`. It starts the game
   for you (`game_path` in the settings). Leave its window open.
3. Load a character. The window shows your live state.
4. In the game's options, turn Vibration up; the app passes it on.

Sliders in the window apply at once and are saved to `dist\er_dualsense.toml`.
The test buttons work without the game. Close the window to stop.

If the camera spins, the game started before the app: disconnect the controller,
wait a few seconds and connect it again. Switching between USB and Bluetooth
mid-game can cause this too, so choose one before starting.

If the app is killed and other programs can't see the controller, run the app
again and close its window, or remove the device in HidHide's Devices tab.

Buttons: Cross = A, Circle = B, Square = X, Triangle = Y, Options = Start,
Create or touchpad click = Back.

## PlayStation button icons

1. Put the contents of `bin` from the me3 release (tested with 0.14.0,
   https://github.com/garyttierney/me3) in `dist\me3`.
2. Copy `icons.me3` to `dist`.
3. Run `python tools\playstation_icons.py "<game folder>" dist\icons`. Repeat
   this after a game update.

The app then starts the game with the icons, unless you turn them off in its
window. The controller picture in the game's settings stays an Xbox one.

## Status

Reading the game works on executable version 2.2.0.0. Riding effects use
Torrent's own animations; his hoofbeat timing within a stride is estimated.
Attack effects were
worked out from recordings of a curved greatsword; other weapons may differ.

## Build and test

    $env:ER_EXE = "C:\Games\ELDEN RING\Game\eldenring.exe"   # optional extra check
    cargo test
    cargo build --release
    target\release\tester.exe            # step through the trigger effects
    target\release\tester.exe --measure  # measure input speed, rumble and haptics

Then copy `target\release\er_dualsense.exe` and `er_dualsense.toml` to `dist`.

## Layout

- `crates/dualsense`: controller protocol
- `crates/feedback`: which effect plays when; tune the feel here
- `crates/haptics`: haptic waveforms (`synth.rs`), played as USB audio
- `crates/app`: settings window (`window.rs`), main loop (`drive.rs`), reads the game (`game.rs`), virtual controller (`pad.rs`),
  hiding the real one (`hide.rs`)
- `crates/tester`: effect demo
