//! Turns game state into controller output. No game or hardware access, so all
//! of it can be tested without Elden Ring.
use dualsense::{Output, Trigger};
use serde::{Deserialize, Serialize};

mod cue;
mod preview;
mod ride;
pub use cue::{Cue, Gait, Hand};
pub use preview::Preview;
pub use ride::Stride;
use ride::{Hooves, Leap};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weapon {
    Melee,
    Bow,
    Greatbow,
    Crossbow,
    Catalyst,
    Shield,
}

impl Weapon {
    /// From `wepType` in EquipParamWeapon.
    pub fn from_type(wep_type: u16) -> Self {
        match wep_type {
            50 | 51 => Self::Bow,
            53 => Self::Greatbow,
            55 | 56 => Self::Crossbow,
            57 | 61 => Self::Catalyst,
            65 | 67 | 69 => Self::Shield,
            _ => Self::Melee,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Held {
    pub weapon: Weapon,
    pub weight: f32,
}

/// One frame of what the player is doing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snapshot {
    pub hp: i32,
    pub max_hp: i32,
    pub stamina: i32,
    pub max_stamina: i32,
    pub dodging: bool,
    /// Set for the few frames in which an attack comes through.
    pub striking: bool,
    /// Current animation, and how many seconds into it we are.
    pub animation: i32,
    pub animation_time: f32,
    /// The mount's animation and time, while riding.
    pub mount: Option<(i32, f32)>,
    /// Weapon used by R2.
    pub main: Held,
    /// Off-hand item, or `None` when two-handing.
    pub off: Option<Held>,
}

/// What an animation ID means for feedback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Move {
    Other,
    Light,
    Heavy,
    /// Heavy attack while R2 is held.
    Charging,
    LightLanding,
    HeavyLanding,
    /// The weapon bounced off something solid.
    Bounce,
    Skill,
}

impl Move {
    /// IDs are `<weapon class><move>` with a six-digit move. Moves repeat every
    /// 2000 for each way of holding the weapon; the left hand is at 35000.
    /// On horseback, 38000 is the right side and 39000 the left.
    /// Worked out by recording attacks with a curved greatsword.
    fn from_animation(id: i32) -> Self {
        if id >= 600_000_000 {
            return Self::Skill;
        }
        let step = id % 1_000_000;
        if !(20_000_000..100_000_000).contains(&id) || !(30_000..40_000).contains(&step) {
            return Self::Other;
        }
        if step >= 38_000 {
            return match step % 1000 {
                100 => Self::Charging,
                101..200 => Self::Heavy,
                900..1000 => Self::Bounce,
                _ => Self::Light,
            };
        }
        let step = if step / 1000 == 35 { step - 35_000 } else { step % 2000 };
        match step {
            500..600 if step % 10 == 0 => Self::Charging,
            500..600 | 1200..1270 => Self::Heavy,
            1070..1080 => Self::LightLanding,
            1270..1280 => Self::HeavyLanding,
            1900..2000 => Self::Bounce,
            _ => Self::Light,
        }
    }

