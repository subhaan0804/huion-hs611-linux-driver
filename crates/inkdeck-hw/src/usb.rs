//! Switches the tablet between firmware mode and vendor mode.

use std::time::Duration;

use anyhow::{Context, Result, bail};
use inkdeck_core::device::UsbSpec;
use inkdeck_core::protocol::{PARAMS_MAX_LEN, Params, decode_params};
use nusb::MaybeFuture;
use nusb::transfer::{ControlIn, ControlType, Recipient};

const GET_DESCRIPTOR: u8 = 0x06;
const STRING_DESCRIPTOR: u16 = 0x03;
const US_ENGLISH: u16 = 0x0409;
const TIMEOUT: Duration = Duration::from_secs(1);

/// Reading this string also switches the tablet to vendor mode.
const PARAMS_INDEX: u8 = 200;
const FIRMWARE_INDEX: u8 = 201;
const MAX_STRING_LEN: u16 = 255;

pub struct Tablet {
    device: nusb::Device,
}

impl Tablet {
    /// Opens the tablet without changing its mode.
    pub fn open(usb: &UsbSpec) -> Result<Self> {
        let info = nusb::list_devices()
            .wait()
            .context("cannot list USB devices")?
            .find(|d| (d.vendor_id(), d.product_id()) == (usb.vendor_id, usb.product_id))
            .context("the tablet is not connected")?;
        let device = info.open().wait().context(
            "cannot open the tablet. If this is a permission error, install the udev rule with \
             dist/install-udev.sh and plug the tablet in again",
        )?;
        Ok(Self { device })
    }

    /// Reads the firmware ID. This does not change the mode.
    pub fn firmware_id(&self) -> Result<String> {
        let raw = self.string_descriptor(FIRMWARE_INDEX, MAX_STRING_LEN)?;
        decode_string(&raw).context("the firmware ID is not a valid string")
    }

    /// Switches to vendor mode. From then on the kernel's own driver gets no pen input until
    /// the tablet is reset or plugged in again, so dropping the returned guard resets it.
    pub fn enter_vendor_mode(self) -> Result<VendorMode> {
        // The guard exists before the request, because even a failed read may have switched
        // the tablet.
        let mut mode = VendorMode {
            tablet: self,
            raw_params: Vec::new(),
            active: true,
        };
        mode.raw_params = mode
            .tablet
            .string_descriptor(PARAMS_INDEX, PARAMS_MAX_LEN as u16)?;
        Ok(mode)
    }

    /// Resets the tablet, which is expected to bring back firmware mode.
    pub fn reset(&self) -> Result<()> {
        self.device
            .reset()
            .wait()
            .context("cannot reset the tablet; plug it in again instead")
    }

    fn string_descriptor(&self, index: u8, length: u16) -> Result<Vec<u8>> {
        // nusb's own helper asks for 4096 bytes. The kernel asks for no more than these
        // lengths, and that is the only behaviour the firmware is known to accept.
        let request = ControlIn {
            control_type: ControlType::Standard,
            recipient: Recipient::Device,
            request: GET_DESCRIPTOR,
            value: STRING_DESCRIPTOR << 8 | u16::from(index),
            index: US_ENGLISH,
            length,
        };
        let data = self
            .device
            .control_in(request, TIMEOUT)
            .wait()
            .with_context(|| format!("cannot read string descriptor {index}"))?;
        if data.len() < 2 || u16::from(data[1]) != STRING_DESCRIPTOR {
            bail!("string descriptor {index} is malformed: {data:02x?}");
        }
        Ok(data)
    }
}

/// A tablet in vendor mode. Dropping it restores firmware mode.
pub struct VendorMode {
    tablet: Tablet,
    raw_params: Vec<u8>,
    active: bool,
}

impl VendorMode {
    /// The parameter block exactly as received.
    pub fn raw_params(&self) -> &[u8] {
        &self.raw_params
    }

    pub fn params(&self) -> Result<Params> {
        decode_params(&self.raw_params)
            .with_context(|| format!("unexpected parameter block {:02x?}", self.raw_params))
    }

    /// Restores firmware mode and reports any error, which dropping the guard cannot do.
    pub fn restore(mut self) -> Result<()> {
        self.active = false;
        self.tablet.reset()
    }
}

impl Drop for VendorMode {
    fn drop(&mut self) {
        if self.active {
            // There is nothing left to try, and after an unplug there is nothing to restore.
            let _ = self.tablet.reset();
        }
    }
}

/// Decodes a string descriptor: its length, its type and then UTF-16LE text.
fn decode_string(raw: &[u8]) -> Option<String> {
    let end = usize::from(*raw.first()?).min(raw.len());
    let units: Vec<u16> = raw
        .get(2..end)?
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .collect();
    String::from_utf16(&units).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn string_descriptors_decode_and_bad_lengths_do_not_panic() {
        let mut raw = vec![0, 3];
        raw.extend("HUION_T19c".encode_utf16().flat_map(u16::to_le_bytes));
        raw[0] = raw.len() as u8;
        assert_eq!(decode_string(&raw).as_deref(), Some("HUION_T19c"));
        raw[0] = 255;
        assert_eq!(decode_string(&raw).as_deref(), Some("HUION_T19c"));
        raw[0] = 1;
        assert_eq!(decode_string(&raw), None);
        assert_eq!(decode_string(&[]), None);
    }
}
