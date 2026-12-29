use std::f32::consts::TAU;

use feedback::{Cue, Gait, Hand, Stride};

const LEFT: [f32; 2] = [1.0, 0.15];
const RIGHT: [f32; 2] = [0.15, 1.0];
const BOTH: [f32; 2] = [1.0, 1.0];
const MAX_VOICES: usize = 32;

/// One layer of an effect: a gliding tone mixed with rough noise, with a quick
/// attack and a smooth decay.
#[derive(Clone, Copy)]
struct Voice {
    /// Seconds before it starts.
    delay: f32,
    length: f32,
    attack: f32,
    /// Frequency at the start and end, in Hz. Lower feels heavier.
    from: f32,
    to: f32,
    level: f32,
    /// 0.0 is a pure tone, 1.0 is all noise.
    noise: f32,
    sides: [f32; 2],
    age: f32,
    phase: f32,
    smooth: f32,
}

fn voice(from: f32, to: f32, length: f32, level: f32) -> Voice {
    Voice {
        delay: 0.0, length, attack: 0.004, from, to, level, noise: 0.0, sides: BOTH,
        age: 0.0, phase: 0.0, smooth: 0.0,
    }
}

impl Voice {
    fn after(self, delay: f32) -> Self {
        Self { delay, ..self }
    }
    fn attack(self, attack: f32) -> Self {
        Self { attack, ..self }
    }
    fn noise(self, noise: f32) -> Self {
        Self { noise, ..self }
    }
    fn on(self, sides: [f32; 2]) -> Self {
        Self { sides, ..self }
    }

    fn next(&mut self, dt: f32, random: f32) -> f32 {
        if self.delay > 0.0 {
            self.delay -= dt;
            return 0.0;
        }
        let progress = (self.age / self.length).min(1.0);
        let frequency = self.from + (self.to - self.from) * progress;
        self.phase = (self.phase + frequency * dt).fract();
        // Noise is softened, as the actuators can't follow high frequencies.
        self.smooth += (random - self.smooth) * (TAU * 1.5 * frequency * dt).min(1.0);
        let envelope = (self.age / self.attack).min(1.0) * (1.0 - progress).powi(2);
        self.age += dt;
        let tone = (self.phase * TAU).sin();
        self.level * envelope * (tone * (1.0 - self.noise) + 4.0 * self.smooth * self.noise)
    }
}

pub struct Synth {
    dt: f32,
    voices: Vec<Voice>,
    seed: u32,
    /// Charge, game strong and game weak: wanted and current levels.
    target: [f32; 3],
    level: [f32; 3],
    phase: [f32; 3],
}

impl Synth {
    pub fn new(rate: f32) -> Self {
        Self {
            dt: 1.0 / rate,
            voices: Vec::with_capacity(MAX_VOICES),
            seed: 0x9E37_79B9,
            target: [0.0; 3],
            level: [0.0; 3],
            phase: [0.0; 3],
        }
    }

    pub fn sustain(&mut self, charge: f32, [strong, weak]: [f32; 2]) {
        self.target = [charge, strong, weak].map(|v| v.clamp(0.0, 2.0));
    }