    fn is_heavy(self) -> bool {
        matches!(self, Self::Heavy | Self::Charging | Self::HeavyLanding | Self::Skill)
    }
}

/// Strengths are 0.0 (off) to 2.0, with 1.0 being normal.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)] // unknown keys are ignored, so older files still load
pub struct Config {
    /// Scales both triggers.
    pub trigger_strength: f32,
    pub r2_strength: f32,
    pub l2_strength: f32,
    /// Scales every rumble below, except the game's own vibration.
    pub rumble_strength: f32,
    pub attack_rumble: f32,
    pub charge_rumble: f32,
    pub damage_rumble: f32,
    pub roll_rumble: f32,
    pub heartbeat_rumble: f32,
    /// Footsteps, jumps and landings. Only with `detailed_haptics`.
    pub movement_rumble: f32,
    /// Torrent's hoofbeats, jumps and landings. Only with `detailed_haptics`.
    pub mount_rumble: f32,
    /// Use the left and right actuators over USB instead of plain rumble.
    pub detailed_haptics: bool,
    /// The game's own vibration (needs `virtual_pad`).
    pub game_vibration_strength: f32,
    pub health_light: bool,
    /// Present the DualSense to the game as an Xbox controller, and hide the
    /// real one. Turn off when using Steam Input or DS4Windows instead.
    pub virtual_pad: bool,
    /// Show PlayStation buttons in the game, by starting it through me3.
    pub playstation_icons: bool,
    /// Game executable to start once the controller is ready; empty for none.
    pub game_path: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            trigger_strength: 1.0,
            r2_strength: 1.0,
            l2_strength: 1.0,
            rumble_strength: 1.0,
            attack_rumble: 1.0,
            charge_rumble: 1.0,
            damage_rumble: 1.0,
            roll_rumble: 1.0,
            heartbeat_rumble: 1.0,
            movement_rumble: 1.0,
            mount_rumble: 1.0,
            detailed_haptics: true,
            game_vibration_strength: 1.0,
            health_light: true,
            virtual_pad: true,
            playstation_icons: true,
            game_path: String::new(),
        }
    }
}

/// A fading rumble. Motor levels are 0.0-1.0.
#[derive(Clone, Copy)]
struct Pulse {
    strong: f32,
    weak: f32,
    left: f32,
    length: f32,
}

pub struct Engine {
    config: Config,
    last: Option<Snapshot>,
    pulses: Vec<Pulse>,
    heartbeat: f32,
    /// Health as shown on the light bar, which follows the real value smoothly.
    shown_health: Option<f32>,
    since_strike: f32,
    /// Whether the current animation has already struck.
    struck: bool,
    since_move: f32,
    since_step: f32,
    hooves: Hooves,
    since_leap: f32,
    cues: Vec<(Cue, f32)>,
    charging: f32,
}

/// Smallest one-tick stamina loss treated as an action. Sprinting drains less.
const ACTION_STAMINA: i32 = 4;
const LOW_HEALTH: f32 = 0.25;
/// The light bar covers most of a change in health in about twice this, in seconds.
const LIGHT_FADE: f32 = 0.4;

impl Engine {
    pub fn new(config: Config) -> Self {
        Self {
            config,
            last: None,
            pulses: Vec::new(),
            heartbeat: 0.0,
            shown_health: None,
            since_strike: 1.0,
            struck: false,
            since_move: 1.0,
            since_step: 1.0,
            hooves: Hooves::default(),
            since_leap: 1.0,
            cues: Vec::new(),
            charging: 0.0,
        }
    }

    /// Takes effect immediately.
    pub fn set_config(&mut self, config: Config) {
        self.config = config;
    }

    /// What happened in the last tick, each with its strength.
    pub fn cues(&self) -> &[(Cue, f32)] {
        &self.cues
    }

    /// How strongly a charging attack should be felt right now.
    pub fn charging(&self) -> f32 {
        self.charging
    }

