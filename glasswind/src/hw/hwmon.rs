//! Linux-Backend über `/sys/class/hwmon`.
//!
//! Temperaturen: `tempN_input` (m°C), Drehzahlen: `fanN_input` (U/min),
//! Ausgänge: `pwmN` (0–255) mit `pwmN_enable` (1 = manuell).
//! Schreiben braucht root-Rechte; der ursprüngliche `pwmN_enable`-Wert wird
//! gemerkt und beim Freigeben bzw. Beenden wiederhergestellt.

use super::{ControlInfo, FanReading, Hardware, Snapshot, TempReading};
use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const HWMON_ROOT: &str = "/sys/class/hwmon";

struct Sensor {
    id: String,
    label: String,
    path: PathBuf,
}

struct Pwm {
    id: String,
    label: String,
    path: PathBuf,
    enable: Option<PathBuf>,
    paired_fan: Option<String>,
}

struct Chip {
    name: String,
    temps: Vec<Sensor>,
    fans: Vec<Sensor>,
    pwms: Vec<Pwm>,
}

pub struct Hwmon {
    chips: Vec<Chip>,
    /// PWM-ID → ursprünglicher Inhalt von `pwmN_enable`.
    taken: HashMap<String, Option<String>>,
}

fn read_trim(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok().map(|s| s.trim().to_string())
}

