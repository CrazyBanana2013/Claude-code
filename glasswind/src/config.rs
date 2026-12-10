//! Einstellungen und Konfiguration (JSON im Benutzer-Konfigurationsordner).

use crate::curve::{Curve, CurveId, CurveKind, KindTag, MixFn};
use crate::hw::Snapshot;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ControlMode {
    Manual,
    Curve,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ControlConfig {
    /// ID des Hardware-Ausgangs.
    pub id: String,
    pub name: String,
    /// Aus = die Firmware (BIOS) regelt.
    pub enabled: bool,
    pub mode: ControlMode,
    pub manual: f32,
    pub curve: Option<CurveId>,
    /// Maximale Änderung in %/s (0 = sofort).
    pub step_up: f32,
    pub step_down: f32,
    /// Untergrenze, solange der Lüfter läuft.
    pub min_percent: f32,
    /// Darunter wird der Lüfter ganz abgeschaltet (0 = nie).
    pub off_below: f32,
    /// Wird auf den Kurvenwert addiert.
    pub offset: f32,
}

impl Default for ControlConfig {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            enabled: false,
            mode: ControlMode::Curve,
            manual: 50.0,
            curve: None,
            step_up: 8.0,
            step_down: 4.0,
            min_percent: 20.0,
            off_below: 0.0,
            offset: 0.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub dark: bool,
    pub animations: bool,
    pub interval_ms: u64,
    /// Alle Lüfter vorübergehend auf 100 %.
    pub boost: bool,
    /// Steuerung pausiert: alles regelt wieder das BIOS.
    pub paused: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            dark: true,
            animations: true,
            interval_ms: 1000,
            boost: false,
            paused: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub version: u32,
    pub controls: Vec<ControlConfig>,
    pub curves: Vec<Curve>,
    pub settings: Settings,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: 1,
            controls: Vec::new(),
            curves: Vec::new(),
            settings: Settings::default(),
        }
    }
}

impl Config {
    pub fn next_curve_id(&self) -> CurveId {
        self.curves.iter().map(|c| c.id).max().unwrap_or(0) + 1
    }

    pub fn curve(&self, id: CurveId) -> Option<&Curve> {
        self.curves.iter().find(|c| c.id == id)
    }

    pub fn control(&self, id: &str) -> Option<&ControlConfig> {
        self.controls.iter().find(|c| c.id == id)
    }

    pub fn control_mut(&mut self, id: &str) -> Option<&mut ControlConfig> {
        self.controls.iter_mut().find(|c| c.id == id)
    }

    /// Entfernt eine Kurve samt aller Verweise darauf.
    pub fn remove_curve(&mut self, id: CurveId) {
        self.curves.retain(|c| c.id != id);
        for c in &mut self.curves {
            if let CurveKind::Mix { curves, .. } = &mut c.kind {
                curves.retain(|x| *x != id);
            }
        }
        for ctl in &mut self.controls {
            if ctl.curve == Some(id) {
                ctl.curve = None;
            }
        }
    }

    /// Ergänzt Einträge für neu gefundene Ausgänge und legt beim ersten Start
    /// sinnvolle Standardkurven an. Neue Ausgänge werden nur mit `enable_new`
    /// sofort gesteuert (Demo); echte Hardware bleibt zunächst beim BIOS.
    pub fn reconcile(&mut self, snap: &Snapshot, enable_new: bool) {
        if self.curves.is_empty() && !snap.temps.is_empty() {
            self.curves = default_curves(snap);
        }
        let first_curve = self.curves.first().map(|c| c.id);
        for info in &snap.controls {
            if self.control(&info.id).is_none() {
                self.controls.push(ControlConfig {
                    id: info.id.clone(),
                    name: info.label.clone(),
                    enabled: enable_new,
                    curve: pick_curve_for(&info.label, &self.curves).or(first_curve),
                    ..ControlConfig::default()
                });
            }
        }
    }
}

fn find_sensor(snap: &Snapshot, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|k| {
        snap.temps
            .iter()
            .find(|t| {
                let hay = format!("{} {} {}", t.id, t.label, t.chip).to_lowercase();
                hay.contains(k)
            })
            .map(|t| t.id.clone())
    })
}