    pub fn play(&mut self, cue: Cue, strength: f32) {
        if strength <= 0.0 {
            return;
        }
        let mut add = |v: Voice| {
            if self.voices.len() < MAX_VOICES {
                self.voices.push(Voice { level: v.level * strength, ..v });
            }
        };
        match cue {
            Cue::Strike { heft, heavy, hand } => {
                let sides = match hand {
                    Hand::Left => LEFT,
                    Hand::Right => RIGHT,
                    Hand::Both => BOTH,
                };
                let power = if heavy { 1.0 } else { 0.7 };
                // Air rushing past, then the weight of the swing.
                add(voice(180.0, 90.0, 0.14 + 0.1 * heft, 0.35 * power).noise(0.8).attack(0.03).on(sides));
                add(voice(95.0 - 35.0 * heft, 45.0, 0.12 + 0.2 * heft, (0.45 + 0.5 * heft) * power)
                    .after(0.03).on(sides));
                if heavy {
                    add(voice(50.0, 35.0, 0.25 + 0.2 * heft, 0.5 + 0.3 * heft).after(0.05));
                }
            }
            Cue::Slam { heft, heavy } => {
                let power = if heavy { 1.0 } else { 0.75 };
                add(voice(150.0, 60.0, 0.05, 0.8 * power).noise(0.5));
                add(voice(65.0, 32.0, 0.35 + 0.25 * heft, (0.8 + 0.2 * heft) * power));
                // Debris settling on either side.
                add(voice(120.0, 70.0, 0.3, 0.25 * power).noise(1.0).after(0.08).on(LEFT));
                add(voice(140.0, 80.0, 0.3, 0.25 * power).noise(1.0).after(0.13).on(RIGHT));
            }
            Cue::Bounce => {
                add(voice(140.0, 70.0, 0.04, 1.0).attack(0.001));
                add(voice(125.0, 120.0, 0.3, 0.6).attack(0.001).on(RIGHT));
                add(voice(175.0, 170.0, 0.22, 0.4).attack(0.001));
            }
            Cue::Skill => {
                add(voice(60.0, 200.0, 0.35, 0.4).attack(0.2));
                add(voice(100.0, 220.0, 0.35, 0.2).attack(0.2).noise(0.7));
            }
            Cue::Exert { heft } => {
                add(voice(170.0, 90.0, 0.05, 0.6).attack(0.001));
                add(voice(75.0, 45.0, 0.12 + 0.1 * heft, 0.4 + 0.3 * heft));
            }
            Cue::Hurt { lost } => {
                let force = (0.55 + lost).min(1.0);
                add(voice(190.0, 80.0, 0.06, force).noise(0.4).attack(0.001));
                add(voice(80.0, 35.0, 0.2 + 0.5 * lost, force));
                add(voice(60.0, 40.0, 0.18, 0.4 * force).after(0.11));
            }
            Cue::Sting => add(voice(160.0, 130.0, 0.05, 0.25)),
            Cue::Death => {
                add(voice(90.0, 30.0, 1.6, 0.9).attack(0.02));
                add(voice(60.0, 30.0, 1.4, 0.3).noise(1.0).attack(0.3));
            }
            Cue::Roll => {
                // Shoulder, then back, passing from one hand to the other.
                add(voice(80.0, 50.0, 0.12, 0.5).on(LEFT));
                add(voice(110.0, 70.0, 0.35, 0.25).noise(1.0).attack(0.08));
                add(voice(75.0, 45.0, 0.16, 0.55).after(0.2).on(RIGHT));
            }
            Cue::Heartbeat => {
                add(voice(50.0, 38.0, 0.12, 0.5).attack(0.01));
                add(voice(45.0, 35.0, 0.16, 0.35).attack(0.01).after(0.17));
            }
            Cue::Step { left, gait } => {
                let (level, length) = match gait {
                    Gait::Walk => (0.1, 0.05),
                    Gait::Run => (0.17, 0.06),
                    Gait::Sprint => (0.24, 0.07),
                };
                let sides = if left { LEFT } else { RIGHT };
                add(voice(90.0, 55.0, length, level).on(sides));
                add(voice(170.0, 120.0, 0.03, level * 0.6).noise(0.8).on(sides));
            }
            Cue::Hoof { left, stride } => {
                let (level, length) = match stride {
                    Stride::Walk => (0.2, 0.07),
                    Stride::Canter => (0.32, 0.07),
                    Stride::Gallop => (0.4, 0.065),
                    Stride::Sprint => (0.5, 0.065),
                };
                let sides = if left { LEFT } else { RIGHT };
                // A dull thump with the clop of the hoof on top.
                add(voice(75.0, 42.0, length, level).attack(0.002).on(sides));
                add(voice(190.0, 140.0, 0.025, level * 0.6).noise(0.4).attack(0.001).on(sides));
            }
            Cue::MountJump { second: false } => add(voice(45.0, 95.0, 0.16, 0.5)),
            Cue::MountJump { second: true } => {
                // Lighter and airier: he springs off nothing.
                add(voice(80.0, 170.0, 0.2, 0.4));
                add(voice(120.0, 200.0, 0.25, 0.3).noise(0.9).attack(0.05));
            }
            Cue::MountLand => {
                // Front hooves, then hind.
                add(voice(80.0, 38.0, 0.18, 0.7).attack(0.002));
                add(voice(170.0, 90.0, 0.06, 0.4).noise(0.7));
                add(voice(65.0, 35.0, 0.2, 0.6).after(0.09));
            }
            Cue::Jump => add(voice(60.0, 110.0, 0.1, 0.25)),
            Cue::Land => {
                add(voice(85.0, 42.0, 0.14, 0.5));
                add(voice(160.0, 100.0, 0.05, 0.25).noise(0.8));
            }
        }
    }