    /// Advances by `dt` seconds. `now` is `None` in menus and loading screens.
    pub fn tick(&mut self, now: Option<Snapshot>, dt: f32) -> Output {
        self.cues.clear();
        self.charging = 0.0;
        let Some(now) = now else {
            self.last = None;
            self.shown_health = None;
            self.hooves.stop();
            self.pulses.clear();
            return Output::default();
        };
        self.pulses.retain_mut(|p| {
            p.left -= dt;
            p.left > 0.0
        });
        self.since_strike += dt;
        self.since_move += dt;
        self.since_step += dt;
        self.since_leap += dt;
        if let Some(last) = self.last.replace(now) {
            self.events(&last, &now);
        }

        let health = ratio(now.hp, now.max_hp);
        let alive = now.hp > 0;
        if alive && health < LOW_HEALTH {
            self.heartbeat -= dt;
            if self.heartbeat <= 0.0 {
                self.pulse(self.config.heartbeat_rumble, 0.3, 0.0, 0.14);
                self.cue(Cue::Heartbeat, self.config.heartbeat_rumble);
                self.heartbeat = 0.5 + 2.0 * health; // faster as health falls
            }
        } else {
            self.heartbeat = 0.0;
        }

        let shown = self.shown_health.map_or(health, |shown| {
            let next = shown + (health - shown) * (1.0 - (-dt / LIGHT_FADE).exp());
            if (health - next).abs() < 0.002 { health } else { next }
        });
        self.shown_health = Some(shown);

        let charge = self.charge(&now) * self.config.charge_rumble;
        self.charging = charge * self.config.rumble_strength;
        // Builds up in the motors while a heavy attack charges.
        let (mut strong, mut weak) = (0.12 * charge, 0.3 * charge);
        for p in &self.pulses {
            let fade = p.left / p.length;
            strong = strong.max(p.strong * fade);
            weak = weak.max(p.weak * fade);
        }
        let motor = |v: f32| ((v * self.config.rumble_strength).clamp(0.0, 1.0) * 255.0) as u8;
        let (l2, r2) = if alive { self.triggers(&now) } else { Default::default() };
        Output {
            l2,
            r2,
            rumble_strong: motor(strong),
            rumble_weak: motor(weak),
            light: self.config.health_light.then(|| health_colour(shown)),
        }
    }

    fn events(&mut self, last: &Snapshot, now: &Snapshot) {
        let Config { attack_rumble: attack, damage_rumble: damage, roll_rumble: roll, .. } = self.config;
        if now.hp <= 0 && last.hp > 0 {
            self.pulse(damage, 1.0, 0.6, 1.2);
            self.cue(Cue::Death, damage);
        } else if now.hp < last.hp && now.max_hp == last.max_hp {
            let lost = ratio(last.hp - now.hp, now.max_hp);
            // Poison and similar tick for tiny amounts: keep those faint.
            if lost < 0.02 {
                self.pulse(damage, 0.0, 0.2, 0.08);
                self.cue(Cue::Sting, damage);
            } else {
                self.pulse(damage, 0.4 + 1.5 * lost, 0.3 + lost, 0.15 + 0.6 * lost);
                self.cue(Cue::Hurt { lost }, damage);
            }
        }

        let (before, action) = (Move::from_animation(last.animation), Move::from_animation(now.animation));
        if now.animation != last.animation {
            self.struck = false;
        }
        if now.striking && !last.striking {
            let hand = match (now.animation % 1_000_000 / 1000, now.off) {
                (35 | 39, _) => Hand::Left,
                (38, _) => Hand::Right,
                (32..=34, _) | (_, None) => Hand::Both,
                _ => Hand::Right,
            };
            let heavy = action.is_heavy();
            self.strike(now, heavy, Cue::Strike { heft: heft(now.main.weight), heavy, hand });
        // Old and new animations can alternate for a moment while they blend.
        } else if action != before && self.since_move > 0.3 {
            self.since_move = 0.0;
            match action {
                Move::LightLanding | Move::HeavyLanding => {
                    let heavy = action == Move::HeavyLanding;
                    self.strike(now, heavy, Cue::Slam { heft: heft(now.main.weight), heavy });
                }
                Move::Bounce => {
                    self.pulse(attack, 0.5, 1.0, 0.16);
                    self.cue(Cue::Bounce, attack);
                }
                Move::Skill => {
                    self.pulse(attack, 0.1, 0.35, 0.2);
                    self.cue(Cue::Skill, attack);
                }
                _ => self.since_move = 1.0,
            }
        }
        self.movement(last, now);
        self.riding(last, now);

        if now.dodging && !last.dodging {
            self.pulse(roll, 0.25, 0.35, 0.18);
            self.cue(Cue::Roll, roll);
        } else if !now.dodging
            && self.since_strike > 0.15
            && now.max_stamina == last.max_stamina
            && last.stamina - now.stamina >= ACTION_STAMINA
        {
            // Shots, casts and blocked hits. Outside combat these are free.
            let heft = heft(now.main.weight);
            self.pulse(attack, 0.15 + 0.5 * heft, 0.35, 0.1 + 0.15 * heft);
            self.cue(Cue::Exert { heft }, attack);
        }
    }

