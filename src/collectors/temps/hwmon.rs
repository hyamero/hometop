//! What Linux's hwmon chips in `/sys/class/hwmon` say, kept apart from the reader so the Mac
//! test run checks it too.

use std::path::Path;

use super::temps_from_values;
use crate::state::Temps;

/// One hwmon chip: its driver's name, its temperatures as (label, °C), and its fans' RPM.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HwmonChip {
    pub name: String,
    pub temps: Vec<(String, f64)>,
    pub fans: Vec<f64>,
}

/// The numbers N of a chip's `<prefix>N_input` files, in order.
fn inputs(files: &[String], prefix: &str) -> Vec<u32> {
    let mut numbers: Vec<u32> = files
        .iter()
        .filter_map(|file| {
            file.strip_prefix(prefix)?
                .strip_suffix("_input")?
                .parse()
                .ok()
        })
        .collect();
    numbers.sort_unstable();
    numbers
}

/// The chips a figure is read from; reading others' temperatures can be slow, and drivetemp's
/// asks each disk over SATA, which can wake a sleeping one.
const TEMP_CHIPS: &[&str] = &["coretemp", "k10temp", "zenpower", "cpu_thermal", "nvme"];

fn read_chip(dir: &Path, sensors: Sensors) -> HwmonChip {
    let text = |file: &str| {
        std::fs::read_to_string(dir.join(file))
            .ok()
            .map(|text| text.trim().to_string())
    };
    let number = |file: &str| text(file)?.parse::<f64>().ok();
    let files: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect();
    let name = text("name").unwrap_or_default();
    let wanted = |kind: Sensors| sensors == kind;
    let temps = match wanted(Sensors::Temps) && TEMP_CHIPS.contains(&name.as_str()) {
        true => inputs(&files, "temp"),
        false => vec![],
    };
    let fans = match wanted(Sensors::Fans) {
        true => inputs(&files, "fan"),
        false => vec![],
    };
    HwmonChip {
        name,
        temps: temps
            .into_iter()
            .filter_map(|n| {
                let millidegrees = number(&format!("temp{n}_input"))?;
                let label = text(&format!("temp{n}_label")).unwrap_or_else(|| format!("temp{n}"));
                Some((label, millidegrees / 1000.0))
            })
            .collect(),
        fans: fans
            .into_iter()
            .filter_map(|n| number(&format!("fan{n}_input")))
            .collect(),
    }
}

/// Which of a chip's sensors to read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sensors {
    Temps,
    Fans,
}

/// Every chip under `/sys/class/hwmon`, in name order.
pub fn read_hwmon(dir: &Path, sensors: Sensors) -> Vec<HwmonChip> {
    let mut chips: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .collect();
    chips.sort();
    chips.iter().map(|chip| read_chip(chip, sensors)).collect()
}

fn labelled(chip: &HwmonChip, keep: impl Fn(&str) -> bool) -> Vec<f64> {
    chip.temps
        .iter()
        .filter(|(label, _)| keep(label))
        .map(|(_, value)| *value)
        .collect()
}

/// The first non-empty set of readings in `choices`.
fn first_of(choices: [Vec<f64>; 2]) -> Vec<f64> {
    choices
        .into_iter()
        .find(|values| !values.is_empty())
        .unwrap_or_default()
}

/// The CPU readings a chip gives: Intel's per-core sensors, else its package; AMD's per-CCD
/// sensors, else its control temperature; an arm board's one SoC sensor.
fn cpu_readings(chip: &HwmonChip) -> Vec<f64> {
    match chip.name.as_str() {
        "coretemp" => first_of([
            labelled(chip, |label| label.starts_with("Core ")),
            labelled(chip, |label| label.starts_with("Package id")),
        ]),
        "k10temp" | "zenpower" => first_of([
            labelled(chip, |label| label.starts_with("Tccd")),
            labelled(chip, |label| label == "Tctl" || label == "Tdie"),
        ]),
        "cpu_thermal" => labelled(chip, |_| true),
        _ => vec![],
    }
}

/// An NVMe drive's overall reading, else its first sensor.
fn ssd_readings(chip: &HwmonChip) -> Vec<f64> {
    if chip.name != "nvme" {
        return vec![];
    }
    first_of([
        labelled(chip, |label| label == "Composite"),
        chip.temps
            .first()
            .map(|(_, value)| *value)
            .into_iter()
            .collect(),
    ])
}

pub fn temps_from_chips(chips: &[HwmonChip], battery: Option<f64>) -> Temps {
    let cpu: Vec<f64> = chips.iter().flat_map(cpu_readings).collect();
    let ssd: Vec<f64> = chips.iter().flat_map(ssd_readings).collect();
    let battery: Vec<f64> = battery.into_iter().collect();
    temps_from_values(&cpu, &ssd, &battery)
}

