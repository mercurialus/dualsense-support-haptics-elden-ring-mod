use crate::{Held, Snapshot, Weapon};

/// A short made-up scene, for trying settings without the game.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Preview {
    LightAttack,
    HeavyAttack,
    ChargedAttack,
    Hurt,
    Roll,
    LowHealth,
    Running,
    /// Just holding a weapon, to feel the triggers.
    Hold(Held),
}

impl Preview {
    /// The scene at `t` seconds, or `None` once it's over.
    pub fn at(self, t: f32) -> Option<Snapshot> {
        let mut s = Snapshot {
            hp: 1000,
            max_hp: 1000,
            stamina: 100,
            max_stamina: 100,
            dodging: false,
            striking: false,
            animation: 0,
            animation_time: t,
            main: Held { weapon: Weapon::Melee, weight: 10.0 },
            off: None,
        };
        let mut length = 0.8;
        match self {
            Self::LightAttack | Self::HeavyAttack => {
                s.animation = if self == Self::LightAttack { 40_030_000 } else { 40_030_505 };
                s.striking = (0.2..0.26).contains(&t);
            }
            Self::ChargedAttack => {
                s.animation = 40_030_500;
                s.striking = (1.4..1.46).contains(&t);
                length = 2.0;
            }
            Self::Hurt => s.hp = if t < 0.1 { 1000 } else { 700 },
            Self::Roll => s.dodging = (0.1..0.5).contains(&t),
            Self::LowHealth => {
                s.hp = 120;
                length = 4.0;
            }
            Self::Running => {
                s.animation = 2_020_110;
                s.animation_time = t % 0.8;
                length = 3.0;
            }
            Self::Hold(held) => {
                s.main = held;
                length = 10.0;
            }
        }
        (t < length).then_some(s)
    }
}