    /// Footsteps, jumps and landings.
    fn movement(&mut self, last: &Snapshot, now: &Snapshot) {
        let cue = match (cue::is_jumping(last.animation), cue::is_jumping(now.animation)) {
            (false, true) => Some(Cue::Jump),
            // Leaving the air into an attack is not a landing.
            (true, false) if Move::from_animation(now.animation) == Move::Other => Some(Cue::Land),
            _ => Gait::from_animation(now.animation)
                .filter(|&gait| Gait::from_animation(last.animation) == Some(gait))
                .and_then(|gait| {
                    // One footfall in the middle of each half of the loop.
                    let step = |time: f32| (time / gait.step_time() + 0.5).floor() as i32;
                    let (before, after) = (step(last.animation_time), step(now.animation_time));
                    (after > before).then_some(Cue::Step { left: after % 2 == 0, gait })
                }),
        };
        if let Some(cue) = cue
            && self.since_step > 0.15
        {
            self.since_step = 0.0;
            self.cue(cue, self.config.movement_rumble);
        }
    }

    /// Hoofbeats, and the mount's jumps and landings.
    fn riding(&mut self, last: &Snapshot, now: &Snapshot) {
        let scale = self.config.mount_rumble;
        let leap = Leap::from_animation(now.animation);
        if let Some(leap) = leap
            && Leap::from_animation(last.animation) != Some(leap)
            // Skips switching back and forth while animations blend.
            && now.animation_time < 0.1
            && self.since_leap > 0.3
        {
            self.since_leap = 0.0;
            self.cue(
                match leap {
                    Leap::First => Cue::MountJump { second: false },
                    Leap::Second => Cue::MountJump { second: true },
                    Leap::Landing => Cue::MountLand,
                },
                scale,
            );
        }
        // Without the mount's own animation, the rider's is the next best.
        let legs = now
            .mount
            .or_else(|| ride::mount_animation(now.animation).map(|id| (id, now.animation_time)));
        match legs {
            Some((animation, time)) => {
                if let Some((stride, left)) = self.hooves.step(animation, time) {
                    self.cue(Cue::Hoof { left, stride }, scale);
                }
            }
            None => self.hooves.stop(),
        }
    }

    fn cue(&mut self, cue: Cue, scale: f32) {
        self.cues.push((cue, scale * self.config.rumble_strength));
    }

    fn strike(&mut self, now: &Snapshot, heavy: bool, cue: Cue) {
        self.struck = true;
        if self.since_strike < 0.15 {
            return;
        }
        self.since_strike = 0.0;
        self.cue(cue, self.config.attack_rumble);
        let heft = heft(now.main.weight);
        let power = if heavy { 1.5 } else { 1.0 };
        self.pulse(
            self.config.attack_rumble,
            (0.25 + 0.5 * heft) * power,
            0.3 * power,
            (0.12 + 0.15 * heft) * power,
        );
    }