pub fn fans_from_chips(chips: &[HwmonChip]) -> Vec<f64> {
    chips
        .iter()
        .flat_map(|chip| chip.fans.iter().copied())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{CpuTemps, Temps};

    fn chip(name: &str, temps: &[(&str, f64)]) -> HwmonChip {
        HwmonChip {
            name: name.into(),
            temps: temps
                .iter()
                .map(|(label, value)| (label.to_string(), *value))
                .collect(),
            fans: vec![],
        }
    }

    #[test]
    fn coretemp_cores_give_mean_and_max_and_nvme_gives_the_ssd() {
        let chips = [
            chip(
                "coretemp",
                &[("Package id 0", 70.0), ("Core 0", 50.0), ("Core 1", 60.0)],
            ),
            chip("nvme", &[("Composite", 41.9), ("Sensor 1", 39.0)]),
        ];
        assert_eq!(
            temps_from_chips(&chips, Some(31.2)),
            Temps {
                cpu: Some(CpuTemps {
                    mean: 55.0,
                    max: 60.0
                }),
                ssd: Some(41.9),
                battery: Some(31.2)
            }
        );
    }

    #[test]
    fn k10temp_prefers_ccd_readings_over_tctl() {
        let ccds = [chip(
            "k10temp",
            &[("Tctl", 80.0), ("Tccd1", 60.0), ("Tccd2", 64.0)],
        )];
        assert_eq!(
            temps_from_chips(&ccds, None).cpu,
            Some(CpuTemps {
                mean: 62.0,
                max: 64.0
            })
        );
        let tctl = [chip("k10temp", &[("Tctl", 80.0)])];
        assert_eq!(
            temps_from_chips(&tctl, None).cpu,
            Some(CpuTemps {
                mean: 80.0,
                max: 80.0
            })
        );
    }

    #[test]
    fn a_package_reading_stands_in_when_there_are_no_cores() {
        let chips = [chip("coretemp", &[("Package id 0", 70.0)])];
        assert_eq!(
            temps_from_chips(&chips, None).cpu,
            Some(CpuTemps {
                mean: 70.0,
                max: 70.0
            })
        );
    }

    #[test]
    fn arm_boards_report_the_cpu_on_cpu_thermal() {
        let chips = [chip("cpu_thermal", &[("temp1", 48.3)])];
        assert_eq!(
            temps_from_chips(&chips, None).cpu,
            Some(CpuTemps {
                mean: 48.3,
                max: 48.3
            })
        );
    }

    #[test]
    fn no_known_chip_means_no_figures_and_implausible_values_drop() {
        let none = Temps {
            cpu: None,
            ssd: None,
            battery: None,
        };
        assert_eq!(
            temps_from_chips(&[chip("acpitz", &[("temp1", 45.0)])], None),
            none
        );
        let bad = [chip("coretemp", &[("Core 0", 0.0), ("Core 1", 200.0)])];
        assert_eq!(temps_from_chips(&bad, None), none);
    }

    #[test]
    fn fans_are_listed_in_order() {
        let chips = [HwmonChip {
            name: "thinkpad".into(),
            temps: vec![],
            fans: vec![2400.0, 0.0],
        }];
        assert_eq!(fans_from_chips(&chips), [2400.0, 0.0]);
    }

    #[test]
    fn hwmon_reads_from_a_sysfs_tree() {
        let dir = crate::core::test_dir("hwmon");
        let chip_dir = dir.join("hwmon0");
        std::fs::create_dir_all(&chip_dir).unwrap();
        for (file, text) in [
            ("name", "coretemp\n"),
            ("temp1_label", "Core 0\n"),
            ("temp1_input", "51000\n"),
            ("temp2_input", "45500\n"),
            ("temp10_input", "47000\n"),
            ("fan2_input", "1800\n"),
            ("fan1_input", "2400\n"),
        ] {
            std::fs::write(chip_dir.join(file), text).unwrap();
        }
        assert_eq!(
            read_hwmon(&dir, Sensors::Temps),
            [HwmonChip {
                name: "coretemp".into(),
                temps: vec![
                    ("Core 0".into(), 51.0),
                    ("temp2".into(), 45.5),
                    ("temp10".into(), 47.0)
                ],
                fans: vec![],
            }]
        );
        assert_eq!(read_hwmon(&dir, Sensors::Fans)[0].fans, [2400.0, 1800.0]);
        assert!(read_hwmon(&dir, Sensors::Fans)[0].temps.is_empty());
    }
}

#[cfg(test)]
mod unused_chips {
    use super::*;

    #[test]
    fn chips_no_figure_uses_are_not_asked_for_temperatures() {
        let dir = crate::core::test_dir("hwmon-unused");
        let chip_dir = dir.join("hwmon0");
        std::fs::create_dir_all(&chip_dir).unwrap();
        for (file, text) in [("name", "drivetemp\n"), ("temp1_input", "38000\n")] {
            std::fs::write(chip_dir.join(file), text).unwrap();
        }
        assert!(read_hwmon(&dir, Sensors::Temps)[0].temps.is_empty());
    }
}