    /// The next sample for the left and right actuators.
    pub fn next(&mut self) -> [f32; 2] {
        let mut out = [0.0; 2];
        for v in &mut self.voices {
            // xorshift
            self.seed ^= self.seed << 13;
            self.seed ^= self.seed >> 17;
            self.seed ^= self.seed << 5;
            let sample = v.next(self.dt, self.seed as f32 / u32::MAX as f32 * 2.0 - 1.0);
            out[0] += sample * v.sides[0];
            out[1] += sample * v.sides[1];
        }
        self.voices.retain(|v| v.age < v.length);

        for i in 0..3 {
            // Glide over about 10 ms, to avoid clicks.
            self.level[i] += (self.target[i] - self.level[i]) * (100.0 * self.dt);
        }
        let [charge, strong, weak] = self.level;
        for (phase, hz) in self.phase.iter_mut().zip([45.0 + 60.0 * charge.min(1.0), 60.0, 170.0]) {
            *phase = (*phase + hz * self.dt).fract();
        }
        let tone = self.phase.map(|p| (p * TAU).sin());
        let sustained = 0.35 * charge * tone[0] + 0.4 * strong * tone[1] + 0.5 * weak * tone[2];
        // Overlapping effects are squeezed rather than clipped.
        out.map(|v| (v + sustained).tanh())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: usize = 48_000;

    /// Average power on each side over `seconds`, checking every sample.
    fn power(synth: &mut Synth, seconds: f32) -> [f32; 2] {
        let n = (seconds * RATE as f32) as usize;
        let mut sum = [0.0; 2];
        for _ in 0..n {
            for (sum, v) in sum.iter_mut().zip(synth.next()) {
                assert!(v.is_finite() && v.abs() <= 1.0);
                *sum += v * v;
            }
        }
        sum.map(|s| (s / n as f32).sqrt())
    }

    #[test]
    fn every_cue_is_felt_and_then_ends() {
        let step = |gait| Cue::Step { left: true, gait };
        for cue in [
            Cue::Strike { heft: 0.0, heavy: false, hand: Hand::Right }, Cue::Slam { heft: 0.5, heavy: true },
            Cue::Bounce, Cue::Skill, Cue::Exert { heft: 0.3 }, Cue::Hurt { lost: 0.9 }, Cue::Sting, Cue::Death,
            Cue::Roll, Cue::Heartbeat, step(Gait::Walk), step(Gait::Run), step(Gait::Sprint), Cue::Jump, Cue::Land,
            Cue::Hoof { left: true, stride: Stride::Walk }, Cue::Hoof { left: true, stride: Stride::Sprint },
            Cue::MountJump { second: false }, Cue::MountJump { second: true }, Cue::MountLand,
        ] {
            let mut s = Synth::new(RATE as f32);
            s.play(cue, 1.0);
            assert!(power(&mut s, 0.1)[0] > 0.005, "{cue:?}");
            power(&mut s, 2.0);
            assert_eq!(power(&mut s, 0.1), [0.0; 2], "{cue:?} never ends");
            s.play(cue, 0.0);
            assert_eq!(power(&mut s, 0.1), [0.0; 2]);
        }
    }

    #[test]
    fn sides_and_weight_are_distinct() {
        let strike = |heft, heavy, hand| {
            let mut s = Synth::new(RATE as f32);
            s.play(Cue::Strike { heft, heavy, hand }, 1.0);
            power(&mut s, 0.5)
        };
        let [left, right] = strike(0.5, false, Hand::Right);
        assert!(right > 3.0 * left);
        let [left, right] = strike(0.5, false, Hand::Left);
        assert!(left > 3.0 * right);
        assert!(strike(1.0, false, Hand::Both)[0] > 1.3 * strike(0.0, false, Hand::Both)[0]);
        assert!(strike(0.5, true, Hand::Both)[0] > 1.2 * strike(0.5, false, Hand::Both)[0]);
    }

    #[test]
    fn many_effects_at_once_stay_in_range() {
        let mut s = Synth::new(RATE as f32);
        (0..100).for_each(|_| s.play(Cue::Hurt { lost: 1.0 }, 2.0));
        s.sustain(2.0, [2.0, 2.0]);
        power(&mut s, 0.5);
        s.sustain(0.0, [0.0; 2]);
        power(&mut s, 2.0);
        assert!(power(&mut s, 0.1)[0] < 1e-6);
    }
}
