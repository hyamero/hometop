//! CPU, SSD and battery temperatures, from the OS's sensors.

use crate::core::num::js_max;
use crate::state::{CpuTemps, Temps};

#[cfg(any(target_os = "linux", test))]
pub(crate) mod hwmon;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::TempsReader;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::TempsReader;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::TempsReader;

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

/// The figures from each kind's readings in °C: readings outside (0, 130) are dropped, and each
/// figure is rounded to tenths before its plausibility check.
fn temps_from_values(cpu: &[f64], ssd: &[f64], battery: &[f64]) -> Temps {
    let valid = |values: &[f64]| -> Vec<f64> {
        values
            .iter()
            .copied()
            .filter(|value| *value > 0.0 && *value < 130.0)
            .collect()
    };
    let (cpu, ssd, battery) = (valid(cpu), valid(ssd), valid(battery));
    let figure = |value: Option<f64>| value.map(printed).and_then(plausible);
    Temps {
        cpu: figure(mean(&cpu))
            .zip(figure(max(&cpu)))
            .map(|(mean, max)| CpuTemps { mean, max }),
        ssd: figure(max(&ssd)),
        battery: figure(mean(&battery)),
    }
}
