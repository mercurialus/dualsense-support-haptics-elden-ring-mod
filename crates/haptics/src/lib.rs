//! Plays haptic waveforms on the DualSense's left and right actuators, which
//! are channels 3 and 4 of its USB audio device.
mod synth;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, ErrorKind, Stream, StreamConfig};
use feedback::Cue;
use synth::Synth;

pub struct Actuators {
    synth: Arc<Mutex<Synth>>,
    failed: Arc<AtomicBool>,
    _stream: Stream,
}

impl Actuators {
    pub fn open() -> Result<Self, String> {
        let text = |e: cpal::Error| e.to_string();
        let device = cpal::default_host()
            .output_devices()
            .map_err(text)?
            .find(|d| {
                d.description().is_ok_and(|i| format!("{i:?}").contains("DualSense"))
                    && d.default_output_config().is_ok_and(|c| c.channels() >= 4)
            })
            .ok_or("the DualSense's audio device was not found")?;
        let config = device.default_output_config().map_err(text)?;
        let (channels, rate) = (config.channels(), config.sample_rate());

        let synth = Arc::new(Mutex::new(Synth::new(rate as f32)));
        let failed = Arc::new(AtomicBool::new(false));
        let (source, flag) = (synth.clone(), failed.clone());
        let stream = device
            .build_output_stream(
                StreamConfig { channels, sample_rate: rate, buffer_size: BufferSize::Default },
                move |data: &mut [f32], _| {
                    let mut synth = source.lock().unwrap_or_else(PoisonError::into_inner);
                    for frame in data.chunks_mut(channels.into()) {
                        let sides = synth.next();
                        frame.fill(0.0); // the first two channels are the speaker
                        if let Some(actuators) = frame.get_mut(2..4) {
                            actuators.copy_from_slice(&sides);
                        }
                    }
                },
                move |e| {
                    // A late buffer is only a glitch; anything else needs reopening.
                    if !matches!(e.kind(), ErrorKind::Xrun | ErrorKind::RealtimeDenied) {
                        flag.store(true, Ordering::Relaxed);
                    }
                },
                None,
            )
            .map_err(text)?;
        stream.play().map_err(text)?;
        Ok(Self { synth, failed, _stream: stream })
    }

    /// Whether the device has gone away and needs to be opened again.
    pub fn failed(&self) -> bool {
        self.failed.load(Ordering::Relaxed)
    }

    pub fn play(&self, cues: &[(Cue, f32)]) {
        if !cues.is_empty() {
            let mut synth = self.synth.lock().unwrap_or_else(PoisonError::into_inner);
            cues.iter().for_each(|&(cue, strength)| synth.play(cue, strength));
        }
    }

    /// Sets the ongoing effects: a charging attack, and the game's own strong
    /// and weak vibration. All 0.0-1.0.
    pub fn sustain(&self, charge: f32, game: [f32; 2]) {
        self.synth.lock().unwrap_or_else(PoisonError::into_inner).sustain(charge, game);
    }
}