    /// How far a held heavy attack has charged, 0.0-1.0.
    fn charge(&self, now: &Snapshot) -> f32 {
        // Tapping R2 also starts here, but moves on within about 0.2 seconds,
        // or 0.9 on horseback.
        let mounted = now.animation % 1_000_000 >= 38_000;
        let time = now.animation_time - if mounted { 0.95 } else { 0.3 };
        if Move::from_animation(now.animation) == Move::Charging && !self.struck && time < 1.7 {
            time.clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    fn triggers(&self, now: &Snapshot) -> (Trigger, Trigger) {
        let scale = |side: f32| {
            let total = side * self.config.trigger_strength;
            move |base: f32| (base * total).round().clamp(0.0, 8.0) as u8
        };
        let s = scale(self.config.r2_strength);
        // In steps, so the trigger isn't reprogrammed every frame.
        let charge = (self.charge(now) * 5.0).ceil() as u8;
        let r2 = if charge > 0 {
            Trigger::Vibrate { start: 2, strength: s(1.0 + f32::from(charge)), hz: 15 + 5 * charge }
        } else if now.stamina <= 0 {
            Trigger::Resist { start: 0, strength: s(7.0) } // exhausted
        } else {
            match now.main.weapon {
                Weapon::Bow => Trigger::Bow { start: 1, end: 6, strength: s(4.0), snap: s(5.0) },
                Weapon::Greatbow => Trigger::Bow { start: 1, end: 7, strength: s(7.0), snap: s(8.0) },
                Weapon::Crossbow => Trigger::Click { start: 3, end: 5, strength: s(7.0) },
                Weapon::Catalyst => Trigger::Vibrate { start: 3, strength: s(2.0), hz: 25 },
                Weapon::Shield => Trigger::Resist { start: 2, strength: s(4.0) },
                Weapon::Melee => Trigger::Click {
                    start: 2,
                    end: 6,
                    strength: s(2.0 + 6.0 * heft(now.main.weight)),
                },
            }
        };
        let s = scale(self.config.l2_strength);
        let l2 = match (now.off.map(|h| h.weapon), now.main.weapon) {
            (Some(Weapon::Shield), _) => Trigger::Click { start: 2, end: 4, strength: s(6.0) },
            (_, Weapon::Bow | Weapon::Greatbow | Weapon::Crossbow) => {
                Trigger::Resist { start: 4, strength: s(2.0) } // aiming
            }
            _ => Trigger::Resist { start: 3, strength: s(3.0) },
        };
        (l2, r2)
    }

    fn pulse(&mut self, scale: f32, strong: f32, weak: f32, length: f32) {
        self.pulses.push(Pulse { strong: strong * scale, weak: weak * scale, left: length, length });
    }
}

fn ratio(part: i32, whole: i32) -> f32 {
    if whole <= 0 { 0.0 } else { (part as f32 / whole as f32).clamp(0.0, 1.0) }
}

/// Green through yellow and orange to red, without dimming in between.
fn health_colour(health: f32) -> [u8; 3] {
    let red = (2.0 * (1.0 - health)).min(1.0);
    let green = (2.0 * health).min(1.0);
    // The green LED looks brighter than the red one.
    [(red * 255.0) as u8, (green * 160.0) as u8, 0]
}

/// 0.0 for a dagger, 1.0 for the heaviest colossal weapons.
fn heft(weight: f32) -> f32 {
    ((weight - 1.5) / 20.0).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    const DT: f32 = 1.0 / 60.0;

    fn idle() -> Snapshot {
        Snapshot {
            hp: 1000, max_hp: 1000, stamina: 100, max_stamina: 100, dodging: false,
            striking: false, animation: 2_000_000, animation_time: 0.0, mount: None,
            main: Held { weapon: Weapon::Melee, weight: 5.0 }, off: None,
        }
    }
    fn after(change: impl Fn(&mut Snapshot)) -> Output {
        let mut e = Engine::new(Config::default());
        e.tick(Some(idle()), DT);
        let mut next = idle();
        change(&mut next);
        e.tick(Some(next), DT)
    }

    #[test]
    fn idle_and_loading_are_quiet() {
        let out = after(|_| {});
        assert_eq!((out.rumble_strong, out.rumble_weak), (0, 0));
        let mut e = Engine::new(Config::default());
        e.tick(Some(idle()), DT);
        assert_eq!(e.tick(None, DT), Output::default());
    }

    #[test]
    fn bigger_hits_rumble_harder_then_fade() {
        assert!(after(|s| s.hp = 500).rumble_strong > after(|s| s.hp = 900).rumble_strong);
        let mut e = Engine::new(Config::default());
        e.tick(Some(idle()), DT);
        let hurt = Snapshot { hp: 700, ..idle() };
        assert!(e.tick(Some(hurt), DT).rumble_strong > 0);
        for _ in 0..120 { e.tick(Some(hurt), DT); }
        assert_eq!(e.tick(Some(hurt), DT).rumble_strong, 0);
    }

    #[test]
    fn sprinting_is_silent_but_swings_and_rolls_are_not() {
        assert_eq!(after(|s| s.stamina = 99).rumble_weak, 0);
        assert!(after(|s| s.stamina = 80).rumble_weak > 0);
        assert!(after(|s| s.dodging = true).rumble_weak > 0);
    }

    #[test]
    fn recorded_animations_are_recognised() {
        for (id, expected) in [
            (40_030_000, Move::Light), (40_030_200, Move::Light), (40_030_500, Move::Charging),
            (40_030_505, Move::Heavy), (40_031_030, Move::Light), (40_031_071, Move::LightLanding),
            (40_031_230, Move::Heavy), (40_031_270, Move::HeavyLanding), (40_031_900, Move::Bounce),
            (775_040_000, Move::Skill), (2_000_000, Move::Other), (27_110, Move::Other),
            (2_020_110, Move::Other), (-1, Move::Other),
            (40_038_000, Move::Light), (40_039_010, Move::Light), (40_038_100, Move::Charging),
            (40_039_100, Move::Charging), (40_038_110, Move::Heavy), (40_038_920, Move::Bounce),
        ] {
            assert_eq!(Move::from_animation(id), expected, "{id}");
        }
    }

    #[test]
    fn swings_rumble_at_the_strike_even_without_using_stamina() {
        let swing = Snapshot { animation: 40_030_000, ..idle() };
        assert_eq!(after(|s| *s = swing).rumble_strong, 0); // only the wind-up
        let light = after(|s| *s = Snapshot { striking: true, ..swing });
        let heavy = after(|s| *s = Snapshot { striking: true, animation: 40_030_505, ..idle() });
        assert!(light.rumble_strong > 0 && heavy.rumble_strong > light.rumble_strong);
    }

    #[test]
    fn charging_builds_up_and_ends_with_the_strike() {
        let mut e = Engine::new(Config::default());
        let at = |time, striking| Some(Snapshot {
            animation: 40_030_500, animation_time: time, striking, ..idle()
        });
        assert!(!matches!(e.tick(at(0.15, false), DT).r2, Trigger::Vibrate { .. })); // a tap
        let early = e.tick(at(0.5, false), DT).rumble_weak;
        let late = e.tick(at(1.2, false), DT);
        assert!(late.rumble_weak > early && matches!(late.r2, Trigger::Vibrate { .. }));
        assert!(!matches!(e.tick(at(1.35, true), DT).r2, Trigger::Vibrate { .. }));
        assert!(!matches!(e.tick(at(1.45, false), DT).r2, Trigger::Vibrate { .. }));
    }

    #[test]
    fn running_alternates_feet_and_jumps_land() {
        let mut e = Engine::new(Config::default());
        let mut steps = Vec::new();
        for i in 0..240 {
            let time = (i as f32 * DT) % 0.8;
            let s = Snapshot { animation: 2_020_110, animation_time: time, ..idle() };
            assert_eq!(e.tick(Some(s), DT).rumble_weak, 0); // never plain rumble
            steps.extend(e.cues().iter().map(|(c, _)| match c {
                Cue::Step { left, gait: Gait::Run } => *left,
                other => panic!("{other:?}"),
            }));
        }
        assert!((9..=11).contains(&steps.len()), "{steps:?}");
        assert!(steps.windows(2).all(|w| w[0] != w[1]), "{steps:?}");

        e.tick(Some(idle()), DT);
        e.tick(Some(Snapshot { animation: 2_202_000, ..idle() }), 0.2);
        assert_eq!(e.cues()[0].0, Cue::Jump);
        e.tick(Some(idle()), 0.8);
        assert_eq!(e.cues()[0].0, Cue::Land);
    }

    /// Hooves felt while the mount plays `readings`, one per tick.
    fn hooves(readings: impl Iterator<Item = (i32, f32)>, rider: i32) -> Vec<bool> {
        let mut e = Engine::new(Config::default());
        let mut felt = Vec::new();
        for mount in readings {
            e.tick(Some(Snapshot { animation: rider, mount: Some(mount), ..idle() }), DT);
            felt.extend(e.cues().iter().map(|(c, _)| match c {
                Cue::Hoof { left, .. } => *left,
                other => panic!("{other:?}"),
            }));
        }
        felt
    }

    #[test]
    fn hooves_keep_their_rhythm_through_attacks_and_blending() {
        let time = |i: i32| (i as f32 * DT) % 0.5;
        let clean = hooves((0..240).map(|i| (2200, time(i))), 2_120_200);
        assert!((31..=33).contains(&clean.len()), "{}", clean.len()); // 8 strides of 4
        assert!(clean.windows(2).all(|w| w[0] != w[1]));
        // Attacking changes only the rider's animation.
        assert_eq!(hooves((0..240).map(|i| (2200, time(i))), 40_038_000), clean);
        // Ear movements and late readings appear in between, as recorded.
        let messy = (0..240).map(|i| match i % 10 {
            3 => (40_100, 2.3),
            7 => (2200, (time(i) + 0.35) % 0.5),
            _ => (2200, time(i)),
        });
        let messy = hooves(messy, 2_120_200);
        assert_eq!(messy, clean);
        // Both sprints run for 5 seconds without looping.
        for sprint in [2220, 2221] {
            let felt = hooves((0..300).map(|i| (sprint, i as f32 * DT)), 40_038_000);
            assert!((39..=41).contains(&felt.len()), "{}", felt.len());
        }
        assert!(hooves((0..240).map(|i| (6130, time(i))), 2_122_041).is_empty()); // airborne
    }

    #[test]
    fn mount_jumps_twice_and_lands_once() {
        let mut e = Engine::new(Config::default());
        let mut felt = Vec::new();
        // As recorded, including the flicker back to earlier animations.
        for (id, time, dt) in [
            (2_120_200, 0.0, DT), (2_122_020, 0.0, DT), (2_122_020, 0.39, 0.4), (2_122_021, 0.0, DT),
            (2_122_020, 0.39, 0.1), (2_122_021, 0.12, DT), (2_122_041, 0.0, 0.6), (2_122_115, 0.0, 0.1),
            (2_122_041, 0.07, DT), (2_122_115, 0.02, DT), (2_120_200, 0.0, 0.4),
        ] {
            e.tick(Some(Snapshot { animation: id, animation_time: time, ..idle() }), dt);
            felt.extend(e.cues().iter().map(|c| c.0));
        }
        let jump = |second| Cue::MountJump { second };
        assert_eq!(felt, [jump(false), jump(true), Cue::MountLand]);
    }

    #[test]
    fn mounted_attacks_are_felt_on_their_side() {
        for (animation, expected) in [(40_038_000, Hand::Right), (40_039_000, Hand::Left)] {
            let mut e = Engine::new(Config::default());
            e.tick(Some(Snapshot { animation, ..idle() }), DT);
            e.tick(Some(Snapshot { animation, striking: true, ..idle() }), DT);
            assert!(matches!(e.cues()[0].0, Cue::Strike { hand, .. } if hand == expected));
        }
    }

    #[test]
    fn light_bar_glides_between_colours() {
        assert_eq!([1.0, 0.5, 0.0].map(health_colour), [[0, 160, 0], [255, 160, 0], [255, 0, 0]]);
        let mut e = Engine::new(Config::default());
        let mut colour = |hp, dt| e.tick(Some(Snapshot { hp, ..idle() }), dt).light.unwrap();
        let mut last = colour(1000, DT); // starts on the right colour
        assert_eq!(last, [0, 160, 0]);
        for hp in [0, 1000, 500, 1000] {
            // At the app's own rate, no step is big enough to notice.
            for _ in 0..300 {
                let next = colour(hp, 0.01);
                assert!(last.iter().zip(next).all(|(a, b)| a.abs_diff(b) <= 14), "{last:?} {next:?}");
                last = next;
            }
            assert_eq!(last, health_colour(hp as f32 / 1000.0));
        }
    }

    #[test]
    fn healing_and_loading_a_character_are_silent() {
        let mut e = Engine::new(Config::default());
        e.tick(Some(Snapshot { hp: 500, ..idle() }), DT);
        assert_eq!(e.tick(Some(idle()), DT).rumble_strong, 0);
        e.tick(None, DT);
        assert_eq!(e.tick(Some(Snapshot { hp: 400, ..idle() }), DT).rumble_strong, 0);
    }

    #[test]
    fn heavier_weapons_pull_harder_and_zero_disables() {
        let pull = |weight, trigger_strength| {
            let mut e = Engine::new(Config { trigger_strength, ..Config::default() });
            let held = Held { weapon: Weapon::Melee, weight };
            match e.tick(Some(Snapshot { main: held, ..idle() }), DT).r2 {
                Trigger::Click { strength, .. } => strength,
                other => panic!("{other:?}"),
            }
        };
        assert!(pull(23.0, 1.0) > pull(1.5, 1.0));
        assert_eq!(pull(23.0, 0.0), 0);
    }

    #[test]
    fn shipped_config_parses() {
        toml::from_str::<Config>(include_str!("../../../er_dualsense.toml")).unwrap();
    }

    #[test]
    fn settings_survive_saving_and_old_files_still_load() {
        let config = Config { l2_strength: 0.35, game_path: r"C:\a b\x.exe".into(), ..Config::default() };
        let text = toml::to_string(&config).unwrap();
        assert_eq!(toml::from_str::<Config>(&text).unwrap(), config);
        let old = "rumble_strength = 0.5\nlow_health_heartbeat = true\ngame_vibration = true";
        assert_eq!(toml::from_str::<Config>(old).unwrap().rumble_strength, 0.5);
    }

    /// Strongest rumble and stiffest triggers seen while playing a preview.
    fn peak(preview: Preview, config: Config) -> (u8, bool) {
        let mut e = Engine::new(config);
        let (mut rumble, mut triggers, mut t) = (0, false, 0.0);
        while let Some(s) = preview.at(t) {
            let out = e.tick(Some(s), DT);
            rumble = rumble.max(out.rumble_strong).max(out.rumble_weak);
            triggers |= out.r2.encode()[0] != 5 || out.l2.encode()[0] != 5;
            t += DT;
        }
        assert!(t > 0.3 && t < 15.0);
        (rumble, triggers)
    }

    #[test]
    fn every_strength_setting_controls_its_effect() {
        use Preview::*;
        let on = Config::default;
        for (preview, off) in [
            (LightAttack, Config { attack_rumble: 0.0, ..on() }),
            (HeavyAttack, Config { attack_rumble: 0.0, ..on() }),
            (ChargedAttack, Config { attack_rumble: 0.0, charge_rumble: 0.0, ..on() }),
            (Hurt, Config { damage_rumble: 0.0, ..on() }),
            (Roll, Config { roll_rumble: 0.0, ..on() }),
            (LowHealth, Config { heartbeat_rumble: 0.0, ..on() }),
        ] {
            assert!(peak(preview, on()).0 > 0, "{preview:?} is silent");
            assert_eq!(peak(preview, off).0, 0, "{preview:?} ignores its setting");
            assert_eq!(peak(preview, Config { rumble_strength: 0.0, ..on() }).0, 0);
        }
        let hold = Hold(Held { weapon: Weapon::Bow, weight: 4.0 });
        assert!(peak(hold, on()).1);
        assert!(!peak(hold, Config { trigger_strength: 0.0, ..on() }).1);
        assert!(!peak(hold, Config { r2_strength: 0.0, l2_strength: 0.0, ..on() }).1);
    }
}
