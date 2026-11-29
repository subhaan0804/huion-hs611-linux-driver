//! Finds the tablet's device nodes in sysfs.
//!
//! Names like `hidraw2` and `event6` change when the tablet is plugged in again, so nodes are
//! always looked up by USB ID and interface number.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use inkdeck_core::device::UsbSpec;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InterfaceNode {
    pub interface: u8,
    /// Such as `/dev/hidraw2`.
    pub hidraw: PathBuf,
    /// Such as `/dev/input/event7`.
    pub events: Vec<PathBuf>,
    /// Kernel driver bound to the interface, such as `hid-generic`.
    pub driver: Option<String>,
}

/// The tablet's interfaces in order, or an empty list when it is not connected.
pub fn find(usb: &UsbSpec) -> io::Result<Vec<InterfaceNode>> {
    find_in(Path::new("/sys/class/hidraw"), usb)
}

fn find_in(class_dir: &Path, usb: &UsbSpec) -> io::Result<Vec<InterfaceNode>> {
    let entries = match fs::read_dir(class_dir) {
        Ok(entries) => entries,
        // The directory only exists while there is at least one hidraw device.
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    // An entry can vanish during the scan if a device is unplugged, so unreadable ones are
    // skipped.
    let mut nodes: Vec<_> = entries
        .flatten()
        .filter_map(|e| inspect(&e.path(), usb))
        .collect();
    nodes.sort_by_key(|node| node.interface);
    Ok(nodes)
}

fn inspect(class_entry: &Path, usb: &UsbSpec) -> Option<InterfaceNode> {
    let hid = fs::canonicalize(class_entry.join("device")).ok()?;
    let uevent = fs::read_to_string(hid.join("uevent")).ok()?;
    let id = uevent
        .lines()
        .find_map(|line| line.strip_prefix("HID_ID="))?;
    if parse_hid_id(id)? != (u32::from(usb.vendor_id), u32::from(usb.product_id)) {
        return None;
    }
    let interface = fs::read_to_string(hid.parent()?.join("bInterfaceNumber")).ok()?;
    let driver = fs::read_link(hid.join("driver")).ok();
    Some(InterfaceNode {
        interface: u8::from_str_radix(interface.trim(), 16).ok()?,
        hidraw: Path::new("/dev").join(class_entry.file_name()?),
        events: event_nodes(&hid),
        driver: driver.and_then(|path| Some(path.file_name()?.to_str()?.to_owned())),
    })
}

/// Splits `bus:vendor:product`, all in hexadecimal.
fn parse_hid_id(id: &str) -> Option<(u32, u32)> {
    let mut parts = id
        .split(':')
        .skip(1)
        .map(|part| u32::from_str_radix(part, 16).ok());
    Some((parts.next()??, parts.next()??))
}

fn event_nodes(hid: &Path) -> Vec<PathBuf> {
    let children = |dir: PathBuf| fs::read_dir(dir).into_iter().flatten().flatten();
    let mut events: Vec<PathBuf> = children(hid.join("input"))
        .flat_map(|input| children(input.path()))
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("event"))
        .map(|entry| Path::new("/dev/input").join(entry.file_name()))
        .collect();
    events.sort();
    events
}

#[cfg(test)]
mod tests {
    use super::*;
    use inkdeck_core::device::DeviceDescription;
    use std::os::unix::fs::symlink;

    /// Recreates the sysfs layout of one HID interface.
    fn add(root: &Path, hidraw: &str, hid_id: &str, interface: &str, event: Option<&str>) {
        let hid = root
            .join("devices")
            .join(format!("usb-{hidraw}"))
            .join("hid");
        fs::create_dir_all(&hid).unwrap();
        fs::write(hid.join("uevent"), format!("DRIVER=x\nHID_ID={hid_id}\n")).unwrap();
        fs::write(
            hid.parent().unwrap().join("bInterfaceNumber"),
            format!("{interface}\n"),
        )
        .unwrap();
        symlink("/bus/hid/drivers/hid-generic", hid.join("driver")).unwrap();
        if let Some(event) = event {
            fs::create_dir_all(hid.join("input/input8").join(event)).unwrap();
        }
        let entry = root.join("class").join(hidraw);
        fs::create_dir_all(&entry).unwrap();
        symlink(&hid, entry.join("device")).unwrap();
    }

    #[test]
    fn finds_interfaces_by_id_and_number() {
        let root = tempfile::tempdir().unwrap();
        add(root.path(), "hidraw9", "0003:0000256C:0000006F", "00", None);
        add(
            root.path(),
            "hidraw1",
            "0003:0000256C:0000006F",
            "02",
            Some("event7"),
        );
        add(root.path(), "hidraw0", "0003:00001A2C:000045EA", "00", None);
        let usb = &DeviceDescription::hs611().usb;
        let nodes = find_in(&root.path().join("class"), usb).unwrap();
        assert_eq!(nodes.len(), 2);
        assert_eq!(
            (nodes[0].interface, nodes[0].hidraw.as_path()),
            (0, Path::new("/dev/hidraw9"))
        );
        assert_eq!(nodes[0].driver.as_deref(), Some("hid-generic"));
        assert_eq!(nodes[1].interface, 2);
        assert_eq!(nodes[1].events, [Path::new("/dev/input/event7")]);
    }

    #[test]
    fn no_hidraw_devices_is_not_an_error() {
        let usb = &DeviceDescription::hs611().usb;
        assert_eq!(find_in(Path::new("/nonexistent"), usb).unwrap(), []);
    }
}
