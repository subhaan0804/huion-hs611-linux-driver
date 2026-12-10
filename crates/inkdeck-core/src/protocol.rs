//! Decoding of vendor-mode reports and of the parameter block (USB string descriptor 200).
//!
//! The layout follows the kernel's `hid-uclogic` "v2" handling. Until `docs/protocol.md` says
//! otherwise it has not been checked against a real HS611, so everything that a capture could
//! contradict is read from [`ProtocolSpec`] rather than hard-coded here.

use crate::device::ProtocolSpec;

/// One decoded report, still in device units.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Report {
    Pen(PenSample),
    /// Pressed press keys; bit 0 is the lowest bit of the first bitmap byte.
    Keys(u32),
    /// Touch strip position, or `None` when no finger is on it.
    Strip(Option<u8>),
    /// Anything unrecognised: foreign report ID, wrong length or unused sub-report.
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PenSample {
    pub x: u32,
    pub y: u32,
    pub pressure: u16,
    pub tilt_x: i8,
    pub tilt_y: i8,
    pub in_range: bool,
    pub tip: bool,
    pub lower: bool,
    pub upper: bool,
}

pub fn parse_report(spec: &ProtocolSpec, data: &[u8]) -> Report {
    // A fixed-size view makes the constant indices below impossible to get out of bounds.
    let Some(r) = data.first_chunk::<12>() else {
        return Report::Unknown;
    };
    if data.len() != spec.report_length || r[0] != spec.report_id {
        return Report::Unknown;
    }
    match r[1] {
        kind if kind == spec.keys_kind => Report::Keys(u32::from_le_bytes([r[4], r[5], r[6], 0])),
        kind if kind == spec.strip_kind => Report::Strip((r[5] != 0).then_some(r[5])),
        kind if spec.ignored_kinds.contains(&kind) => Report::Unknown,
        // A sub-report this description does not know about. Read as a pen, it would move the
        // cursor or end a stroke.
        flags if flags & !spec.pen_flags() != 0 => Report::Unknown,
        _ if is_strip_echo(r) => Report::Unknown,
        flags => {
            let tilt_y = r[11] as i8;
            Report::Pen(PenSample {
                x: u32::from_le_bytes([r[2], r[3], r[8], 0]),
                y: u32::from_le_bytes([r[4], r[5], r[9], 0]),
                pressure: u16::from_le_bytes([r[6], r[7]]),
                tilt_x: r[10] as i8,
                tilt_y: if spec.tilt_y_flipped {
                    tilt_y.saturating_neg()
                } else {
                    tilt_y
                },
                in_range: flags & spec.pen_in_range_mask != 0,
                tip: flags & spec.pen_tip_mask != 0,
                lower: flags & spec.pen_lower_mask != 0,
                upper: flags & spec.pen_upper_mask != 0,
            })
        }
    }
}

/// With the pen hovering near the touch strip, the HS611 sometimes sends a pen report whose fields
/// hold the strip's bytes (`01 01 00 <position>`) instead of coordinates. Read as a pen, it moves the
/// cursor to the top-left corner, and the pen times out of range 100 ms later. Recorded live on
/// 2026-12-10: `08 80 01 01 00 08 00 00 00 00 1e 05`. A real pen at exactly X 257 with Y a whole
/// multiple of 256 and no pressure is so unlikely that dropping it, a single hover report, costs nothing.
fn is_strip_echo(r: &[u8; 12]) -> bool {
    matches!(r[2..10], [0x01, 0x01, 0x00, position, 0, 0, 0, 0] if position <= 8)
}

/// Limits the tablet reports about itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Params {
    pub max_x: u32,
    pub max_y: u32,
    pub max_pressure: u16,
    /// Lines per inch.
    pub resolution: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ParamsError {
    #[error("parameter block is {0} bytes long, expected at least {PARAMS_MIN_LEN}")]
    TooShort(usize),
    #[error("descriptor holds ordinary text, so the tablet does not support vendor mode")]
    CatchAllString,
    #[error("parameter block contains a zero limit")]
    ZeroLimit,
}

pub const PARAMS_MIN_LEN: usize = 18;
pub const PARAMS_MAX_LEN: usize = 32;

