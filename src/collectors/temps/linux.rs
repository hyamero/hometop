//! Linux temperatures, from hwmon and the battery's own sensor.

use std::path::Path;

use super::hwmon::{Sensors, read_hwmon, temps_from_chips};
use crate::collectors::system::linux_parse::{read_power_supplies, system_battery};
use crate::state::Temps;

const HWMON: &str = "/sys/class/hwmon";

fn battery_temp() -> Option<f64> {
    let supplies = read_power_supplies(Path::new("/sys/class/power_supply"));
    Some(system_battery(&supplies)?.temp? / 10.0)
}

pub struct TempsReader;

impl TempsReader {
    /// A reader when some chip gives a CPU or SSD figure; virtual machines often have none.
    pub fn new() -> Option<Self> {
        let temps = temps_from_chips(&read_hwmon(Path::new(HWMON), Sensors::Temps), None);
        (temps.cpu.is_some() || temps.ssd.is_some()).then_some(Self)
    }

    pub fn read(&mut self) -> Option<Temps> {
        Some(temps_from_chips(
            &read_hwmon(Path::new(HWMON), Sensors::Temps),
            battery_temp(),
        ))
    }
}
