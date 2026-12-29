use crate::Stride;

/// Something to be felt. Rendered in detail by the `haptics` crate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cue {
    /// An attack coming through. `heft` is 0.0 for a dagger to 1.0 for a colossal weapon.
    Strike { heft: f32, heavy: bool, hand: Hand },
    /// The ground impact of a jump attack.
    Slam { heft: f32, heavy: bool },
    /// The weapon bounced off something solid.
    Bounce,
    /// A weapon skill begins.
    Skill,
    /// A shot, a spell or a blocked hit.
    Exert { heft: f32 },
    /// Took damage, as a fraction of full health.
    Hurt { lost: f32 },
    /// Small repeating damage, such as poison.
    Sting,
    Death,
    Roll,
    Heartbeat,
    Step { left: bool, gait: Gait },
    Jump,
    Land,
    /// One of the mount's hooves.
    Hoof { left: bool, stride: Stride },
    MountJump { second: bool },
    MountLand,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hand {
    Left,
    Right,
    Both,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gait {
    Walk,
    Run,
    Sprint,
}

impl Gait {
    pub(crate) fn from_animation(id: i32) -> Option<Self> {
        match id {
            2_020_000..2_020_100 => Some(Self::Walk),
            2_020_100..2_020_200 => Some(Self::Run),
            2_020_200..2_020_300 => Some(Self::Sprint),
            _ => None,
        }
    }

    /// Seconds between footfalls: half of the recorded animation loop.
    pub(crate) fn step_time(self) -> f32 {
        match self {
            Self::Walk => 0.667,
            Self::Run => 0.4,
            Self::Sprint => 0.317,
        }
    }
}

/// Takeoff and airborne animations, without attacks.
pub(crate) fn is_jumping(id: i32) -> bool {
    (2_202_000..2_202_100).contains(&id)
}
