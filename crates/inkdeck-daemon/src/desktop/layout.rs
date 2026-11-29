//! Works out which part of the desktop the pen covers.

use inkdeck_core::config::Mapping;
use inkdeck_core::geometry::Rect;
use inkdeck_ipc::OutputInfo;

/// The target of a mapping as fractions of the whole desktop, or `None` if its monitor is not
/// connected. An empty list means the monitors are unknown, and then only `All` can be resolved.
pub fn target(mapping: &Mapping, outputs: &[OutputInfo]) -> Option<Rect> {
    match mapping {
        Mapping::All => Some(Rect::UNIT),
        Mapping::Monitor { monitor } => monitor_rect(monitor, outputs),
        Mapping::Region { monitor, region } => Some(monitor_rect(monitor, outputs)?.nest(*region)),
    }
}

fn monitor_rect(name: &str, outputs: &[OutputInfo]) -> Option<Rect> {
    let desktop = bounds(outputs)?;
    let monitor = outputs.iter().find(|output| output.name == name)?.rect;
    Some(Rect::new(
        (monitor.x - desktop.x) / desktop.w,
        (monitor.y - desktop.y) / desktop.h,
        monitor.w / desktop.w,
        monitor.h / desktop.h,
    ))
}

/// The smallest rectangle that holds every monitor.
fn bounds(outputs: &[OutputInfo]) -> Option<Rect> {
    let rects = || outputs.iter().map(|output| output.rect);
    let left = rects().map(|r| r.x).reduce(f64::min)?;
    let top = rects().map(|r| r.y).reduce(f64::min)?;
    let right = rects().map(|r| r.x + r.w).reduce(f64::max)?;
    let bottom = rects().map(|r| r.y + r.h).reduce(f64::max)?;
    let bounds = Rect::new(left, top, right - left, bottom - top);
    (bounds.w > 0.0 && bounds.h > 0.0).then_some(bounds)
}

/// The monitor after the one `mapping` uses, from left to right.
pub fn next_monitor(mapping: &Mapping, outputs: &[OutputInfo]) -> Option<String> {
    let mut ordered: Vec<&OutputInfo> = outputs.iter().collect();
    ordered.sort_by(|a, b| {
        a.rect
            .x
            .total_cmp(&b.rect.x)
            .then(a.rect.y.total_cmp(&b.rect.y))
    });
    let current = match mapping {
        Mapping::All => None,
        Mapping::Monitor { monitor } | Mapping::Region { monitor, .. } => {
            ordered.iter().position(|output| output.name == *monitor)
        }
    };
    let index = current.map_or(0, |i| (i + 1) % ordered.len());
    ordered.get(index).map(|output| output.name.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(name: &str, x: f64, y: f64, w: f64, h: f64) -> OutputInfo {
        OutputInfo {
            name: name.into(),
            rect: Rect::new(x, y, w, h),
        }
    }

    fn monitor(name: &str) -> Mapping {
        Mapping::Monitor {
            monitor: name.into(),
        }
    }

    #[test]
    fn a_single_monitor_is_the_whole_desktop() {
        let outputs = [output("A", 0.0, 0.0, 1920.0, 1080.0)];
        assert_eq!(target(&monitor("A"), &outputs), Some(Rect::UNIT));
    }

    #[test]
    fn monitors_of_different_sizes_side_by_side() {
        // B is a 4K monitor at 200%, so it is as large as A in logical pixels.
        let outputs = [
            output("A", 0.0, 0.0, 1920.0, 1080.0),
            output("B", 1920.0, 0.0, 1920.0, 1080.0),
        ];
        assert_eq!(
            target(&monitor("B"), &outputs),
            Some(Rect::new(0.5, 0.0, 0.5, 1.0))
        );
        let region = Rect::new(0.5, 0.5, 0.5, 0.5);
        let mapping = Mapping::Region {
            monitor: "A".into(),
            region,
        };
        assert_eq!(
            target(&mapping, &outputs),
            Some(Rect::new(0.25, 0.5, 0.25, 0.5))
        );
    }

    #[test]
    fn stacked_monitors_with_a_negative_origin() {
        let outputs = [
            output("A", 0.0, 0.0, 2000.0, 1000.0),
            output("B", 500.0, -1000.0, 1000.0, 1000.0),
        ];
        assert_eq!(
            target(&monitor("A"), &outputs),
            Some(Rect::new(0.0, 0.5, 1.0, 0.5))
        );
        assert_eq!(
            target(&monitor("B"), &outputs),
            Some(Rect::new(0.25, 0.0, 0.5, 0.5))
        );
    }

    #[test]
    fn missing_monitors_are_reported() {
        assert_eq!(target(&monitor("A"), &[]), None);
        assert_eq!(
            target(&monitor("C"), &[output("A", 0.0, 0.0, 1.0, 1.0)]),
            None
        );
        assert_eq!(target(&Mapping::All, &[]), Some(Rect::UNIT));
    }

    #[test]
    fn cycling_goes_from_left_to_right_and_wraps() {
        let outputs = [
            output("B", 100.0, 0.0, 100.0, 100.0),
            output("A", 0.0, 0.0, 100.0, 100.0),
        ];
        let next = |mapping| next_monitor(&mapping, &outputs);
        assert_eq!(next(Mapping::All).as_deref(), Some("A"));
        assert_eq!(next(monitor("A")).as_deref(), Some("B"));
        assert_eq!(next(monitor("B")).as_deref(), Some("A"));
        assert_eq!(next(monitor("unplugged")).as_deref(), Some("A"));
        assert_eq!(next_monitor(&monitor("A"), &[]), None);
    }
}
