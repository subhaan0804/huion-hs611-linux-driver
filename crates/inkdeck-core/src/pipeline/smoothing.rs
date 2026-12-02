//! Position smoothing with a One Euro filter: slow movement is steadied, while fast movement
//! passes almost unchanged and so is not delayed.

use std::f64::consts::TAU;
use std::time::Duration;

use crate::geometry::Point;

/// Cutoff frequencies, in Hz, for a still pen at the weakest and strongest settings.
const WEAKEST_CUTOFF: f64 = 10.0;
const STRONGEST_CUTOFF: f64 = 0.5;
/// How much the cutoff rises with speed, which is measured in desktop widths per second.
const SPEED_GAIN: f64 = 60.0;
const SPEED_CUTOFF: f64 = 1.0;
/// The shortest time counted between samples. USB cannot deliver reports faster than this, so
/// a shorter gap only means several queued reports were read at once.
const MIN_STEP: Duration = Duration::from_millis(1);

#[derive(Debug, Clone, Default)]
pub struct Smoother {
    last: Option<State>,
}

#[derive(Debug, Clone, Copy)]
struct State {
    at: Duration,
    raw: Point,
    smooth: Point,
    speed: f64,
}

impl Smoother {
    /// Forgets the past, so that the next stroke does not start with a glide.
    pub fn reset(&mut self) {
        self.last = None;
    }

    /// `strength` runs from 0 (off) to 1.
    pub fn apply(&mut self, strength: f64, raw: Point, now: Duration) -> Point {
        let Some(last) = self.last.filter(|_| strength > 0.0) else {
            self.last = Some(State {
                at: now,
                raw,
                smooth: raw,
                speed: 0.0,
            });
            return raw;
        };
        // Reports read in one go have nearly the same time, which would make the speed huge.
        let now = now.max(last.at + MIN_STEP);
        let dt = (now - last.at).as_secs_f64();
        let instant_speed = (raw.x - last.raw.x).hypot(raw.y - last.raw.y) / dt;
        let speed = mix(last.speed, instant_speed, alpha(SPEED_CUTOFF, dt));
        let still_cutoff = WEAKEST_CUTOFF * (STRONGEST_CUTOFF / WEAKEST_CUTOFF).powf(strength);
        let a = alpha(still_cutoff + SPEED_GAIN * speed, dt);
        let smooth = Point::new(mix(last.smooth.x, raw.x, a), mix(last.smooth.y, raw.y, a));
        self.last = Some(State {
            at: now,
            raw,
            smooth,
            speed,
        });
        smooth
    }
}

fn alpha(cutoff: f64, dt: f64) -> f64 {
    let r = TAU * cutoff * dt;
    r / (r + 1.0)
}

fn mix(from: f64, to: f64, amount: f64) -> f64 {
    from + (to - from) * amount
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEP: Duration = Duration::from_millis(4);

    #[test]
    fn off_changes_nothing() {
        let mut s = Smoother::default();
        for i in 0..10 {
            let p = Point::new(f64::from(i) * 0.1, 0.5);
            assert_eq!(s.apply(0.0, p, STEP * i as u32), p);
        }
    }

    #[test]
    fn reports_read_at_once_are_smoothed_without_a_jump() {
        let mut s = Smoother::default();
        let mut x = 0.0;
        for i in 0..50 {
            x = s.apply(0.8, Point::new(0.5, 0.5), STEP * i).x;
        }
        // Two queued reports with the same time: the second must not snap to its raw position.
        let at = STEP * 50;
        let first = s.apply(0.8, Point::new(0.5001, 0.5), at).x;
        let second = s.apply(0.8, Point::new(0.5002, 0.5), at).x;
        assert!(first > x && second > first, "{x} {first} {second}");
        assert!(second < 0.5002, "{second}");
    }

    #[test]
    fn jitter_shrinks() {
        let mut s = Smoother::default();
        let jitter = |i: u32| 0.5 + if i.is_multiple_of(2) { 1e-4 } else { -1e-4 };
        let mut worst: f64 = 0.0;
        for i in 0..200 {
            let y = s.apply(0.8, Point::new(0.5, jitter(i)), STEP * i).y;
            if i > 100 {
                worst = worst.max((y - 0.5).abs());
            }
        }
        assert!(worst < 5e-5, "{worst}");
    }

    #[test]
    fn fast_strokes_lag_proportionally_less_than_slow_ones() {
        let lag_in_steps = |per_step: f64| {
            let mut s = Smoother::default();
            let mut lag = 0.0;
            for i in 0..100 {
                let x = per_step * f64::from(i);
                lag = x - s.apply(0.8, Point::new(x, 0.0), STEP * i as u32).x;
            }
            lag / per_step
        };
        assert!(lag_in_steps(0.01) < lag_in_steps(0.00005) / 4.0);
    }
}
