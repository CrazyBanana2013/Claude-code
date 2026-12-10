//! Demo-Hardware: ein kleines thermisches Modell eines PCs.
//! Läuft überall und reagiert auf die gesetzten Lüfterwerte.

use super::{ControlInfo, FanReading, Hardware, Snapshot, TempReading};

struct SimFan {
    id: &'static str,
    label: &'static str,
    max_rpm: f32,
    /// Unterhalb dieses PWM-Werts (%) bleibt der Lüfter stehen.
    stop_below: f32,
    controllable: bool,
    percent: f32,
    taken: bool,
    rpm: f32,
}

pub struct Sim {
    time: f64,
    rng: u64,
    burst: f32,
    /// CPU Package, CPU Kerne, GPU, Mainboard, NVMe.
    temps: [f32; 5],
    fans: Vec<SimFan>,
}

const TEMP_INFO: [(&str, &str, &str); 5] = [
    ("cpu", "CPU Package", "Prozessor"),
    ("cpu_cores", "CPU Kerne (max.)", "Prozessor"),
    ("gpu", "GPU", "Grafikkarte"),
    ("board", "Mainboard", "Chipsatz"),
    ("nvme", "NVMe SSD", "Massenspeicher"),
];

const CPU_FAN: usize = 0;
const FRONT: usize = 1;
const REAR: usize = 2;
const GPU_FAN: usize = 3;
const PUMP: usize = 4;

impl Sim {
    pub fn new() -> Self {
        let fan = |id, label, max_rpm, stop_below, controllable| SimFan {
            id,
            label,
            max_rpm,
            stop_below,
            controllable,
            percent: 40.0,
            taken: false,
            rpm: max_rpm * 0.4,
        };
        Self {
            time: 0.0,
            rng: 0x9E37_79B9_7F4A_7C15,
            burst: 0.0,
            temps: [44.0, 47.0, 41.0, 36.0, 38.0],
            fans: vec![
                fan("cpu_fan", "CPU-Lüfter", 1800.0, 12.0, true),
                fan("case_front", "Gehäuse vorne", 1400.0, 18.0, true),
                fan("case_rear", "Gehäuse hinten", 1500.0, 18.0, true),
                fan("gpu_fan", "Grafikkarte", 3200.0, 25.0, true),
                fan("pump", "AIO-Pumpe", 2800.0, 0.0, true),
                fan("psu_fan", "Netzteil", 900.0, 0.0, false),
            ],
        }
    }

    /// Kleiner deterministischer Zufallsgenerator (xorshift), Wert in 0..1.
    fn random(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng >> 40) as f32 / (1u64 << 24) as f32
    }

    /// Kennlinie, nach der das „BIOS“ regelt, wenn wir nicht steuern.
    fn bios_percent(temp: f32) -> f32 {
        crate::curve::graph_eval(
            &[
                crate::curve::Point::new(35.0, 30.0),
                crate::curve::Point::new(60.0, 50.0),
                crate::curve::Point::new(80.0, 100.0),
            ],
            temp,
        )
    }

    fn airflow(&self, i: usize) -> f32 {
        let f = &self.fans[i];
        f.rpm / f.max_rpm
    }
}

impl Default for Sim {
    fn default() -> Self {
        Self::new()
    }
}

fn approach(current: f32, target: f32, dt: f32, tau: f32) -> f32 {
    current + (target - current) * (1.0 - (-dt / tau).exp())
}

impl Hardware for Sim {
    fn name(&self) -> String {
        "Demo (simuliert)".into()
    }

    fn is_demo(&self) -> bool {
        true
    }

