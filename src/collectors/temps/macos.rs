//! Temperatures from the IOHID sensors `helpers/temps.swift` read, without the Swift helper.
//!
//! sysinfo's `Components` keeps one sensor per name, but a Mac can have several sensors that share
//! a name (such as "gas gauge battery") which the helper averaged, so they are read here the way
//! the helper read them.

use crate::core::num::js_max;
use crate::state::{CpuTemps, Temps};
use objc2_core_foundation::{
    CFAllocator, CFDictionary, CFNumber, CFRetained, CFString, CFType, cf_type,
};
use objc2_io_kit::{IOHIDEventSystemClient, IOHIDServiceClient};
use std::ptr::NonNull;

#[repr(C)]
struct IOHIDEvent(std::ffi::c_void);

cf_type!(
    unsafe impl IOHIDEvent {}
);

const TEMPERATURE_EVENT: i64 = 15;
const TEMPERATURE_FIELD: u32 = (TEMPERATURE_EVENT as u32) << 16;
const APPLE_VENDOR_PAGE: i32 = 0xff00;
const TEMPERATURE_SENSOR_USAGE: i32 = 5;

// Private IOKit calls, as the Swift helper looked them up; they have been in IOKit since macOS 10.x.
#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOHIDEventSystemClientCreate(
        allocator: Option<&CFAllocator>,
    ) -> Option<NonNull<IOHIDEventSystemClient>>;
    fn IOHIDEventSystemClientSetMatching(
        client: &IOHIDEventSystemClient,
        matching: &CFDictionary,
    ) -> i32;
    fn IOHIDServiceClientCopyEvent(
        service: &IOHIDServiceClient,
        event_type: i64,
        options: i32,
        timestamp: i64,
    ) -> Option<NonNull<IOHIDEvent>>;
    fn IOHIDEventGetFloatValue(event: &IOHIDEvent, field: u32) -> f64;
}

/// A reading outside (0, 130] °C is not a real temperature.
fn plausible(value: f64) -> Option<f64> {
    (value.is_finite() && value > 0.0 && value <= 130.0).then_some(value)
}

/// One decimal, rounded through text as `%.1f` prints it, so a reading carries no float noise past
/// the tenths.
fn printed(value: f64) -> f64 {
    format!("{value:.1}").parse().unwrap_or(f64::NAN)
}

fn mean(values: &[f64]) -> Option<f64> {
    (!values.is_empty()).then(|| values.iter().sum::<f64>() / values.len() as f64)
}

fn max(values: &[f64]) -> Option<f64> {
    values.iter().copied().reduce(js_max)
}

fn is_cpu(name: &str) -> bool {
    name.contains("tdie") || name.contains("MTR Temp")
}

fn is_ssd(name: &str) -> bool {
    name.starts_with("NAND")
}

fn is_battery(name: &str) -> bool {
    name.to_lowercase().contains("battery")
}

/// Sensors no figure uses are skipped: their events are the slowest to copy.
fn is_used(name: &str) -> bool {
    is_cpu(name) || is_ssd(name) || is_battery(name)
}

/// What one helper line became, from (sensor name, °C) pairs in the order the event system lists them.
pub fn temps_from_readings(readings: &[(String, f64)]) -> Temps {
    let valid: Vec<&(String, f64)> = readings
        .iter()
        .filter(|(_, value)| *value > 0.0 && *value < 130.0)
        .collect();
    let values = |keep: &dyn Fn(&str) -> bool| -> Vec<f64> {
        valid
            .iter()
            .filter(|(name, _)| keep(name))
            .map(|(_, value)| *value)
            .collect()
    };
    let cpu = values(&is_cpu);
    let ssd = values(&is_ssd);
    let battery = values(&is_battery);
    let figure = |value: Option<f64>| value.map(printed).and_then(plausible);
    Temps {
        cpu: figure(mean(&cpu))
            .zip(figure(max(&cpu)))
            .map(|(mean, max)| CpuTemps { mean, max }),
        ssd: figure(max(&ssd)),
        battery: figure(mean(&battery)),
    }
}

/// A sensor and its name, kept so the name is asked for once per sensor rather than once per read.
struct Sensor {
    service: CFRetained<IOHIDServiceClient>,
    name: Option<String>,
}

pub struct TempsReader {
    client: CFRetained<IOHIDEventSystemClient>,
    sensors: Vec<Sensor>,
}

// SAFETY: the client and services are only used through `&mut self`, so one thread at a time; CF
// retain and release are thread-safe.
unsafe impl Send for TempsReader {}

impl TempsReader {
    /// A reader when the Mac has temperature sensors to read (Apple silicon does; Intel Macs list none).
    pub fn new() -> Option<Self> {
        // SAFETY: a Create call returns a +1 reference or null.
        let client = unsafe { CFRetained::from_raw(IOHIDEventSystemClientCreate(None)?) };
        let keys = [
            &*CFString::from_static_str("PrimaryUsagePage"),
            &*CFString::from_static_str("PrimaryUsage"),
        ];
        let values = [
            &*CFNumber::new_i32(APPLE_VENDOR_PAGE),
            &*CFNumber::new_i32(TEMPERATURE_SENSOR_USAGE),
        ];
        let matching = CFDictionary::from_slices(&keys, &values);
        // SAFETY: both arguments are live CF objects of the declared types.
        unsafe { IOHIDEventSystemClientSetMatching(&client, matching.as_opaque()) };
        let mut reader = Self {
            client,
            sensors: Vec::new(),
        };
        reader.refresh_sensors()?;
        (!reader.sensors.is_empty()).then_some(reader)
    }

