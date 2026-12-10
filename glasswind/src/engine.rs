//! Regel-Schleife: liest Sensoren, wertet Kurven aus und setzt die Lüfter.
//! Läuft in einem eigenen Thread, damit die Steuerung auch bei
//! minimiertem Fenster weiterarbeitet.

use crate::config::{self, Config, ControlConfig, ControlMode};
use crate::curve::{CurveRuntime, Evaluator};
use crate::hw::{Hardware, Snapshot};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub const HISTORY_LEN: usize = 150;

#[derive(Clone, Debug, Default)]
pub struct ControlOutput {
    /// Tatsächlich gesetzter Wert in %.
    pub percent: f32,
    /// Zielwert vor Glättung in %.
    pub target: f32,
    pub error: Option<String>,
}

pub struct Shared {
    pub config: Config,
    pub snapshot: Snapshot,
    pub outputs: HashMap<String, ControlOutput>,
    pub curve_values: HashMap<u32, f32>,
    pub history: HashMap<String, VecDeque<f32>>,
    pub backend: String,
    /// Adresse der Datenquelle (LibreHardwareMonitor).
    pub address: Option<String>,
    /// Verbindungsproblem der Datenquelle.
    pub hw_status: Option<String>,
    pub demo: bool,
    pub config_path: PathBuf,
    pub dirty: bool,
    pub save_error: Option<String>,
}

impl Shared {
    pub fn history(&self, id: &str) -> Option<&VecDeque<f32>> {
        self.history.get(id)
    }

    pub fn temps_map(&self) -> HashMap<String, f32> {
        self.snapshot
            .temps
            .iter()
            .map(|t| (t.id.clone(), t.value))
            .collect()
    }
}

/// Berechnet den Zielwert eines Ausgangs (ohne Glättung).
pub fn target_percent(ctl: &ControlConfig, curve_value: Option<f32>, boost: bool) -> Option<f32> {
    if boost {
        return Some(100.0);
    }
    let raw = match ctl.mode {
        ControlMode::Manual => ctl.manual,
        ControlMode::Curve => curve_value? + ctl.offset,
    }
    .clamp(0.0, 100.0);
    if ctl.off_below > 0.0 && raw < ctl.off_below {
        return Some(0.0);
    }
    Some(raw.max(ctl.min_percent).min(100.0))
}

/// Begrenzt die Änderungsgeschwindigkeit (in %/s; 0 = sofort).
pub fn smooth(current: f32, target: f32, step_up: f32, step_down: f32, dt: f32) -> f32 {
    if target > current {
        if step_up <= 0.0 {
            target
        } else {
            (current + step_up * dt).min(target)
        }
    } else if step_down <= 0.0 {
        target
    } else {
        (current - step_down * dt).max(target)
    }
}

fn push_history(history: &mut HashMap<String, VecDeque<f32>>, id: &str, value: f32) {
    let h = history.entry(id.to_string()).or_default();
    if h.len() >= HISTORY_LEN {
        h.pop_front();
    }
    h.push_back(value);
}

