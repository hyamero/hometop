//! The GPU's clock and power from IOReport, and its core count from the IORegistry.

use std::ffi::c_void;
use std::ptr::{self, NonNull};

use objc2_core_foundation::{
    CFArray, CFData, CFDictionary, CFMutableDictionary, CFNumber, CFRetained, CFString, CFType,
    cf_type,
};

use crate::collectors::registry::Entry;

const PERFORMANCE_GROUP: &str = "GPU Stats";
const PERFORMANCE_SUBGROUP: &str = "GPU Performance States";
const PERFORMANCE_CHANNEL: &str = "GPUPH";
const ENERGY_GROUP: &str = "Energy Model";
const ENERGY_CHANNELS: [&str; 2] = ["GPU Energy", "GPU"];
const GPU_TABLE: &str = "voltage-states9";

/// One channel of an IOReport sample delta, as the parsing below needs it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Channel {
    pub group: String,
    pub subgroup: String,
    pub name: String,
    pub unit: String,
    pub value: i64,
    pub states: Vec<(String, i64)>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GpuReading {
    pub mhz: Option<f64>,
    pub watts: Option<f64>,
}

/// The frequencies in a pmgr `voltage-states` table: (Hz, mV) pairs of native-endian `u32`s.
pub fn table_frequencies(bytes: &[u8]) -> Vec<u32> {
    bytes
        .chunks_exact(8)
        .filter_map(|pair| pair[..4].try_into().ok().map(u32::from_ne_bytes))
        .collect()
}

fn p_state(name: &str) -> Option<usize> {
    name.strip_prefix('P')?.parse().ok()
}

/// The clock while the GPU was busy, weighted by how long it spent in each P-state; `None` when it
/// spent the whole interval off or idle.
pub fn busy_mhz(states: &[(String, i64)], table_hz: &[u32]) -> Option<f64> {
    let first_is_off = table_hz.first() == Some(&0);
    let (mut ticks, mut weighted) = (0.0, 0.0);
    for (name, residency) in states {
        let Some(level) = p_state(name) else {
            continue;
        };
        let index = if first_is_off { level } else { level - 1 };
        let Some(&hz) = table_hz.get(index) else {
            continue;
        };
        ticks += *residency as f64;
        weighted += *residency as f64 * f64::from(hz);
    }
    (ticks > 0.0).then(|| weighted / ticks / 1e6)
}

pub fn joules(unit: &str, value: i64) -> Option<f64> {
    let per_joule = match unit {
        "mJ" => 1e3,
        "uJ" | "µJ" => 1e6,
        "nJ" => 1e9,
        _ => return None,
    };
    Some(value as f64 / per_joule)
}

pub fn gpu_reading(channels: &[Channel], table_hz: &[u32], seconds: f64) -> GpuReading {
    let mhz = channels
        .iter()
        .find(|channel| {
            channel.group == PERFORMANCE_GROUP
                && channel.subgroup == PERFORMANCE_SUBGROUP
                && channel.name == PERFORMANCE_CHANNEL
        })
        .and_then(|channel| busy_mhz(&channel.states, table_hz));
    let energy = ENERGY_CHANNELS.iter().find_map(|wanted| {
        channels
            .iter()
            .find(|channel| channel.group == ENERGY_GROUP && channel.name == *wanted)
    });
    let watts = energy
        .filter(|_| seconds > 0.0)
        .and_then(|channel| joules(&channel.unit, channel.value))
        .map(|joules| joules / seconds);
    GpuReading { mhz, watts }
}

#[repr(C)]
struct IOReportSubscription(c_void);

cf_type!(
    unsafe impl IOReportSubscription {}
);

