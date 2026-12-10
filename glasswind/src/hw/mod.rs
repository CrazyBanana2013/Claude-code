//! Hardware-Abstraktion: Sensoren lesen, Lüfter-PWM setzen.

#[cfg(target_os = "linux")]
pub mod hwmon;
pub mod sim;

#[derive(Clone, Debug)]
pub struct TempReading {
    pub id: String,
    pub label: String,
    pub chip: String,
    pub value: f32,
}

#[derive(Clone, Debug)]
pub struct FanReading {
    pub id: String,
    pub label: String,
    pub chip: String,
    pub rpm: f32,
}

#[derive(Clone, Debug)]
pub struct ControlInfo {
    pub id: String,
    pub label: String,
    pub chip: String,
    /// Drehzahlsensor, der zu diesem PWM-Ausgang gehört (falls bekannt).
    pub paired_fan: Option<String>,
    /// Aktuell anliegender PWM-Wert in %.
    pub percent: f32,
}

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub temps: Vec<TempReading>,
    pub fans: Vec<FanReading>,
    pub controls: Vec<ControlInfo>,
}

impl Snapshot {
    #[cfg(test)]
    pub fn temp(&self, id: &str) -> Option<&TempReading> {
        self.temps.iter().find(|t| t.id == id)
    }

    pub fn fan(&self, id: &str) -> Option<&FanReading> {
        self.fans.iter().find(|f| f.id == id)
    }
}

pub trait Hardware: Send {
    /// Anzeigename der Quelle, z. B. „Linux hwmon“.
    fn name(&self) -> String;
    fn is_demo(&self) -> bool;
    /// Liest alle Sensoren. `dt` ist die Zeit seit dem letzten Aufruf in Sekunden.
    fn read(&mut self, dt: f32) -> Snapshot;
    /// Übernimmt die Steuerung und setzt die Leistung in %.
    fn set_percent(&mut self, id: &str, percent: f32) -> Result<(), String>;
    /// Gibt die Steuerung an die Firmware (BIOS/Treiber) zurück.
    fn release(&mut self, id: &str) -> Result<(), String>;
    fn release_all(&mut self);
}

/// Wählt echte Hardware, wenn vorhanden – sonst den Demo-Modus.
pub fn detect(force_demo: bool) -> Box<dyn Hardware> {
    #[cfg(target_os = "linux")]
    if !force_demo && let Some(h) = hwmon::Hwmon::detect() {
        return Box::new(h);
    }
    let _ = force_demo;
    Box::new(sim::Sim::new())
}
