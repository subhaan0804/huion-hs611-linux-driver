//! Shared geometry. Coordinates are normalised (0.0–1.0) unless a name says otherwise.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub const UNIT: Self = Self {
        x: 0.0,
        y: 0.0,
        w: 1.0,
        h: 1.0,
    };

    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }

    /// Expresses `p` relative to this rectangle: the corners become (0,0) and (1,1).
    pub fn to_local(self, p: Point) -> Point {
        Point::new((p.x - self.x) / self.w, (p.y - self.y) / self.h)
    }

    /// Inverse of [`Rect::to_local`].
    pub fn to_parent(self, p: Point) -> Point {
        Point::new(self.x + p.x * self.w, self.y + p.y * self.h)
    }

    /// Expresses `inner`, given in this rectangle's local coordinates, in parent coordinates.
    pub fn nest(self, inner: Rect) -> Rect {
        Rect::new(
            self.x + inner.x * self.w,
            self.y + inner.y * self.h,
            inner.w * self.w,
            inner.h * self.h,
        )
    }

    /// True when the rectangle is finite, has positive size and lies inside the unit square.
    pub fn is_valid_subrect(self) -> bool {
        const SLACK: f64 = 1e-6;
        [self.x, self.y, self.w, self.h]
            .iter()
            .all(|v| v.is_finite())
            && self.w > 0.0
            && self.h > 0.0
            && self.x >= -SLACK
            && self.y >= -SLACK
            && self.x + self.w <= 1.0 + SLACK
            && self.y + self.h <= 1.0 + SLACK
    }
}

/// Clockwise rotation, stored in config files as the number of degrees.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(try_from = "u16", into = "u16")]
pub enum Rotation {
    #[default]
    R0,
    R90,
    R180,
    R270,
}

impl Rotation {
    pub const ALL: [Self; 4] = [Self::R0, Self::R90, Self::R180, Self::R270];

    pub fn point(self, p: Point) -> Point {
        match self {
            Self::R0 => p,
            Self::R90 => Point::new(1.0 - p.y, p.x),
            Self::R180 => Point::new(1.0 - p.x, 1.0 - p.y),
            Self::R270 => Point::new(p.y, 1.0 - p.x),
        }
    }

    /// Rotates a direction, such as tilt, with no translation.
    pub fn vector(self, x: f32, y: f32) -> (f32, f32) {
        match self {
            Self::R0 => (x, y),
            Self::R90 => (-y, x),
            Self::R180 => (-x, -y),
            Self::R270 => (y, -x),
        }
    }

    /// Size of a `w`×`h` surface after rotation.
    pub fn size(self, w: f64, h: f64) -> (f64, f64) {
        match self {
            Self::R0 | Self::R180 => (w, h),
            Self::R90 | Self::R270 => (h, w),
        }
    }
}

impl From<Rotation> for u16 {
    fn from(r: Rotation) -> u16 {
        match r {
            Rotation::R0 => 0,
            Rotation::R90 => 90,
            Rotation::R180 => 180,
            Rotation::R270 => 270,
        }
    }
}

impl TryFrom<u16> for Rotation {
    type Error = String;

    fn try_from(degrees: u16) -> Result<Self, String> {
        match degrees {
            0 => Ok(Self::R0),
            90 => Ok(Self::R90),
            180 => Ok(Self::R180),
            270 => Ok(Self::R270),
            other => Err(format!("rotation must be 0, 90, 180 or 270, not {other}")),
        }
    }
}