/// Sperrt den gemeinsamen Zustand. Ein Absturz in der Oberfläche darf die
/// Regelschleife nicht mitreißen – sonst würden die Lüfter nicht freigegeben.
pub fn lock(m: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub struct Engine {
    pub shared: Arc<Mutex<Shared>>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl Engine {
    /// Erste Messung, Konfiguration laden und Regel-Thread starten.
    pub fn start(mut hw: Box<dyn Hardware>, repaint: Option<eframe::egui::Context>) -> Self {
        let demo = hw.is_demo();
        let snapshot = hw.read(0.0);
        let config_path = config::config_path(demo);
        let mut cfg = config::load(&config_path);
        cfg.reconcile(&snapshot, demo);
        // Boost und Pause gelten nur für die laufende Sitzung.
        cfg.settings.boost = false;
        cfg.settings.paused = false;

        let shared = Arc::new(Mutex::new(Shared {
            config: cfg,
            snapshot,
            outputs: HashMap::new(),
            curve_values: HashMap::new(),
            history: HashMap::new(),
            backend: hw.name(),
            address: hw.address(),
            hw_status: hw.status(),
            demo,
            config_path,
            dirty: true,
            save_error: None,
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let handle = {
            let shared = shared.clone();
            let stop = stop.clone();
            std::thread::Builder::new()
                .name("glasswind-engine".into())
                .spawn(move || run(hw, &shared, &stop, repaint))
                .expect("Regel-Thread konnte nicht gestartet werden")
        };
        Self {
            shared,
            stop,
            handle: Some(handle),
        }
    }

    pub fn stop_flag(&self) -> Arc<AtomicBool> {
        self.stop.clone()
    }

    /// Stoppt die Schleife, gibt alle Lüfter frei und speichert.
    pub fn shutdown(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn run(
    mut hw: Box<dyn Hardware>,
    shared: &Mutex<Shared>,
    stop: &AtomicBool,
    repaint: Option<eframe::egui::Context>,
) {
    let mut runtime = CurveRuntime::default();
    let mut current: HashMap<String, f32> = HashMap::new();
    let mut released: HashMap<String, bool> = HashMap::new();
    let mut last = Instant::now();
    let mut last_save = Instant::now();

    while !stop.load(Ordering::SeqCst) {
        let dt = last.elapsed().as_secs_f32();
        last = Instant::now();
        let snapshot = hw.read(dt);
        let mut cfg = lock(shared).config.clone();
        // Neue Hardware (z. B. LibreHardwareMonitor später gestartet) übernehmen.
        let unknown = snapshot
            .controls
            .iter()
            .any(|c| cfg.control(&c.id).is_none());
        if unknown || (cfg.curves.is_empty() && !snapshot.temps.is_empty()) {
            let mut s = lock(shared);
            let demo = s.demo;
            s.config.reconcile(&snapshot, demo);
            s.dirty = true;
            cfg = s.config.clone();
        }
        let temps: HashMap<String, f32> = snapshot
            .temps
            .iter()
            .map(|t| (t.id.clone(), t.value))
            .collect();

        runtime.retain(&cfg.curves);
        let evaluator = Evaluator {
            curves: &cfg.curves,
            temps: &temps,
        };
        let curve_values: HashMap<u32, f32> = cfg
            .curves
            .iter()
            .filter_map(|c| Some((c.id, evaluator.eval(c.id, &mut runtime)?)))
            .collect();

        let mut outputs = HashMap::new();
        for info in &snapshot.controls {
            let Some(ctl) = cfg.control(&info.id) else {
                continue;
            };
            let curve_value = ctl.curve.and_then(|id| curve_values.get(&id).copied());
            let active = ctl.enabled && !cfg.settings.paused;
            let target = if active {
                target_percent(ctl, curve_value, cfg.settings.boost)
            } else {
                None
            };

            let mut out = ControlOutput {
                percent: info.percent,
                target: target.unwrap_or(info.percent),
                error: None,
            };
            match target {
                Some(target) => {
                    let cur = current.entry(info.id.clone()).or_insert(info.percent);
                    // Boost soll sofort wirken.
                    let (up, down) = if cfg.settings.boost {
                        (0.0, 0.0)
                    } else {
                        (ctl.step_up, ctl.step_down)
                    };
                    *cur = smooth(*cur, target, up, down, dt);
                    out.percent = *cur;
                    released.insert(info.id.clone(), false);
                    if let Err(e) = hw.set_percent(&info.id, *cur) {
                        out.error = Some(e);
                    }
                }
                None => {
                    current.remove(&info.id);
                    if ctl.enabled && !cfg.settings.paused && ctl.mode == ControlMode::Curve {
                        out.error = Some("Keine Kurve oder Sensor fehlt – BIOS regelt".into());
                    }
                    if !released.get(&info.id).copied().unwrap_or(false) {
                        if let Err(e) = hw.release(&info.id) {
                            out.error = Some(e);
                        }
                        released.insert(info.id.clone(), true);
                    }
                }
            }
            outputs.insert(info.id.clone(), out);
        }

        let interval = {
            let mut s = lock(shared);
            for t in &snapshot.temps {
                push_history(&mut s.history, &t.id, t.value);
            }
            for f in &snapshot.fans {
                push_history(&mut s.history, &f.id, f.rpm);
            }
            for (id, o) in &outputs {
                push_history(&mut s.history, &format!("ctl:{id}"), o.percent);
            }
            s.snapshot = snapshot;
            s.hw_status = hw.status();
            s.outputs = outputs;
            s.curve_values = curve_values;
            if s.dirty && last_save.elapsed() > Duration::from_secs(2) {
                s.save_error = config::save(&s.config_path, &s.config)
                    .err()
                    .map(|e| e.to_string());
                s.dirty = false;
                last_save = Instant::now();
            }
            Duration::from_millis(s.config.settings.interval_ms.clamp(250, 5000))
        };
        if let Some(ctx) = &repaint {
            ctx.request_repaint();
        }

        // In kleinen Schritten schlafen, damit Beenden schnell reagiert.
        let until = last + interval;
        while Instant::now() < until && !stop.load(Ordering::SeqCst) {
            std::thread::sleep(
                Duration::from_millis(25).min(until.saturating_duration_since(Instant::now())),
            );
        }
    }

    hw.release_all();
    let s = lock(shared);
    let _ = config::save(&s.config_path, &s.config);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_respects_limits() {
        let ctl = ControlConfig {
            mode: ControlMode::Curve,
            min_percent: 25.0,
            off_below: 0.0,
            offset: 5.0,
            ..ControlConfig::default()
        };
        assert_eq!(target_percent(&ctl, Some(10.0), false), Some(25.0));
        assert_eq!(target_percent(&ctl, Some(50.0), false), Some(55.0));
        assert_eq!(target_percent(&ctl, Some(99.0), false), Some(100.0));
        assert_eq!(target_percent(&ctl, None, false), None);
        assert_eq!(target_percent(&ctl, None, true), Some(100.0));

        let zero_rpm = ControlConfig {
            off_below: 30.0,
            offset: 0.0,
            ..ctl
        };
        assert_eq!(target_percent(&zero_rpm, Some(20.0), false), Some(0.0));
        assert_eq!(target_percent(&zero_rpm, Some(40.0), false), Some(40.0));
    }

    #[test]
    fn smoothing_limits_rate() {
        assert_eq!(smooth(20.0, 80.0, 10.0, 5.0, 1.0), 30.0);
        assert_eq!(smooth(80.0, 20.0, 10.0, 5.0, 2.0), 70.0);
        assert_eq!(smooth(20.0, 80.0, 0.0, 0.0, 1.0), 80.0);
        assert_eq!(smooth(79.0, 80.0, 10.0, 5.0, 1.0), 80.0);
    }
}