/// Decodes the complete string descriptor, including its two header bytes.
pub fn decode_params(raw: &[u8]) -> Result<Params, ParamsError> {
    let Some(b) = raw.first_chunk::<PARAMS_MIN_LEN>() else {
        return Err(ParamsError::TooShort(raw.len()));
    };
    // Some tablets answer every unknown string index with their model name. The kernel rejects
    // those with the same test: UTF-16LE text made only of ASCII characters.
    if raw[2..]
        .as_chunks::<2>()
        .0
        .iter()
        .all(|[low, high]| (0x20..0x7f).contains(low) && *high == 0)
    {
        return Err(ParamsError::CatchAllString);
    }
    let params = Params {
        max_x: u32::from_le_bytes([b[2], b[3], b[4], 0]),
        max_y: u32::from_le_bytes([b[5], b[6], b[7], 0]),
        max_pressure: u16::from_le_bytes([b[8], b[9]]),
        resolution: u16::from_le_bytes([b[10], b[11]]),
    };
    if params.max_x == 0 || params.max_y == 0 || params.max_pressure == 0 {
        return Err(ParamsError::ZeroLimit);
    }
    Ok(params)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::DeviceDescription;
    use proptest::prelude::*;

    fn parse(data: &[u8]) -> Report {
        parse_report(&DeviceDescription::hs611().protocol, data)
    }

    #[test]
    fn pen_fields_come_from_the_documented_bytes() {
        // X = 0x01_C9E0 and Y = 0x01_7E2C exercise the split high bytes.
        let r = [
            0x08, 0x85, 0xe0, 0xc9, 0x2c, 0x7e, 0xff, 0x1f, 1, 1, 10, 0xec,
        ];
        assert_eq!(
            parse(&r),
            Report::Pen(PenSample {
                x: 0x1c9e0,
                y: 0x17e2c,
                pressure: 8191,
                tilt_x: 10,
                tilt_y: 20, // 0xec is -20, flipped
                in_range: true,
                tip: true,
                lower: false,
                upper: true,
            })
        );
    }

    #[test]
    fn keys_span_three_bytes() {
        let r = [0x08, 0xe0, 1, 1, 0x01, 0x02, 0x04, 0, 0, 0, 0, 0];
        assert_eq!(parse(&r), Report::Keys(0x04_0201));
    }

    #[test]
    fn strip_zero_means_lifted() {
        let mut r = [0x08, 0xf0, 1, 1, 0, 5, 0, 0, 0, 0, 0, 0];
        assert_eq!(parse(&r), Report::Strip(Some(5)));
        r[5] = 0;
        assert_eq!(parse(&r), Report::Strip(None));
    }

    #[test]
    fn foreign_reports_are_unknown() {
        assert_eq!(parse(&[]), Report::Unknown);
        assert_eq!(parse(&[0x08, 0x80]), Report::Unknown);
        assert_eq!(parse(&[0x0a; 12]), Report::Unknown);
        assert_eq!(parse(&[0x08; 13]), Report::Unknown);
        assert_eq!(
            parse(&[0x08, 0xf1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0]),
            Report::Unknown
        );
    }

    #[test]
    fn unknown_sub_reports_are_not_read_as_the_pen() {
        // 0xc0 and 0x08 carry bits that are not pen flags; 0x87 and 0x00 are pen reports.
        for kind in [0xc0, 0x88, 0x08, 0xa1] {
            let r = [0x08, kind, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0];
            assert_eq!(parse(&r), Report::Unknown, "{kind:#x}");
        }
        for kind in [0x87, 0x00] {
            let r = [0x08, kind, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0];
            assert!(matches!(parse(&r), Report::Pen(_)), "{kind:#x}");
        }
    }

    #[test]
    fn strip_bytes_in_a_pen_report_are_ignored() {
        // Recorded live: the pen hovering near the strip.
        for r in [
            [0x08, 0x80, 1, 1, 0, 8, 0, 0, 0, 0, 0x1e, 0x05],
            [0x08, 0x80, 1, 1, 0, 0, 0, 0, 0, 0, 0x1e, 0x05],
        ] {
            assert_eq!(parse(&r), Report::Unknown, "{r:02x?}");
        }
        // The same corner with pressure, or a position the strip cannot have, is still the pen.
        let pressed = [0x08, 0x81, 1, 1, 0, 8, 0x10, 0, 0, 0, 0, 0];
        assert!(matches!(parse(&pressed), Report::Pen(_)));
        let off_strip = [0x08, 0x80, 1, 1, 0, 9, 0, 0, 0, 0, 0, 0];
        assert!(matches!(parse(&off_strip), Report::Pen(_)));
    }

    #[test]
    fn params_decode() {
        let mut raw = [0u8; 18];
        raw[..12].copy_from_slice(&[18, 3, 0xe0, 0xc9, 0, 0x2c, 0x7e, 0, 0xff, 0x1f, 0xd8, 0x13]);
        assert_eq!(
            decode_params(&raw),
            Ok(Params {
                max_x: 51680,
                max_y: 32300,
                max_pressure: 8191,
                resolution: 5080
            })
        );
    }

    #[test]
    fn params_reject_text_short_and_zero_blocks() {
        let mut text = vec![18, 3];
        text.extend("HS611 xx".encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(decode_params(&text), Err(ParamsError::CatchAllString));
        assert_eq!(decode_params(&[0; 17]), Err(ParamsError::TooShort(17)));
        assert_eq!(decode_params(&[0; 18]), Err(ParamsError::ZeroLimit));
    }

    proptest! {
        #[test]
        fn parsing_never_panics(data in proptest::collection::vec(any::<u8>(), 0..40)) {
            let _ = parse(&data);
            let _ = decode_params(&data);
        }
    }
}
