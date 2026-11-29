//! Pressure: threshold, response curve and output range.

use crate::config::PenConfig;

const SIZE: usize = 1024;

/// Maps raw pressure to output pressure. The curve is tabulated once, when the profile loads.
#[derive(Debug, Clone)]
pub struct PressureMap {
    threshold: f64,
    min: f64,
    range: f64,
    table: Box<[f32; SIZE]>,
}

impl PressureMap {
    pub fn new(pen: &PenConfig) -> Self {
        let mut table = Box::new([0.0; SIZE]);
        for (i, entry) in table.iter_mut().enumerate() {
            *entry = bezier(pen.curve, i as f64 / (SIZE - 1) as f64) as f32;
        }
        Self {
            threshold: pen.tip_threshold,
            min: pen.pressure_min,
            range: pen.pressure_max - pen.pressure_min,
            table,
        }
    }

    /// Whether `raw` (0.0–1.0) is hard enough to count as touching.
    pub fn touches(&self, raw: f64) -> bool {
        raw >= self.threshold
    }

    pub fn apply(&self, raw: f64) -> f64 {
        let input = ((raw - self.threshold) / (1.0 - self.threshold)).clamp(0.0, 1.0);
        self.min + self.curve(input) * self.range
    }

    fn curve(&self, input: f64) -> f64 {
        let position = input * (SIZE - 1) as f64;
        let index = (position as usize).min(SIZE - 2);
        let (low, high) = (
            f64::from(self.table[index]),
            f64::from(self.table[index + 1]),
        );
        low + (high - low) * (position - index as f64)
    }
}

/// Evaluates at `x` the cubic Bézier curve from (0,0) to (1,1) with control points
/// `[x1, y1, x2, y2]`. With all four between 0 and 1, the curve never decreases.
pub fn bezier([x1, y1, x2, y2]: [f64; 4], x: f64) -> f64 {
    let at = |a: f64, b: f64, t: f64| {
        let u = 1.0 - t;
        3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t
    };
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    // x(t) never decreases, so bisection always converges. Newton's method can stall where
    // the curve is vertical.
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..40 {
        let mid = 0.5 * (low + high);
        if at(x1, x2, mid) < x {
            low = mid
        } else {
            high = mid
        }
    }
    at(y1, y2, 0.5 * (low + high)).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{CURVE_FIRM, CURVE_LINEAR, CURVE_SOFT};
    use proptest::prelude::*;

    fn map(curve: [f64; 4]) -> PressureMap {
        PressureMap::new(&PenConfig {
            curve,
            ..PenConfig::default()
        })
    }

    #[test]
    fn presets_are_ordered_from_soft_to_firm() {
        for raw in [0.2, 0.4, 0.6, 0.8] {
            let linear = map(CURVE_LINEAR).apply(raw);
            assert!((linear - raw).abs() < 1e-3);
            assert!(map(CURVE_SOFT).apply(raw) > linear);
            assert!(map(CURVE_FIRM).apply(raw) < linear);
        }
    }

    #[test]
    fn threshold_and_range_shift_the_ends() {
        let pen = PenConfig {
            tip_threshold: 0.1,
            pressure_min: 0.2,
            pressure_max: 0.8,
            ..PenConfig::default()
        };
        let map = PressureMap::new(&pen);
        assert!(!map.touches(0.09) && map.touches(0.1));
        assert!((map.apply(0.1) - 0.2).abs() < 1e-6);
        assert!((map.apply(1.0) - 0.8).abs() < 1e-6);
    }

    proptest! {
        #[test]
        fn curve_rises_from_zero_to_one(curve in proptest::array::uniform4(0.0..=1.0f64)) {
            let map = map(curve);
            prop_assert_eq!(map.apply(0.0), 0.0);
            prop_assert_eq!(map.apply(1.0), 1.0);
            let mut previous = 0.0;
            for i in 0..=2000 {
                let value = map.apply(f64::from(i) / 2000.0);
                prop_assert!(value >= previous - 1e-6);
                previous = value;
            }
        }
    }
}