/// Liefert alle Indizes N, für die `<prefix>N<suffix>` existiert.
fn indices(files: &[String], prefix: &str, suffix: &str) -> Vec<u32> {
    let mut out: Vec<u32> = files
        .iter()
        .filter_map(|f| f.strip_prefix(prefix)?.strip_suffix(suffix)?.parse().ok())
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

fn describe_io(err: &io::Error) -> String {
    match err.kind() {
        io::ErrorKind::PermissionDenied => {
            "Keine Schreibrechte – Glasswind mit sudo starten".into()
        }
        _ => format!("Schreibfehler: {err}"),
    }
}

impl Hwmon {
    pub fn detect() -> Option<Self> {
        let mut dirs: Vec<PathBuf> = fs::read_dir(HWMON_ROOT)
            .ok()?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .collect();
        dirs.sort();

        let mut chips = Vec::new();
        let mut seen: HashMap<String, u32> = HashMap::new();
        for dir in dirs {
            let Some(chip) = Self::scan_chip(&dir, &mut seen) else {
                continue;
            };
            if !(chip.temps.is_empty() && chip.fans.is_empty() && chip.pwms.is_empty()) {
                chips.push(chip);
            }
        }
        if chips.is_empty() {
            return None;
        }
        Some(Self {
            chips,
            taken: HashMap::new(),
        })
    }

    fn scan_chip(dir: &Path, seen: &mut HashMap<String, u32>) -> Option<Chip> {
        // Ältere Treiber legen die Attribute unter `device/` ab.
        let base = if dir.join("name").exists() {
            dir.to_path_buf()
        } else {
            dir.join("device")
        };
        let name = read_trim(&base.join("name"))?;
        let count = seen.entry(name.clone()).or_insert(0);
        *count += 1;
        let key = if *count > 1 {
            format!("{name}#{count}")
        } else {
            name.clone()
        };

        let files: Vec<String> = fs::read_dir(&base)
            .ok()?
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .collect();
        let label = |kind: &str, n: u32, fallback: String| {
            read_trim(&base.join(format!("{kind}{n}_label")))
                .filter(|s| !s.is_empty())
                .unwrap_or(fallback)
        };

        let temps = indices(&files, "temp", "_input")
            .into_iter()
            .map(|n| Sensor {
                id: format!("{key}/temp{n}"),
                label: label("temp", n, format!("Temperatur {n}")),
                path: base.join(format!("temp{n}_input")),
            })
            .collect();
        let fan_idx = indices(&files, "fan", "_input");
        let fans = fan_idx
            .iter()
            .map(|n| Sensor {
                id: format!("{key}/fan{n}"),
                label: label("fan", *n, format!("Lüfter {n}")),
                path: base.join(format!("fan{n}_input")),
            })
            .collect();
        let pwms = indices(&files, "pwm", "")
            .into_iter()
            .map(|n| {
                let enable = base.join(format!("pwm{n}_enable"));
                Pwm {
                    id: format!("{key}/pwm{n}"),
                    label: format!("PWM {n}"),
                    path: base.join(format!("pwm{n}")),
                    enable: enable.exists().then_some(enable),
                    paired_fan: fan_idx.contains(&n).then(|| format!("{key}/fan{n}")),
                }
            })
            .collect();

        Some(Chip {
            name: key,
            temps,
            fans,
            pwms,
        })
    }

    fn pwm(&self, id: &str) -> Option<&Pwm> {
        self.chips
            .iter()
            .flat_map(|c| c.pwms.iter())
            .find(|p| p.id == id)
    }
}

impl Hardware for Hwmon {
    fn name(&self) -> String {
        "Linux hwmon".into()
    }

    fn is_demo(&self) -> bool {
        false
    }

    fn read(&mut self, _dt: f32) -> Snapshot {
        let mut snap = Snapshot::default();
        for chip in &self.chips {
            for s in &chip.temps {
                if let Some(v) = read_trim(&s.path).and_then(|v| v.parse::<f32>().ok()) {
                    snap.temps.push(TempReading {
                        id: s.id.clone(),
                        label: s.label.clone(),
                        chip: chip.name.clone(),
                        value: v / 1000.0,
                    });
                }
            }
            for s in &chip.fans {
                if let Some(v) = read_trim(&s.path).and_then(|v| v.parse::<f32>().ok()) {
                    snap.fans.push(FanReading {
                        id: s.id.clone(),
                        label: s.label.clone(),
                        chip: chip.name.clone(),
                        rpm: v,
                    });
                }
            }
            for p in &chip.pwms {
                let raw = read_trim(&p.path)
                    .and_then(|v| v.parse::<f32>().ok())
                    .unwrap_or(0.0);
                let label = p
                    .paired_fan
                    .as_ref()
                    .and_then(|f| chip.fans.iter().find(|s| &s.id == f))
                    .map_or_else(|| p.label.clone(), |s| s.label.clone());
                snap.controls.push(ControlInfo {
                    id: p.id.clone(),
                    label,
                    chip: chip.name.clone(),
                    paired_fan: p.paired_fan.clone(),
                    percent: raw / 255.0 * 100.0,
                });
            }
        }
        snap
    }

    fn set_percent(&mut self, id: &str, percent: f32) -> Result<(), String> {
        let pwm = self
            .pwm(id)
            .ok_or_else(|| "Ausgang nicht gefunden".to_string())?;
        let (path, enable) = (pwm.path.clone(), pwm.enable.clone());
        if let Some(enable) = &enable {
            let current = read_trim(enable);
            if !self.taken.contains_key(id) {
                self.taken.insert(id.to_string(), current.clone());
            }
            // Manche Treiber springen selbstständig zurück – daher jedes Mal prüfen.
            if current.as_deref() != Some("1") {
                fs::write(enable, "1").map_err(|e| describe_io(&e))?;
            }
        } else {
            self.taken.entry(id.to_string()).or_insert(None);
        }
        let value = (percent.clamp(0.0, 100.0) / 100.0 * 255.0).round() as u8;
        fs::write(&path, value.to_string()).map_err(|e| describe_io(&e))
    }

    fn release(&mut self, id: &str) -> Result<(), String> {
        let Some(original) = self.taken.remove(id) else {
            return Ok(());
        };
        let Some(enable) = self.pwm(id).and_then(|p| p.enable.clone()) else {
            return Ok(());
        };
        // Ohne gemerkten Wert ist 2 (automatisch) bei den meisten Treibern richtig.
        let value = original.filter(|v| v != "1").unwrap_or_else(|| "2".into());
        fs::write(enable, value).map_err(|e| describe_io(&e))
    }

    fn release_all(&mut self) {
        let ids: Vec<String> = self.taken.keys().cloned().collect();
        for id in ids {
            let _ = self.release(&id);
        }
    }
}

impl Drop for Hwmon {
    fn drop(&mut self) {
        self.release_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_indices() {
        let files: Vec<String> = [
            "pwm1",
            "pwm1_enable",
            "pwm2",
            "fan1_input",
            "fan3_input",
            "temp1_label",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(indices(&files, "pwm", ""), vec![1, 2]);
        assert_eq!(indices(&files, "fan", "_input"), vec![1, 3]);
        assert!(indices(&files, "temp", "_input").is_empty());
    }
}