// IOReport is a private library, so its calls are declared here as it exports them.
#[link(name = "IOReport", kind = "dylib")]
unsafe extern "C" {
    fn IOReportCopyChannelsInGroup(
        group: &CFString,
        subgroup: Option<&CFString>,
        a: u64,
        b: u64,
        c: u64,
    ) -> Option<NonNull<CFMutableDictionary>>;
    fn IOReportMergeChannels(
        into: &CFMutableDictionary,
        from: &CFMutableDictionary,
        nil: *const c_void,
    );
    fn IOReportCreateSubscription(
        nil: *const c_void,
        channels: &CFMutableDictionary,
        subscribed: *mut *mut CFMutableDictionary,
        a: u64,
        b: *const c_void,
    ) -> Option<NonNull<IOReportSubscription>>;
    fn IOReportCreateSamples(
        subscription: &IOReportSubscription,
        channels: &CFMutableDictionary,
        nil: *const c_void,
    ) -> Option<NonNull<CFDictionary>>;
    fn IOReportCreateSamplesDelta(
        before: &CFDictionary,
        after: &CFDictionary,
        nil: *const c_void,
    ) -> Option<NonNull<CFDictionary>>;
    fn IOReportChannelGetGroup(channel: &CFDictionary) -> Option<NonNull<CFString>>;
    fn IOReportChannelGetSubGroup(channel: &CFDictionary) -> Option<NonNull<CFString>>;
    fn IOReportChannelGetChannelName(channel: &CFDictionary) -> Option<NonNull<CFString>>;
    fn IOReportChannelGetUnitLabel(channel: &CFDictionary) -> Option<NonNull<CFString>>;
    fn IOReportSimpleGetIntegerValue(channel: &CFDictionary, index: *mut i32) -> i64;
    fn IOReportStateGetCount(channel: &CFDictionary) -> i32;
    fn IOReportStateGetNameForIndex(
        channel: &CFDictionary,
        index: i32,
    ) -> Option<NonNull<CFString>>;
    fn IOReportStateGetResidency(channel: &CFDictionary, index: i32) -> i64;
}

/// A string an IOReport "Get" call lends; empty when there is none.
fn borrowed(string: Option<NonNull<CFString>>) -> String {
    // SAFETY: a Get call returns a live string owned by the channel, which outlives this copy.
    string.map_or_else(String::new, |string| unsafe { string.as_ref() }.to_string())
}

fn channel_of(channel: &CFDictionary) -> Channel {
    // SAFETY: `channel` is a channel dictionary from an IOReport sample delta.
    unsafe {
        let count = IOReportStateGetCount(channel);
        let states = (0..count.max(0))
            .map(|index| {
                (
                    borrowed(IOReportStateGetNameForIndex(channel, index)),
                    IOReportStateGetResidency(channel, index),
                )
            })
            .collect();
        Channel {
            group: borrowed(IOReportChannelGetGroup(channel)),
            subgroup: borrowed(IOReportChannelGetSubGroup(channel)),
            name: borrowed(IOReportChannelGetChannelName(channel)),
            unit: borrowed(IOReportChannelGetUnitLabel(channel)),
            value: if count > 0 {
                0
            } else {
                IOReportSimpleGetIntegerValue(channel, ptr::null_mut())
            },
            states,
        }
    }
}

fn channels_in(delta: &CFDictionary) -> Vec<Channel> {
    // SAFETY: a sample dictionary is keyed by strings with CF values.
    let delta = unsafe { delta.cast_unchecked::<CFString, CFType>() };
    let Some(list) = delta
        .get(&CFString::from_static_str("IOReportChannels"))
        .and_then(|list| list.downcast::<CFArray>().ok())
    else {
        return Vec::new();
    };
    // SAFETY: the channel list holds CF objects, each type-checked by `downcast`.
    let list = unsafe { list.cast_unchecked::<CFType>() };
    list.iter()
        .filter_map(|channel| channel.downcast::<CFDictionary>().ok())
        .map(|channel| channel_of(&channel))
        .collect()
}