    /// The event system's current services, reusing the names of ones already seen. The kept
    /// references stop a service's address from being reused while it is remembered.
    fn refresh_sensors(&mut self) -> Option<()> {
        let services = self.client.services()?;
        // SAFETY: the array holds CF objects, and each is type-checked by `downcast`.
        let services = unsafe { services.cast_unchecked::<CFType>() };
        let product = CFString::from_static_str("Product");
        let mut known = std::mem::take(&mut self.sensors);
        self.sensors = services
            .iter()
            .filter_map(|service| service.downcast::<IOHIDServiceClient>().ok())
            .map(|service| {
                let seen = known.iter().position(|sensor| {
                    CFRetained::as_ptr(&sensor.service) == CFRetained::as_ptr(&service)
                });
                match seen {
                    Some(index) => known.swap_remove(index),
                    None => Sensor {
                        name: service
                            .property(&product)
                            .and_then(|name| name.downcast::<CFString>().ok())
                            .map(|name| name.to_string()),
                        service,
                    },
                }
            })
            .collect();
        Some(())
    }

    fn readings(&self) -> Vec<(String, f64)> {
        self.sensors
            .iter()
            .filter_map(|sensor| {
                let name = sensor.name.as_deref().filter(|name| is_used(name))?;
                // SAFETY: the service is live; a Copy call returns a +1 reference or null.
                let event = unsafe {
                    CFRetained::from_raw(IOHIDServiceClientCopyEvent(
                        &sensor.service,
                        TEMPERATURE_EVENT,
                        0,
                        0,
                    )?)
                };
                // SAFETY: `event` is the live temperature event just copied.
                let value = unsafe { IOHIDEventGetFloatValue(&event, TEMPERATURE_FIELD) };
                Some((name.to_string(), value))
            })
            .collect()
    }

    /// One reading of every sensor, like one line of the helper; `None` when the event system
    /// cannot list its services.
    pub fn read(&mut self) -> Option<Temps> {
        self.refresh_sensors()?;
        Some(temps_from_readings(&self.readings()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn readings(list: &[(&str, f64)]) -> Vec<(String, f64)> {
        list.iter()
            .map(|(name, value)| (name.to_string(), *value))
            .collect()
    }

    #[test]
    fn readings_become_the_helpers_figures() {
        let first = readings(&[
            ("PMU tdie1", 41.0),
            ("PMU tdie2", 44.1),
            ("PMU tdev1", 90.0),
            ("PMU2 tdie1", 47.5),
            ("NAND CH0 temp", 39.0),
            ("NAND CH1 temp", 41.0),
            ("gas gauge battery", 35.0),
            ("gas gauge battery", 36.2),
        ]);
        assert_eq!(
            temps_from_readings(&first),
            Temps {
                cpu: Some(CpuTemps {
                    mean: 44.2,
                    max: 47.5
                }),
                ssd: Some(41.0),
                battery: Some(35.6),
            }
        );
        let second = readings(&[
            ("PMU tdie1", 41.2),
            ("MTR Temp Sensor1", 49.0),
            ("NAND CH0 temp", 41.0),
        ]);
        assert_eq!(
            temps_from_readings(&second),
            Temps {
                cpu: Some(CpuTemps {
                    mean: 45.1,
                    max: 49.0
                }),
                ssd: Some(41.0),
                battery: None,
            }
        );
    }

    #[test]
    fn impossible_readings_are_dropped() {
        let hot = readings(&[
            ("PMU tdie1", -22.0),
            ("PMU tdie2", 130.0),
            ("NAND CH0 temp", 200.0),
            ("Battery", 0.0),
        ]);
        assert_eq!(
            temps_from_readings(&hot),
            Temps {
                cpu: None,
                ssd: None,
                battery: None
            }
        );
    }

    #[test]
    fn figures_round_to_one_decimal_like_printf_before_the_plausible_check() {
        let tiny = readings(&[("PMU tdie1", 0.04), ("NAND", 34.25), ("BATTERY x", 46.45)]);
        assert_eq!(
            temps_from_readings(&tiny),
            Temps {
                cpu: None,
                ssd: Some(34.2),
                battery: Some(46.5),
            }
        );
    }

    #[test]
    fn skipping_unused_sensors_keeps_the_figures() {
        let all = readings(&[
            ("PMU tdie1", 41.0),
            ("PMU tdev1", 90.0),
            ("PMU tcal", 51.8),
            ("NAND CH0 temp", 39.0),
            ("gas gauge battery", 35.0),
            ("als-temp", 30.0),
        ]);
        let used: Vec<(String, f64)> = all
            .iter()
            .filter(|(name, _)| is_used(name))
            .cloned()
            .collect();
        assert_eq!(used.len(), 3);
        assert_eq!(temps_from_readings(&used), temps_from_readings(&all));
    }

    #[test]
    fn temps_are_plausible_when_present() {
        let Some(mut reader) = TempsReader::new() else {
            return;
        };
        let temps = reader.read().expect("sensors read");
        let plausible = |value: f64| value > 0.0 && value <= 130.0;
        if let Some(cpu) = temps.cpu {
            assert!(plausible(cpu.mean) && plausible(cpu.max) && cpu.mean <= cpu.max);
        }
        assert!(temps.ssd.is_none_or(plausible));
        assert!(temps.battery.is_none_or(plausible));
    }

    #[test]
    fn the_reader_moves_to_a_collector_thread() {
        fn sendable<T: Send>() {}
        sendable::<TempsReader>();
    }
}