fn default_curves(snap: &Snapshot) -> Vec<Curve> {
    let any = snap.temps.first().map(|t| t.id.clone()).unwrap_or_default();
    let cpu = find_sensor(snap, &["package", "tctl", "cpu", "coretemp", "k10temp"])
        .unwrap_or(any.clone());
    let gpu = find_sensor(snap, &["gpu", "amdgpu", "edge", "junction"]).unwrap_or(cpu.clone());
    vec![
        Curve {
            id: 1,
            name: "CPU-Kurve".into(),
            kind: CurveKind::default_for(KindTag::Graph, &cpu),
            hysteresis: 1.0,
        },
        Curve {
            id: 2,
            name: "GPU linear".into(),
            kind: CurveKind::default_for(KindTag::Linear, &gpu),
            hysteresis: 1.0,
        },
        Curve {
            id: 3,
            name: "Gehäuse (CPU + GPU)".into(),
            kind: CurveKind::Mix {
                curves: vec![1, 2],
                func: MixFn::Max,
            },
            hysteresis: 0.0,
        },
        Curve {
            id: 4,
            name: "Spielmodus".into(),
            kind: CurveKind::default_for(KindTag::Trigger, &gpu),
            hysteresis: 0.0,
        },
        Curve {
            id: 5,
            name: "Leise konstant".into(),
            kind: CurveKind::Flat { percent: 35.0 },
            hysteresis: 0.0,
        },
    ]
}

fn pick_curve_for(label: &str, curves: &[Curve]) -> Option<CurveId> {
    let l = label.to_lowercase();
    let want = if l.contains("gpu") || l.contains("grafik") {
        "gpu"
    } else if ["gehäuse", "case", "sys", "chassis", "front", "rear", "heck"]
        .iter()
        .any(|k| l.contains(k))
    {
        "gehäuse"
    } else {
        "cpu"
    };
    curves
        .iter()
        .find(|c| c.name.to_lowercase().contains(want))
        .map(|c| c.id)
}

pub fn config_dir() -> PathBuf {
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    let base = if cfg!(target_os = "windows") {
        env("APPDATA")
    } else if cfg!(target_os = "macos") {
        env("HOME").map(|h| h.join("Library/Application Support"))
    } else {
        env("XDG_CONFIG_HOME").or_else(|| env("HOME").map(|h| h.join(".config")))
    };
    base.unwrap_or_else(|| PathBuf::from(".")).join("glasswind")
}

pub fn config_path(demo: bool) -> PathBuf {
    config_dir().join(if demo {
        "config-demo.json"
    } else {
        "config.json"
    })
}

pub fn load(path: &Path) -> Config {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save(path: &Path, cfg: &Config) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let json = serde_json::to_string_pretty(cfg).map_err(std::io::Error::other)?;
    // Erst in eine temporäre Datei schreiben, damit nie eine halbe Datei entsteht.
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, json)?;
    std::fs::rename(tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hw::{Hardware, sim::Sim};

    #[test]
    fn reconcile_creates_controls_and_curves() {
        let snap = Sim::new().read(0.1);
        let mut cfg = Config::default();
        cfg.reconcile(&snap, true);
        assert_eq!(cfg.controls.len(), snap.controls.len());
        assert!(!cfg.curves.is_empty());
        let gpu = cfg.control("gpu_fan").unwrap();
        assert_eq!(cfg.curve(gpu.curve.unwrap()).unwrap().name, "GPU linear");
        // Ein zweiter Abgleich ändert nichts.
        let before = cfg.clone();
        cfg.reconcile(&snap, true);
        assert_eq!(before, cfg);
    }

    #[test]
    fn json_roundtrip_and_remove_curve() {
        let mut cfg = Config::default();
        cfg.reconcile(&Sim::new().read(0.1), false);
        let json = serde_json::to_string(&cfg).unwrap();
        let back: Config = serde_json::from_str(&json).unwrap();
        assert_eq!(back, cfg);

        cfg.remove_curve(1);
        assert!(cfg.curve(1).is_none());
        assert!(cfg.controls.iter().all(|c| c.curve != Some(1)));
        if let CurveKind::Mix { curves, .. } = &cfg.curve(3).unwrap().kind {
            assert_eq!(curves, &vec![2]);
        }
    }
}
