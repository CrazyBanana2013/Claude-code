//! Lüfterkurven: bilden Temperaturen (°C) auf eine Lüfterleistung (%) ab.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub type CurveId = u32;

/// Ein Stützpunkt einer Kurve: Temperatur in °C → Leistung in %.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub t: f32,
    pub p: f32,
}

impl Point {
    pub const fn new(t: f32, p: f32) -> Self {
        Self { t, p }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MixFn {
    Max,
    Min,
    Avg,
}

impl MixFn {
    pub const ALL: [MixFn; 3] = [MixFn::Max, MixFn::Min, MixFn::Avg];

    pub fn label(self) -> &'static str {
        match self {
            MixFn::Max => "Maximum",
            MixFn::Min => "Minimum",
            MixFn::Avg => "Mittelwert",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum CurveKind {
    /// Frei editierbare Kurve aus Stützpunkten (linear interpoliert).
    Graph { sensor: String, points: Vec<Point> },
    /// Gerade zwischen zwei Punkten, außerhalb konstant.
    Linear {
        sensor: String,
        t_min: f32,
        t_max: f32,
        p_min: f32,
        p_max: f32,
    },
    /// Konstanter Wert.
    Flat { percent: f32 },
    /// Zwei Zustände (Leerlauf/Last) mit Schaltschwellen.
    Trigger {
        sensor: String,
        idle_temp: f32,
        load_temp: f32,
        idle_percent: f32,
        load_percent: f32,
    },
    /// Kombiniert mehrere Kurven.
    Mix { curves: Vec<CurveId>, func: MixFn },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KindTag {
    Graph,
    Linear,
    Flat,
    Trigger,
    Mix,
}

impl KindTag {
    pub const ALL: [KindTag; 5] = [
        KindTag::Graph,
        KindTag::Linear,
        KindTag::Flat,
        KindTag::Trigger,
        KindTag::Mix,
    ];

    pub fn label(self) -> &'static str {
        match self {
            KindTag::Graph => "Graph",
            KindTag::Linear => "Linear",
            KindTag::Flat => "Konstant",
            KindTag::Trigger => "Schwelle",
            KindTag::Mix => "Mix",
        }
    }
}

impl CurveKind {
    pub fn tag(&self) -> KindTag {
        match self {
            CurveKind::Graph { .. } => KindTag::Graph,
            CurveKind::Linear { .. } => KindTag::Linear,
            CurveKind::Flat { .. } => KindTag::Flat,
            CurveKind::Trigger { .. } => KindTag::Trigger,
            CurveKind::Mix { .. } => KindTag::Mix,
        }
    }

    pub fn sensor(&self) -> Option<&str> {
        match self {
            CurveKind::Graph { sensor, .. }
            | CurveKind::Linear { sensor, .. }
            | CurveKind::Trigger { sensor, .. } => Some(sensor),
            CurveKind::Flat { .. } | CurveKind::Mix { .. } => None,
        }
    }

    pub fn sensor_mut(&mut self) -> Option<&mut String> {
        match self {
            CurveKind::Graph { sensor, .. }
            | CurveKind::Linear { sensor, .. }
            | CurveKind::Trigger { sensor, .. } => Some(sensor),
            CurveKind::Flat { .. } | CurveKind::Mix { .. } => None,
        }
    }

    /// Neue Kurve des gewünschten Typs; übernimmt den Sensor, falls vorhanden.
    pub fn default_for(tag: KindTag, sensor: &str) -> CurveKind {
        let sensor = sensor.to_string();
        match tag {
            KindTag::Graph => CurveKind::Graph {
                sensor,
                points: vec![
                    Point::new(30.0, 25.0),
                    Point::new(50.0, 35.0),
                    Point::new(65.0, 55.0),
                    Point::new(75.0, 75.0),
                    Point::new(85.0, 100.0),
                ],
            },
            KindTag::Linear => CurveKind::Linear {
                sensor,
                t_min: 40.0,
                t_max: 80.0,
                p_min: 30.0,
                p_max: 100.0,
            },
            KindTag::Flat => CurveKind::Flat { percent: 40.0 },
            KindTag::Trigger => CurveKind::Trigger {
                sensor,
                idle_temp: 50.0,
                load_temp: 65.0,
                idle_percent: 30.0,
                load_percent: 80.0,
            },
            KindTag::Mix => CurveKind::Mix {
                curves: Vec::new(),
                func: MixFn::Max,
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Curve {
    pub id: CurveId,
    pub name: String,
    pub kind: CurveKind,
    /// Temperaturänderungen kleiner als dieser Wert (°C) werden ignoriert.
    #[serde(default)]
    pub hysteresis: f32,
}

/// Lineare Interpolation über sortierte Stützpunkte, außerhalb konstant.
pub fn graph_eval(points: &[Point], t: f32) -> f32 {
    let (Some(first), Some(last)) = (points.first(), points.last()) else {
        return 0.0;
    };
    if t <= first.t {
        return first.p;
    }
    if t >= last.t {
        return last.p;
    }
    for w in points.windows(2) {
        let (a, b) = (w[0], w[1]);
        if t <= b.t {
            let span = (b.t - a.t).max(1e-6);
            return a.p + (t - a.t) / span * (b.p - a.p);
        }
    }
    last.p
}

pub fn linear_eval(t_min: f32, t_max: f32, p_min: f32, p_max: f32, t: f32) -> f32 {
    graph_eval(
        &[
            Point::new(t_min, p_min),
            Point::new(t_max.max(t_min), p_max),
        ],
        t,
    )
}

/// Sortiert die Punkte und hält sie in gültigen Grenzen.
pub fn normalize_points(points: &mut [Point]) {
    for p in points.iter_mut() {
        p.t = p.t.clamp(0.0, 120.0);
        p.p = p.p.clamp(0.0, 100.0);
    }
    points.sort_by(|a, b| a.t.total_cmp(&b.t));
}

/// Laufzeitzustand für Hysterese und Schwellen-Kurven.
#[derive(Default, Debug)]
pub struct CurveRuntime {
    last_temp: HashMap<CurveId, f32>,
    loaded: HashMap<CurveId, bool>,
}

impl CurveRuntime {
    /// Vergisst Zustände von Kurven, die es nicht mehr gibt.
    pub fn retain(&mut self, curves: &[Curve]) {
        self.last_temp
            .retain(|id, _| curves.iter().any(|c| c.id == *id));
        self.loaded
            .retain(|id, _| curves.iter().any(|c| c.id == *id));
    }
}

/// Wertet Kurven gegen aktuelle Temperaturen aus.
pub struct Evaluator<'a> {
    pub curves: &'a [Curve],
    pub temps: &'a HashMap<String, f32>,
}

impl Evaluator<'_> {
    pub fn eval(&self, id: CurveId, rt: &mut CurveRuntime) -> Option<f32> {
        self.eval_depth(id, rt, 0)
    }

    fn eval_depth(&self, id: CurveId, rt: &mut CurveRuntime, depth: u8) -> Option<f32> {
        // Schutz gegen zyklische Mix-Kurven.
        if depth > 8 {
            return None;
        }
        let curve = self.curves.iter().find(|c| c.id == id)?;
        let value = match &curve.kind {
            CurveKind::Graph { sensor, points } => {
                let t = self.sensor_temp(curve, sensor, rt)?;
                graph_eval(points, t)
            }
            CurveKind::Linear {
                sensor,
                t_min,
                t_max,
                p_min,
                p_max,
            } => {
                let t = self.sensor_temp(curve, sensor, rt)?;
                linear_eval(*t_min, *t_max, *p_min, *p_max, t)
            }
            CurveKind::Flat { percent } => *percent,
            CurveKind::Trigger {
                sensor,
                idle_temp,
                load_temp,
                idle_percent,
                load_percent,
            } => {
                let t = *self.temps.get(sensor.as_str())?;
                let loaded = rt.loaded.entry(curve.id).or_insert(t >= *load_temp);
                if t >= *load_temp {
                    *loaded = true;
                } else if t <= *idle_temp {
                    *loaded = false;
                }
                if *loaded {
                    *load_percent
                } else {
                    *idle_percent
                }
            }
            CurveKind::Mix { curves, func } => {
                let values: Vec<f32> = curves
                    .iter()
                    .filter(|c| **c != id)
                    .filter_map(|c| self.eval_depth(*c, rt, depth + 1))
                    .collect();
                if values.is_empty() {
                    return None;
                }
                match func {
                    MixFn::Max => values.iter().copied().fold(f32::MIN, f32::max),
                    MixFn::Min => values.iter().copied().fold(f32::MAX, f32::min),
                    MixFn::Avg => values.iter().sum::<f32>() / values.len() as f32,
                }
            }
        };
        Some(value.clamp(0.0, 100.0))
    }

    fn sensor_temp(&self, curve: &Curve, sensor: &str, rt: &mut CurveRuntime) -> Option<f32> {
        let t = *self.temps.get(sensor)?;
        let h = curve.hysteresis.max(0.0);
        let last = rt.last_temp.entry(curve.id).or_insert(t);
        if (t - *last).abs() >= h {
            *last = t;
        }
        Some(*last)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temps(pairs: &[(&str, f32)]) -> HashMap<String, f32> {
        pairs.iter().map(|(k, v)| (k.to_string(), *v)).collect()
    }

    #[test]
    fn graph_interpolates_and_clamps() {
        let pts = [
            Point::new(30.0, 20.0),
            Point::new(50.0, 40.0),
            Point::new(70.0, 100.0),
        ];
        assert_eq!(graph_eval(&pts, 10.0), 20.0);
        assert_eq!(graph_eval(&pts, 40.0), 30.0);
        assert_eq!(graph_eval(&pts, 60.0), 70.0);
        assert_eq!(graph_eval(&pts, 90.0), 100.0);
        assert_eq!(graph_eval(&[], 50.0), 0.0);
    }

    #[test]
    fn linear_curve() {
        assert_eq!(linear_eval(40.0, 80.0, 30.0, 100.0, 60.0), 65.0);
        assert_eq!(linear_eval(40.0, 80.0, 30.0, 100.0, 20.0), 30.0);
    }

    #[test]
    fn trigger_has_hysteresis_between_thresholds() {
        let curves = vec![Curve {
            id: 1,
            name: "t".into(),
            kind: CurveKind::Trigger {
                sensor: "cpu".into(),
                idle_temp: 50.0,
                load_temp: 65.0,
                idle_percent: 30.0,
                load_percent: 80.0,
            },
            hysteresis: 0.0,
        }];
        let mut rt = CurveRuntime::default();
        let run = |t: f32, rt: &mut CurveRuntime| {
            let temps = temps(&[("cpu", t)]);
            Evaluator {
                curves: &curves,
                temps: &temps,
            }
            .eval(1, rt)
            .unwrap()
        };
        assert_eq!(run(45.0, &mut rt), 30.0);
        assert_eq!(run(60.0, &mut rt), 30.0);
        assert_eq!(run(66.0, &mut rt), 80.0);
        assert_eq!(run(55.0, &mut rt), 80.0);
        assert_eq!(run(49.0, &mut rt), 30.0);
    }

    #[test]
    fn mix_and_cycles() {
        let curves = vec![
            Curve {
                id: 1,
                name: "a".into(),
                kind: CurveKind::Flat { percent: 30.0 },
                hysteresis: 0.0,
            },
            Curve {
                id: 2,
                name: "b".into(),
                kind: CurveKind::Flat { percent: 70.0 },
                hysteresis: 0.0,
            },
            Curve {
                id: 3,
                name: "mix".into(),
                kind: CurveKind::Mix {
                    curves: vec![1, 2, 4],
                    func: MixFn::Avg,
                },
                hysteresis: 0.0,
            },
            Curve {
                id: 4,
                name: "loop".into(),
                kind: CurveKind::Mix {
                    curves: vec![3],
                    func: MixFn::Max,
                },
                hysteresis: 0.0,
            },
        ];
        let t = HashMap::new();
        let ev = Evaluator {
            curves: &curves,
            temps: &t,
        };
        let mut rt = CurveRuntime::default();
        // Zyklus 3 → 4 → 3 darf nicht hängen und liefert trotzdem einen Wert.
        let v = ev.eval(3, &mut rt).unwrap();
        assert!((0.0..=100.0).contains(&v));
        assert_eq!(ev.eval(2, &mut rt), Some(70.0));
    }

    #[test]
    fn hysteresis_ignores_small_changes() {
        let curves = vec![Curve {
            id: 1,
            name: "g".into(),
            kind: CurveKind::Linear {
                sensor: "cpu".into(),
                t_min: 0.0,
                t_max: 100.0,
                p_min: 0.0,
                p_max: 100.0,
            },
            hysteresis: 3.0,
        }];
        let mut rt = CurveRuntime::default();
        let mut run = |t: f32| {
            let temps = temps(&[("cpu", t)]);
            Evaluator {
                curves: &curves,
                temps: &temps,
            }
            .eval(1, &mut rt)
            .unwrap()
        };
        assert_eq!(run(50.0), 50.0);
        assert_eq!(run(52.0), 50.0);
        assert!((run(53.5) - 53.5).abs() < 1e-3);
    }

    #[test]
    fn missing_sensor_gives_none() {
        let curves = vec![Curve {
            id: 1,
            name: "g".into(),
            kind: CurveKind::default_for(KindTag::Graph, "nope"),
            hysteresis: 0.0,
        }];
        let t = HashMap::new();
        assert_eq!(
            Evaluator {
                curves: &curves,
                temps: &t
            }
            .eval(1, &mut CurveRuntime::default()),
            None
        );
    }
}