    fn read(&mut self, dt: f32) -> Snapshot {
        let dt = dt.clamp(0.0, 2.0);
        self.time += f64::from(dt);
        let t = self.time as f32;

        // Last: Grundrauschen, langsame Welle und gelegentliche Lastspitzen.
        // Im Mittel etwa alle 20 Sekunden eine Lastspitze.
        if self.random() < dt / 20.0 {
            self.burst = 0.6 + 0.4 * self.random();
        }
        self.burst = approach(self.burst, 0.0, dt, 7.0);
        let cpu_load = (0.12 + 0.22 * (t / 23.0).sin().powi(2) + 0.6 * self.burst).clamp(0.0, 1.0);
        let gaming = (t % 90.0) > 45.0;
        let gpu_load = if gaming { 0.85 } else { 0.08 } + 0.05 * (t / 3.0).sin();

        let case_air = 0.5 * (self.airflow(FRONT) + self.airflow(REAR));
        let cpu_air =
            0.25 + 0.45 * self.airflow(CPU_FAN) + 0.15 * self.airflow(PUMP) + 0.15 * case_air;
        let gpu_air = 0.25 + 0.6 * self.airflow(GPU_FAN) + 0.15 * case_air;

        let targets = [
            30.0 + 62.0 * cpu_load / (0.45 + 0.55 * cpu_air),
            33.0 + 66.0 * cpu_load / (0.45 + 0.55 * cpu_air),
            29.0 + 58.0 * gpu_load / (0.4 + 0.6 * gpu_air),
            27.0 + 10.0 * (cpu_load + gpu_load) / (0.6 + 0.4 * case_air),
            31.0 + 14.0 * cpu_load / (0.6 + 0.4 * case_air),
        ];
        let taus = [3.0, 2.0, 6.0, 25.0, 18.0];
        for i in 0..5 {
            let noise = (self.random() - 0.5) * 0.4;
            self.temps[i] = approach(self.temps[i], targets[i], dt, taus[i]) + noise * dt.min(1.0);
        }

        // Lüfter, die wir nicht steuern, folgen der BIOS-Kennlinie.
        let cpu_temp = self.temps[0];
        let gpu_temp = self.temps[2];
        for (i, fan) in self.fans.iter_mut().enumerate() {
            if !fan.taken {
                fan.percent = match i {
                    GPU_FAN => Sim::bios_percent(gpu_temp),
                    PUMP => 70.0,
                    5 => 35.0 + 20.0 * cpu_load,
                    _ => Sim::bios_percent(cpu_temp),
                };
            }
            let target = if fan.percent < fan.stop_below {
                0.0
            } else {
                fan.max_rpm * (0.18 + 0.82 * fan.percent / 100.0)
            };
            fan.rpm = approach(fan.rpm, target, dt, 1.4).max(0.0);
        }
        // Jitter wie bei echten Tachosignalen.
        let jitter: Vec<f32> = (0..self.fans.len()).map(|_| self.random()).collect();

        Snapshot {
            temps: TEMP_INFO
                .iter()
                .zip(self.temps)
                .map(|((id, label, chip), value)| TempReading {
                    id: (*id).into(),
                    label: (*label).into(),
                    chip: (*chip).into(),
                    value,
                })
                .collect(),
            fans: self
                .fans
                .iter()
                .zip(jitter)
                .map(|(f, j)| FanReading {
                    id: format!("{}_rpm", f.id),
                    label: f.label.into(),
                    chip: "Demo".into(),
                    rpm: if f.rpm > 1.0 {
                        f.rpm * (0.995 + 0.01 * j)
                    } else {
                        0.0
                    },
                })
                .collect(),
            controls: self
                .fans
                .iter()
                .filter(|f| f.controllable)
                .map(|f| ControlInfo {
                    id: f.id.into(),
                    label: f.label.into(),
                    chip: "Demo".into(),
                    paired_fan: Some(format!("{}_rpm", f.id)),
                    percent: f.percent,
                })
                .collect(),
        }
    }

    fn set_percent(&mut self, id: &str, percent: f32) -> Result<(), String> {
        let fan = self
            .fans
            .iter_mut()
            .find(|f| f.id == id && f.controllable)
            .ok_or_else(|| "Ausgang nicht gefunden".to_string())?;
        fan.taken = true;
        fan.percent = percent.clamp(0.0, 100.0);
        Ok(())
    }

    fn release(&mut self, id: &str) -> Result<(), String> {
        if let Some(f) = self.fans.iter_mut().find(|f| f.id == id) {
            f.taken = false;
        }
        Ok(())
    }

    fn release_all(&mut self) {
        for f in &mut self.fans {
            f.taken = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn more_airflow_means_cooler_cpu() {
        let run = |percent: f32| {
            let mut sim = Sim::new();
            for id in ["cpu_fan", "case_front", "case_rear", "pump"] {
                sim.set_percent(id, percent).unwrap();
            }
            let mut last = 0.0;
            for _ in 0..300 {
                last = sim.read(0.5).temp("cpu").unwrap().value;
            }
            last
        };
        assert!(run(100.0) < run(20.0));
    }

    #[test]
    fn fan_stops_below_threshold() {
        let mut sim = Sim::new();
        sim.set_percent("gpu_fan", 5.0).unwrap();
        let mut snap = Snapshot::default();
        for _ in 0..40 {
            snap = sim.read(0.5);
        }
        assert_eq!(snap.fan("gpu_fan_rpm").unwrap().rpm, 0.0);
    }
}
