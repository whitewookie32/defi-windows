//! Spring motion from `[animation]`, ported from the original's closed-form spring
//! (`extension AnimationConfig` and `ribbonProxyVisualStop`, RibbonProxyRenderer.swift):
//! unit mass, ω = √stiffness, damping 2·ζ·ω. A motion ends at its visual stop, the last
//! 1/240 s sample with two pixels or more of travel left, and never before 0.12 s.

use crate::geometry::Rect;

/// Sampling rate of the visual-stop search.
pub const VISUAL_STOP_SAMPLES_PER_SECOND: f64 = 240.0;
/// Travel left, in pixels, that still counts as moving.
pub const VISUAL_STOP_TRAVEL: f64 = 2.0;
/// The shortest motion.
pub const MINIMUM_VISUAL_STOP: f64 = 0.12;
/// Settling bound for the longest motion: the spring envelope below this fraction of the travel.
const SETTLED_FRACTION: f64 = 0.001;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    pub stiffness: f64,
    pub damping_ratio: f64,
}

impl Spring {
    pub fn omega(&self) -> f64 {
        self.stiffness.sqrt()
    }

    /// Fraction of the travel still ahead `t` seconds after a launch at `velocity` (a
    /// fraction of the travel per second toward the target); negative past it.
    pub fn remaining(&self, t: f64, velocity: f64) -> f64 {
        let (zeta, omega) = (self.damping_ratio, self.omega());
        let decay = (-zeta * omega * t).exp();
        if zeta >= 1.0 {
            return (1.0 + (omega - velocity) * t) * decay;
        }
        let damped = omega * (1.0 - zeta * zeta).sqrt();
        decay * ((damped * t).cos() + (zeta * omega - velocity) / damped * (damped * t).sin())
    }

    /// Rate of progress, a fraction of the travel per second, `t` seconds after that launch.
    pub fn rate(&self, t: f64, velocity: f64) -> f64 {
        let (zeta, omega) = (self.damping_ratio, self.omega());
        let decay = (-zeta * omega * t).exp();
        if zeta >= 1.0 {
            return (velocity + omega * (omega - velocity) * t) * decay;
        }
        let damped = omega * (1.0 - zeta * zeta).sqrt();
        let sine = (zeta * omega * (zeta * omega - velocity) / damped + damped) * (damped * t).sin();
        decay * (velocity * (damped * t).cos() + sine)
    }

    /// How long the spring takes to settle: its envelope under 0.1 % of the travel.
    pub fn settling_duration(&self) -> f64 {
        let decay = self.damping_ratio * self.omega();
        let mut t = 0.0;
        while t < 10.0 && (-decay * t).exp() * (1.0 + self.omega() * t) >= SETTLED_FRACTION {
            t += 1.0 / VISUAL_STOP_SAMPLES_PER_SECOND;
        }
        t
    }

    /// When a motion of `travel` pixels visibly stops (`ribbonProxyVisualStop`).
    pub fn visual_stop(&self, travel: f64, velocity: f64) -> f64 {
        let duration = self.settling_duration();
        let steps = (duration * VISUAL_STOP_SAMPLES_PER_SECOND).ceil() as usize;
        let last = (0..steps)
            .rev()
            .find(|&i| self.remaining(i as f64 / VISUAL_STOP_SAMPLES_PER_SECOND, velocity).abs() * travel >= VISUAL_STOP_TRAVEL);
        let stop = last.map_or(0.0, |i| (i + 1) as f64 / VISUAL_STOP_SAMPLES_PER_SECOND);
        stop.max(MINIMUM_VISUAL_STOP).min(duration)
    }

    /// Advances `motion` by `dt` seconds toward `target`. A new target restarts the
    /// spring from where the motion is, keeping its velocity (capped at ω, as the
    /// original caps a launch).
    pub fn step(&self, motion: &mut Motion, target: f64, dt: f64) {
        if target != motion.to {
            let travel = target - motion.value;
            let launch = if travel.abs() > 1e-9 { (motion.velocity / travel).min(self.omega()) } else { 0.0 };
            motion.from = motion.value;
            motion.to = target;
            motion.launch = launch;
            motion.elapsed = 0.0;
            motion.stop = self.visual_stop(travel.abs(), launch);
        }
        if motion.value == motion.to && motion.velocity == 0.0 {
            return;
        }
        motion.elapsed += dt.max(0.0);
        let travel = motion.to - motion.from;
        if motion.elapsed >= motion.stop {
            *motion = Motion::still(motion.to);
            return;
        }
        motion.value = motion.to - travel * self.remaining(motion.elapsed, motion.launch);
        motion.velocity = travel * self.rate(motion.elapsed, motion.launch);
    }
}

/// One coordinate in motion.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Motion {
    pub value: f64,
    /// Pixels per second.
    pub velocity: f64,
    from: f64,
    to: f64,
    launch: f64,
    elapsed: f64,
    stop: f64,
}

impl Motion {
    pub fn still(value: f64) -> Motion {
        Motion { value, velocity: 0.0, from: value, to: value, launch: 0.0, elapsed: 0.0, stop: 0.0 }
    }
}

/// A frame moving toward its target, each coordinate on its own spring.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AnimatedRect {
    pub x: Motion,
    pub y: Motion,
    pub width: Motion,
    pub height: Motion,
}

impl AnimatedRect {
    pub fn at(rect: Rect) -> AnimatedRect {
        AnimatedRect {
            x: Motion::still(rect.x),
            y: Motion::still(rect.y),
            width: Motion::still(rect.width),
            height: Motion::still(rect.height),
        }
    }

    pub fn rect(&self) -> Rect {
        Rect::new(self.x.value, self.y.value, self.width.value, self.height.value)
    }

    /// Advances toward `target`; true once every coordinate has arrived.
    pub fn step(&mut self, spring: &Spring, target: Rect, dt: f64) -> bool {
        spring.step(&mut self.x, target.x, dt);
        spring.step(&mut self.y, target.y, dt);
        spring.step(&mut self.width, target.width, dt);
        spring.step(&mut self.height, target.height, dt);
        self.rect() == target
    }
}