fn copy_group(group: &str, subgroup: Option<&str>) -> Option<CFRetained<CFMutableDictionary>> {
    let group = CFString::from_str(group);
    let subgroup = subgroup.map(CFString::from_str);
    // SAFETY: a Copy call returns a +1 reference or null.
    unsafe {
        IOReportCopyChannelsInGroup(&group, subgroup.as_deref(), 0, 0, 0)
            .map(|channels| CFRetained::from_raw(channels))
    }
}

fn read_table() -> Vec<u32> {
    Entry::named(c"pmgr")
        .and_then(|pmgr| pmgr.property(GPU_TABLE))
        .and_then(|table| table.downcast::<CFData>().ok())
        .map_or_else(Vec::new, |table| table_frequencies(&table.to_vec()))
}

/// The number of GPU cores the accelerator reports.
pub fn gpu_cores() -> Option<u32> {
    let cores = Entry::of_class(c"AGXAccelerator")?.property("gpu-core-count")?;
    let cores = cores.downcast::<CFNumber>().ok()?.as_i64()?;
    u32::try_from(cores).ok()
}

/// Samples the GPU's IOReport channels; each reading covers the time since the one before.
pub struct GpuReader {
    subscription: CFRetained<IOReportSubscription>,
    channels: CFRetained<CFMutableDictionary>,
    previous: Option<(CFRetained<CFDictionary>, f64)>,
    table_hz: Vec<u32>,
}

// SAFETY: the subscription and samples are only used through `&mut self`, so one thread at a time;
// CF retain and release are thread-safe.
unsafe impl Send for GpuReader {}

impl GpuReader {
    pub fn new() -> Option<Self> {
        let channels = copy_group(PERFORMANCE_GROUP, Some(PERFORMANCE_SUBGROUP))?;
        if let Some(energy) = copy_group(ENERGY_GROUP, None) {
            // SAFETY: both are live channel dictionaries.
            unsafe { IOReportMergeChannels(&channels, &energy, ptr::null()) };
        }
        let mut subscribed: *mut CFMutableDictionary = ptr::null_mut();
        // SAFETY: `channels` is live, and `subscribed` receives a +1 dictionary or stays null.
        let subscription = unsafe {
            IOReportCreateSubscription(ptr::null(), &channels, &mut subscribed, 0, ptr::null())
        };
        // SAFETY: a Create call hands over a +1 reference.
        let subscribed = NonNull::new(subscribed).map(|raw| unsafe { CFRetained::from_raw(raw) });
        // SAFETY: as above.
        let subscription = subscription.map(|raw| unsafe { CFRetained::from_raw(raw) })?;
        Some(Self {
            subscription,
            channels: subscribed?,
            previous: None,
            table_hz: read_table(),
        })
    }

