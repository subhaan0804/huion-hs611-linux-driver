//! The format of recorded reports, used for fixtures and replay.
//!
//! A file holds the 8-byte [`MAGIC`] and then one record per report: the time in microseconds
//! (u64), the interface number (u8), the length (u16) and the report itself. Numbers are
//! little-endian.

use std::io::{self, Read, Write};
use std::time::Duration;

const MAGIC: &[u8; 8] = b"INKCAP1\n";
const HEADER_LEN: usize = 11;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    /// Time since the capture started.
    pub at: Duration,
    pub interface: u8,
    pub data: Vec<u8>,
}

pub struct Writer<W: Write>(W);

impl<W: Write> Writer<W> {
    pub fn new(mut inner: W) -> io::Result<Self> {
        inner.write_all(MAGIC)?;
        Ok(Self(inner))
    }

    pub fn write(&mut self, at: Duration, interface: u8, data: &[u8]) -> io::Result<()> {
        let length = u16::try_from(data.len()).map_err(io::Error::other)?;
        self.0.write_all(&(at.as_micros() as u64).to_le_bytes())?;
        self.0.write_all(&[interface])?;
        self.0.write_all(&length.to_le_bytes())?;
        self.0.write_all(data)
    }

    pub fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }

    pub fn finish(mut self) -> io::Result<()> {
        self.0.flush()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum CaptureError {
    #[error("cannot read the capture: {0}")]
    Io(#[from] io::Error),
    #[error("this is not an Inkdeck capture")]
    NotACapture,
    #[error("the capture is cut off after {0} complete reports")]
    Truncated(usize),
}

pub fn read(mut input: impl Read) -> Result<Vec<Record>, CaptureError> {
    let mut bytes = Vec::new();
    input.read_to_end(&mut bytes)?;
    let mut rest = bytes.strip_prefix(MAGIC).ok_or(CaptureError::NotACapture)?;
    let mut records = Vec::new();
    while !rest.is_empty() {
        let (record, remaining) =
            split_record(rest).ok_or(CaptureError::Truncated(records.len()))?;
        records.push(record);
        rest = remaining;
    }
    Ok(records)
}

fn split_record(bytes: &[u8]) -> Option<(Record, &[u8])> {
    let (header, rest) = bytes.split_first_chunk::<HEADER_LEN>()?;
    let [t0, t1, t2, t3, t4, t5, t6, t7, interface, l0, l1] = *header;
    let (data, rest) = rest.split_at_checked(usize::from(u16::from_le_bytes([l0, l1])))?;
    let micros = u64::from_le_bytes([t0, t1, t2, t3, t4, t5, t6, t7]);
    let record = Record {
        at: Duration::from_micros(micros),
        interface,
        data: data.to_vec(),
    };
    Some((record, rest))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captures_round_trip_and_damage_is_detected() {
        let record = |ms, interface, data: &[u8]| Record {
            at: Duration::from_millis(ms),
            interface,
            data: data.to_vec(),
        };
        let records = [record(0, 0, &[8, 0xe0, 1]), record(5000, 2, &[])];
        let mut file = Vec::new();
        let mut writer = Writer::new(&mut file).unwrap();
        for r in &records {
            writer.write(r.at, r.interface, &r.data).unwrap();
        }
        writer.finish().unwrap();

        assert_eq!(read(&file[..]).unwrap(), records);
        assert!(matches!(
            read(&file[..file.len() - 1]),
            Err(CaptureError::Truncated(1))
        ));
        assert!(matches!(
            read(&b"something else"[..]),
            Err(CaptureError::NotACapture)
        ));
    }
}
