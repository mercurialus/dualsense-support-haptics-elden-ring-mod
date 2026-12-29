//! Hoofbeats, from the mount's own animation.

/// How the mount is moving.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stride {
    Walk,
    Canter,
    Gallop,
    Sprint,
}

impl Stride {
    /// From one of Torrent's animations. `None` also covers ear and tail
    /// movements, which are layered on top and say nothing about his legs.
    fn from_animation(id: i32) -> Option<Self> {
        match id {
            2000 => Some(Self::Walk),
            2100 => Some(Self::Canter),
            2200 => Some(Self::Gallop),
            // The second is for sprinting again right after a sprint.
            2220 | 2221 => Some(Self::Sprint),
            _ => None,
        }
    }

    /// Seconds per stride. A sprint is one long animation of many strides; it
    /// hands over to the start of a gallop stride after 5.0 seconds, so its
    /// strides are taken to be as long as a gallop's.
    fn length(self) -> f32 {
        match self {
            Self::Walk => 1.1,
            Self::Canter => 0.6,
            Self::Gallop | Self::Sprint => 0.5,
        }
    }

    /// When hooves land within a stride (0.0-1.0), and whether on the left.
    fn beats(self) -> &'static [(f32, bool)] {
        match self {
            Self::Walk => &[(0.0, true), (0.25, false), (0.5, true), (0.75, false)],
            Self::Canter => &[(0.1, true), (0.4, false), (0.6, true)],
            Self::Gallop | Self::Sprint => &[(0.1, true), (0.25, false), (0.5, true), (0.65, false)],
        }
    }
}

/// The rider's animation follows the mount's, except during attacks.
pub(crate) fn mount_animation(rider: i32) -> Option<i32> {
    (2_120_000..2_121_000).contains(&rider).then_some(match rider - 2_118_000 {
        2205..2210 => 2220,
        id => id,
    })
}

#[derive(Default)]
pub(crate) struct Hooves {
    /// Stride and position within it, 0.0-1.0.
    last: Option<(Stride, f32)>,
}

impl Hooves {
    pub fn stop(&mut self) {
        self.last = None;
    }

    /// The hoof that landed since the last call, if any: whether it's on the left.
    pub fn step(&mut self, animation: i32, time: f32) -> Option<(Stride, bool)> {
        let Some(stride) = Stride::from_animation(animation) else {
            // Layered animations hide the legs for a frame; others end the stride.
            if animation < 9000 {
                self.stop();
            }
            return None;
        };
        let now = (time / stride.length()).rem_euclid(1.0);
        let Some((_, before)) = self.last.filter(|l| l.0 == stride) else {
            self.last = Some((stride, now));
            return None;
        };
        let moved = (now - before).rem_euclid(1.0);
        if moved > 0.6 {
            return None; // an older reading, from while animations blend
        }
        self.last = Some((stride, now));
        let landed = |&&(at, _): &&(f32, bool)| {
            let since = (at - before).rem_euclid(1.0);
            since > 0.0 && since <= moved
        };
        stride.beats().iter().rfind(landed).map(|&(_, left)| (stride, left))
    }
}

/// What the rider's animation says about jumping.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Leap {
    First,
    Second,
    Landing,
}

impl Leap {
    pub fn from_animation(rider: i32) -> Option<Self> {
        match rider {
            2_122_020 => Some(Self::First),
            2_122_021 => Some(Self::Second),
            2_122_115 => Some(Self::Landing),
            _ => None,
        }
    }
}