    /// The clock and power since the last reading; the first reading has nothing to compare with.
    pub fn read(&mut self, at_ms: f64) -> GpuReading {
        // SAFETY: the subscription and its channels are live; a Create call returns +1 or null.
        let Some(sample) = (unsafe {
            IOReportCreateSamples(&self.subscription, &self.channels, ptr::null())
                .map(|raw| CFRetained::from_raw(raw))
        }) else {
            return GpuReading::default();
        };
        let reading = self
            .previous
            .as_ref()
            .map_or_else(GpuReading::default, |(before, then)| {
                // SAFETY: both samples come from this subscription; a Create call returns +1 or null.
                let delta = unsafe {
                    IOReportCreateSamplesDelta(before, &sample, ptr::null())
                        .map(|raw| CFRetained::from_raw(raw))
                };
                delta.map_or_else(GpuReading::default, |delta| {
                    gpu_reading(
                        &channels_in(&delta),
                        &self.table_hz,
                        (at_ms - then) / 1000.0,
                    )
                })
            });
        self.previous = Some((sample, at_ms));
        reading
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn states(list: &[(&str, i64)]) -> Vec<(String, i64)> {
        list.iter()
            .map(|(name, ticks)| (name.to_string(), *ticks))
            .collect()
    }

    fn table(pairs: &[(u32, u32)]) -> Vec<u8> {
        pairs
            .iter()
            .flat_map(|(hz, mv)| [hz.to_ne_bytes(), mv.to_ne_bytes()])
            .flatten()
            .collect()
    }

    #[test]
    fn a_voltage_table_lists_its_frequencies_in_order() {
        let bytes = table(&[(0, 125), (338_000_000, 620), (618_000_000, 670)]);
        assert_eq!(table_frequencies(&bytes), [0, 338_000_000, 618_000_000]);
        assert_eq!(table_frequencies(&bytes[..12]), [0]);
    }

    #[test]
    fn the_clock_weights_each_p_state_by_its_residency_and_skips_off_and_idle() {
        let hz = [0, 400_000_000, 800_000_000, 1_200_000_000];
        let busy = states(&[("OFF", 900), ("IDLE", 50), ("P1", 1), ("P2", 0), ("P3", 3)]);
        assert_eq!(busy_mhz(&busy, &hz), Some(1000.0));
        assert_eq!(busy_mhz(&states(&[("OFF", 10), ("P1", 0)]), &hz), None);
    }

    #[test]
    fn a_table_without_an_off_entry_starts_at_p1() {
        let hz = [400_000_000, 800_000_000];
        let busy = states(&[("OFF", 5), ("P1", 1), ("P2", 1)]);
        assert_eq!(busy_mhz(&busy, &hz), Some(600.0));
    }

    #[test]
    fn energy_reads_in_its_channels_unit() {
        assert_eq!(joules("mJ", 2500), Some(2.5));
        assert_eq!(joules("uJ", 2_500_000), Some(2.5));
        assert_eq!(joules("nJ", 2_500_000_000), Some(2.5));
        assert_eq!(joules("furlongs", 1), None);
    }

    fn channel(group: &str, subgroup: &str, name: &str, unit: &str, value: i64) -> Channel {
        Channel {
            group: group.into(),
            subgroup: subgroup.into(),
            name: name.into(),
            unit: unit.into(),
            value,
            states: Vec::new(),
        }
    }

    #[test]
    fn a_reading_takes_the_gpu_states_and_the_gpu_energy_channel() {
        let mut performance = channel("GPU Stats", "GPU Performance States", "GPUPH", "", 0);
        performance.states = states(&[("OFF", 1), ("P1", 1)]);
        let channels = [
            performance,
            channel("Energy Model", "", "GPU SRAM", "mJ", 999),
            channel("Energy Model", "", "GPU Energy", "nJ", 4_000_000_000),
            channel("Energy Model", "", "CPU Energy", "mJ", 7000),
        ];
        let reading = gpu_reading(&channels, &[0, 1_400_000_000], 0.5);
        assert_eq!(reading.mhz, Some(1400.0));
        assert_eq!(reading.watts, Some(8.0));
    }

    #[test]
    fn without_a_gpu_energy_channel_the_plain_gpu_channel_counts() {
        let channels = [channel("Energy Model", "", "GPU", "mJ", 1000)];
        assert_eq!(gpu_reading(&channels, &[], 2.0).watts, Some(0.5));
        assert_eq!(gpu_reading(&[], &[], 2.0), GpuReading::default());
        assert_eq!(gpu_reading(&channels, &[], 0.0).watts, None);
    }

    #[test]
    fn a_second_reading_has_the_gpus_power_on_apple_silicon() {
        if !cfg!(target_arch = "aarch64") {
            return;
        }
        let mut reader = GpuReader::new().expect("IOReport's GPU channels");
        assert_eq!(reader.read(0.0), GpuReading::default());
        std::thread::sleep(std::time::Duration::from_millis(50));
        let reading = reader.read(50.0);
        assert!(reading.watts.is_some_and(|watts| watts >= 0.0));
        assert!(reading.mhz.is_none_or(|mhz| mhz > 0.0));
        assert!(gpu_cores().is_some_and(|cores| cores > 0));
    }
}
