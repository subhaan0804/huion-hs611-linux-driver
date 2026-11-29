//! Moving, resizing and fitting rectangles inside the unit square.

use inkdeck_core::geometry::Rect;

/// Smallest width and height, so that the handles stay usable.
pub const MIN_SIZE: f64 = 0.05;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Corner {
    pub const ALL: [Self; 4] = [
        Self::TopLeft,
        Self::TopRight,
        Self::BottomLeft,
        Self::BottomRight,
    ];

    pub fn is_left(self) -> bool {
        matches!(self, Self::TopLeft | Self::BottomLeft)
    }

    pub fn is_top(self) -> bool {
        matches!(self, Self::TopLeft | Self::TopRight)
    }
}

/// Moves a rectangle as far as the edges allow.
pub fn translate(r: Rect, dx: f64, dy: f64) -> Rect {
    let x = (r.x + dx).clamp(0.0, (1.0 - r.w).max(0.0));
    let y = (r.y + dy).clamp(0.0, (1.0 - r.h).max(0.0));
    Rect { x, y, ..r }
}

/// Drags a corner while the opposite one stays in place. `ratio` is the width divided by the
/// height to keep, in the rectangle's own normalised units.
pub fn resize(r: Rect, corner: Corner, dx: f64, dy: f64, ratio: Option<f64>) -> Rect {
    let (right, bottom) = (r.x + r.w, r.y + r.h);
    let max_w = if corner.is_left() { right } else { 1.0 - r.x };
    let max_h = if corner.is_top() { bottom } else { 1.0 - r.y };
    let mut w = r.w + if corner.is_left() { -dx } else { dx };
    let mut h = r.h + if corner.is_top() { -dy } else { dy };
    if let Some(ratio) = ratio {
        // Follow whichever direction the corner was dragged further in.
        if dx.abs() < dy.abs() * ratio {
            w = h * ratio;
        }
        let largest = max_w.min(max_h * ratio);
        let smallest = MIN_SIZE.max(MIN_SIZE * ratio).min(largest);
        w = w.clamp(smallest, largest);
        h = w / ratio;
    } else {
        w = w.clamp(MIN_SIZE.min(max_w), max_w);
        h = h.clamp(MIN_SIZE.min(max_h), max_h);
    }
    let x = if corner.is_left() { right - w } else { r.x };
    let y = if corner.is_top() { bottom - h } else { r.y };
    Rect {
        x: x.max(0.0),
        y: y.max(0.0),
        w,
        h,
    }
}

/// Makes typed values valid, keeping `ratio` if there is one.
pub fn constrain(r: Rect, ratio: Option<f64>) -> Rect {
    // Resizing by nothing applies the limits, and starting in the corner leaves room for it.
    let sized = resize(
        Rect {
            x: 0.0,
            y: 0.0,
            ..r
        },
        Corner::BottomRight,
        0.0,
        0.0,
        ratio,
    );
    translate(sized, r.x, r.y)
}

/// The largest centred rectangle with this ratio.
pub fn fit(ratio: f64) -> Rect {
    let (w, h) = if ratio >= 1.0 {
        (1.0, 1.0 / ratio)
    } else {
        (ratio, 1.0)
    };
    Rect::new((1.0 - w) / 2.0, (1.0 - h) / 2.0, w, h)
}

/// The normalised ratio at which an area of a `surface` has the same shape as `screen`. Both
/// are given as a width and a height.
pub fn matching_ratio(surface: (f64, f64), screen: (f64, f64)) -> f64 {
    (screen.0 / screen.1) * (surface.1 / surface.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Rect, b: Rect) -> bool {
        [(a.x, b.x), (a.y, b.y), (a.w, b.w), (a.h, b.h)]
            .iter()
            .all(|(a, b)| (a - b).abs() < 1e-9)
    }

    #[test]
    fn moving_stops_at_the_edges() {
        let r = Rect::new(0.2, 0.2, 0.5, 0.5);
        assert!(close(
            translate(r, 1.0, -1.0),
            Rect::new(0.5, 0.0, 0.5, 0.5)
        ));
        assert!(close(translate(Rect::UNIT, 0.3, 0.3), Rect::UNIT));
    }

    #[test]
    fn resizing_keeps_the_opposite_corner_in_place() {
        let r = Rect::new(0.2, 0.2, 0.4, 0.4);
        let resized = resize(r, Corner::TopLeft, 0.1, -0.1, None);
        assert!(close(resized, Rect::new(0.3, 0.1, 0.3, 0.5)));
        let resized = resize(r, Corner::BottomRight, -9.0, 9.0, None);
        assert!(close(resized, Rect::new(0.2, 0.2, MIN_SIZE, 0.8)));
    }

    #[test]
    fn every_drag_gives_a_valid_area_with_the_right_ratio() {
        let steps = [-2.0, -0.3, -0.01, 0.0, 0.2, 2.0];
        for ratio in [None, Some(0.3), Some(1.0), Some(1.11), Some(4.0)] {
            let start = ratio.map_or(Rect::new(0.1, 0.2, 0.6, 0.5), |ratio| {
                let r = fit(ratio);
                Rect::new(r.x + r.w * 0.1, r.y + r.h * 0.1, r.w * 0.8, r.h * 0.8)
            });
            for corner in Corner::ALL {
                for (dx, dy) in steps
                    .iter()
                    .flat_map(|x| steps.iter().map(move |y| (*x, *y)))
                {
                    let r = resize(start, corner, dx, dy, ratio);
                    assert!(
                        r.is_valid_subrect(),
                        "{corner:?} {dx} {dy} {ratio:?}: {r:?}"
                    );
                    if let Some(ratio) = ratio {
                        assert!((r.w / r.h - ratio).abs() < 1e-9, "{r:?} is not {ratio}");
                    }
                }
            }
        }
    }

    #[test]
    fn typed_values_are_limited() {
        let r = constrain(Rect::new(-1.0, 0.9, 5.0, 0.2), None);
        assert!(close(r, Rect::new(0.0, 0.8, 1.0, 0.2)));
        let r = constrain(Rect::new(0.5, 0.5, 5.0, 2.5), Some(2.0));
        assert!(close(r, Rect::new(0.0, 0.5, 1.0, 0.5)));
        assert!(constrain(Rect::new(0.0, 0.0, -3.0, 0.0), None).is_valid_subrect());
    }

    #[test]
    fn a_fitted_area_has_the_shape_of_the_screen() {
        let surface = (258.4, 161.5);
        for screen in [(1920.0, 1080.0), (1080.0, 1920.0), (1600.0, 1200.0)] {
            let r = fit(matching_ratio(surface, screen));
            assert!(r.is_valid_subrect());
            let shape = (r.w * surface.0) / (r.h * surface.1);
            assert!((shape - screen.0 / screen.1).abs() < 1e-9);
        }
    }
}
