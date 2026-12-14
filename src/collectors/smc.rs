//! Fan speeds from the System Management Controller, through the AppleSMC user client.

use std::ffi::c_void;
use std::mem::size_of;

use mach2::traps::mach_task_self;
use objc2_io_kit::{IOConnectCallStructMethod, IOServiceClose, IOServiceOpen, io_connect_t};

use crate::collectors::registry::Entry;

/// The user client's one struct method, which every SMC command goes through.
const CALL_SELECTOR: u32 = 2;
const READ_BYTES: u8 = 5;
const READ_KEY_INFO: u8 = 9;

const fn four_cc(code: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*code)
}

const FAN_COUNT: u32 = four_cc(b"FNum");
const UNSIGNED_BYTE: u32 = four_cc(b"ui8 ");
const FLOAT: u32 = four_cc(b"flt ");
const FIXED_POINT_E2: u32 = four_cc(b"fpe2");

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Version {
    major: u8,
    minor: u8,
    build: u8,
    reserved: u8,
    release: u16,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct PowerLimits {
    version: u16,
    length: u16,
    cpu: u32,
    gpu: u32,
    memory: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct KeyInfo {
    size: u32,
    kind: u32,
    attributes: u8,
}

/// The message AppleSMC's struct method takes and returns, laid out as its C struct is.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Message {
    key: u32,
    version: Version,
    limits: PowerLimits,
    info: KeyInfo,
    result: u8,
    status: u8,
    command: u8,
    data: u32,
    bytes: [u8; 32],
}

/// A value of SMC type `kind` from its bytes; `None` for a type fans don't use.
fn number(kind: u32, bytes: &[u8]) -> Option<f64> {
    match kind {
        UNSIGNED_BYTE => bytes.first().map(|&byte| f64::from(byte)),
        FLOAT => Some(f64::from(f32::from_le_bytes(
            bytes.get(..4)?.try_into().ok()?,
        ))),
        FIXED_POINT_E2 => {
            Some(f64::from(u16::from_be_bytes(bytes.get(..2)?.try_into().ok()?)) / 4.0)
        }
        _ => None,
    }
}

fn fan_speed_key(fan: u8) -> u32 {
    four_cc(&[b'F', b'0' + fan, b'A', b'c'])
}

/// An open connection to the SMC, closed when dropped.
pub struct Smc(io_connect_t);

impl Drop for Smc {
    fn drop(&mut self) {
        IOServiceClose(self.0);
    }
}

impl Smc {
    pub fn open() -> Option<Smc> {
        let service = Entry::of_class(c"AppleSMC")?;
        let mut connection = 0;
        // SAFETY: `connection` receives the client's port on success.
        let result = unsafe { IOServiceOpen(service.raw(), mach_task_self(), 0, &mut connection) };
        (result == 0 && connection != 0).then_some(Smc(connection))
    }

    fn call(&self, input: &Message) -> Option<Message> {
        let mut output = Message::default();
        let mut size = size_of::<Message>();
        // SAFETY: both buffers are `Message`s, and their size goes with them.
        let result = unsafe {
            IOConnectCallStructMethod(
                self.0,
                CALL_SELECTOR,
                (&raw const *input).cast::<c_void>(),
                size_of::<Message>(),
                (&raw mut output).cast::<c_void>(),
                &mut size,
            )
        };
        (result == 0 && output.result == 0).then_some(output)
    }

    fn read(&self, key: u32) -> Option<f64> {
        let info = self.call(&Message {
            key,
            command: READ_KEY_INFO,
            ..Message::default()
        })?;
        let value = self.call(&Message {
            key,
            info: info.info,
            command: READ_BYTES,
            ..Message::default()
        })?;
        let size = usize::try_from(info.info.size).ok()?.min(value.bytes.len());
        number(info.info.kind, &value.bytes[..size])
    }

    /// Each fan's speed in rpm; empty for a Mac without fans.
    pub fn fans(&self) -> Vec<f64> {
        let count = self.read(FAN_COUNT).unwrap_or(0.0) as u8;
        (0..count.min(10))
            .filter_map(|fan| self.read(fan_speed_key(fan)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::offset_of;

    #[test]
    fn the_message_matches_the_smc_struct_layout() {
        assert_eq!(size_of::<Message>(), 80);
        assert_eq!(offset_of!(Message, limits), 12);
        assert_eq!(offset_of!(Message, info), 28);
        assert_eq!(offset_of!(Message, result), 40);
        assert_eq!(offset_of!(Message, command), 42);
        assert_eq!(offset_of!(Message, data), 44);
        assert_eq!(offset_of!(Message, bytes), 48);
    }

    #[test]
    fn fan_values_read_as_their_smc_type_says() {
        assert_eq!(number(UNSIGNED_BYTE, &[2]), Some(2.0));
        assert_eq!(number(FLOAT, &2400.5f32.to_le_bytes()), Some(2400.5));
        assert_eq!(number(FIXED_POINT_E2, &[0x25, 0x80]), Some(2400.0));
        assert_eq!(number(four_cc(b"sp78"), &[1, 2]), None);
        assert_eq!(number(FLOAT, &[1, 2]), None);
    }

    #[test]
    fn each_fan_has_its_own_speed_key() {
        assert_eq!(fan_speed_key(0), four_cc(b"F0Ac"));
        assert_eq!(fan_speed_key(1), four_cc(b"F1Ac"));
    }

    #[test]
    fn fan_speeds_are_plausible_when_the_smc_opens() {
        let Some(smc) = Smc::open() else {
            return;
        };
        assert!(smc.fans().iter().all(|&rpm| (0.0..20_000.0).contains(&rpm)));
    }
}
