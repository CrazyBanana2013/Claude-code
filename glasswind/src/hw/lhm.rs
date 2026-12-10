//! Windows-Backend über LibreHardwareMonitor.
//!
//! LibreHardwareMonitor (LHM) bringt die Treiber für Mainboard-Chips sowie
//! NVIDIA- und AMD-Grafikkarten mit. Glasswind spricht mit dessen eingebautem
//! Web-Server (Options → Remote Web Server → Run, Standard-Port 8085):
//!
//! - `GET /data.json` liefert den Sensorbaum (`SensorId`, `Type`, `RawValue`),
//! - `GET /Sensor?action=Set&id=<SensorId>&value=<0..100>` setzt einen Ausgang,
//! - `value=null` gibt ihn wieder an Firmware bzw. Treiber zurück.
//!
//! Der Code ist plattformunabhängig, damit er sich auch ohne Windows testen lässt.

use super::{ControlInfo, FanReading, Hardware, Snapshot, TempReading};
use serde_json::Value;
use std::collections::HashSet;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

pub const DEFAULT_URL: &str = "http://127.0.0.1:8085";

pub struct Lhm {
    host: String,
    port: u16,
    taken: HashSet<String>,
    status: Option<String>,
}

impl Lhm {
    /// Erwartet `http://host:port` (Port optional, Standard 8085).
    pub fn new(url: &str) -> Result<Self, String> {
        let rest = url.trim().trim_end_matches('/');
        let rest = rest.strip_prefix("http://").unwrap_or(rest);
        if rest.starts_with("https://") || rest.contains('/') || rest.contains('@') {
            return Err(format!(
                "Ungültige Adresse „{url}“ – erwartet z. B. http://127.0.0.1:8085"
            ));
        }
        let (host, port) = match rest.rsplit_once(':') {
            Some((h, p)) => (
                h,
                p.parse()
                    .map_err(|_| format!("Ungültiger Port in „{url}“"))?,
            ),
            None => (rest, 8085),
        };
        if host.is_empty() {
            return Err(format!("Ungültige Adresse „{url}“"));
        }
        Ok(Self {
            host: host.to_string(),
            port,
            taken: HashSet::new(),
            status: None,
        })
    }

    pub fn address(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }

    /// Minimaler HTTP/1.1-Client für den lokalen LHM-Server.
    fn get(&self, path: &str) -> Result<(u16, String), String> {
        let unreachable = || format!("LibreHardwareMonitor nicht erreichbar ({})", self.address());
        let addr = (self.host.as_str(), self.port)
            .to_socket_addrs()
            .map_err(|_| unreachable())?
            .next()
            .ok_or_else(unreachable)?;
        let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(400))
            .map_err(|_| unreachable())?;
        let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));
        let request = format!(
            "GET {path} HTTP/1.1\r\nHost: {}:{}\r\nAccept: application/json\r\nUser-Agent: Glasswind\r\nConnection: close\r\n\r\n",
            self.host, self.port
        );
        stream
            .write_all(request.as_bytes())
            .map_err(|e| format!("Senden fehlgeschlagen: {e}"))?;
        let mut raw = Vec::new();
        stream
            .read_to_end(&mut raw)
            .map_err(|e| format!("Antwort unvollständig: {e}"))?;
        parse_response(&raw)
    }

    fn set_value(&mut self, id: &str, value: &str) -> Result<(), String> {
        let path = format!("/Sensor?action=Set&id={}&value={value}", encode(id));
        let (status, body) = self.get(&path)?;
        match status {
            200 => {}
            401 => {
                return Err(
                    "Der LHM-Web-Server verlangt eine Anmeldung – bitte dort ausschalten".into(),
                );
            }
            403 => return Err("LibreHardwareMonitor hat die Änderung abgelehnt".into()),
            s => return Err(format!("LibreHardwareMonitor antwortet mit HTTP {s}")),
        }
        let json: Value =
            serde_json::from_str(&body).map_err(|_| "Unerwartete Antwort von LHM".to_string())?;
        if json["result"] == "ok" {
            Ok(())
        } else {
            Err(json["message"]
                .as_str()
                .unwrap_or("Ausgang lässt sich nicht setzen")
                .to_string())
        }
    }
}

/// Zerlegt eine HTTP-Antwort in Statuscode und Text (auch bei „chunked“).
fn parse_response(raw: &[u8]) -> Result<(u16, String), String> {
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or("Unvollständige HTTP-Antwort")?;
    let head = String::from_utf8_lossy(&raw[..split]);
    let mut body = raw[split + 4..].to_vec();
    let status = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|c| c.parse().ok())
        .ok_or("Ungültige HTTP-Statuszeile")?;
    let chunked = head
        .lines()
        .any(|l| l.to_ascii_lowercase().replace(' ', "") == "transfer-encoding:chunked");
    if chunked {
        body = dechunk(&body)?;
    }
    let text = String::from_utf8_lossy(&body);
    Ok((status, text.trim_start_matches('\u{feff}').to_string()))
}

fn dechunk(mut data: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    loop {
        let line_end = data
            .windows(2)
            .position(|w| w == b"\r\n")
            .ok_or("Fehlerhafte Chunk-Kodierung")?;
        let size_text = String::from_utf8_lossy(&data[..line_end]);
        let size = usize::from_str_radix(size_text.split(';').next().unwrap_or("").trim(), 16)
            .map_err(|_| "Fehlerhafte Chunk-Größe")?;
        data = &data[line_end + 2..];
        if size == 0 {
            return Ok(out);
        }
        if data.len() < size {
            return Err("Chunk abgeschnitten".into());
        }
        out.extend_from_slice(&data[..size]);
        data = data.get(size + 2..).unwrap_or(&[]);
    }
}

/// Prozent-Kodierung für Query-Parameter (`/` bleibt lesbar).
fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Liest den Sensorbaum aus `data.json`.
pub fn parse_tree(json: &Value) -> Snapshot {
    struct Raw {
        id: String,
        label: String,
        chip: String,
        value: Option<f32>,
    }
    fn walk(node: &Value, chip: &str, out: &mut [Vec<Raw>; 3]) {
        let text = node["Text"].as_str().unwrap_or_default();
        let chip = if node.get("HardwareId").is_some() {
            text
        } else {
            chip
        };
        if let Some(id) = node["SensorId"].as_str() {
            let slot = match node["Type"].as_str() {
                Some("Temperature") => Some(0),
                Some("Fan") => Some(1),
                Some("Control") => Some(2),
                _ => None,
            };
            if let Some(i) = slot {
                out[i].push(Raw {
                    id: id.to_string(),
                    label: text.to_string(),
                    chip: chip.to_string(),
                    value: node["RawValue"]
                        .as_f64()
                        .map(|v| v as f32)
                        .filter(|v| v.is_finite()),
                });
            }
        }
        if let Some(children) = node["Children"].as_array() {
            for c in children {
                walk(c, chip, out);
            }
        }
    }

    let mut raw: [Vec<Raw>; 3] = Default::default();
    walk(json, "", &mut raw);
    let [temps, fans, controls] = raw;

    let mut snap = Snapshot::default();
    snap.temps = temps
        .into_iter()
        .filter_map(|r| {
            Some(TempReading {
                value: r.value?,
                id: r.id,
                label: r.label,
                chip: r.chip,
            })
        })
        .collect();
    snap.fans = fans
        .into_iter()
        .map(|r| FanReading {
            rpm: r.value.unwrap_or(0.0).max(0.0),
            id: r.id,
            label: r.label,
            chip: r.chip,
        })
        .collect();
    snap.controls = controls
        .into_iter()
        .map(|r| {
            // Ausgang und Drehzahl teilen sich Hardware und Index: …/control/1 ↔ …/fan/1
            let fan_id = r.id.replacen("/control/", "/fan/", 1);
            let paired = snap.fans.iter().find(|f| f.id == fan_id);
            let label = match paired {
                Some(f) if r.label.starts_with("Fan Control") || r.label.starts_with("Fan #") => {
                    f.label.clone()
                }
                _ => r.label,
            };
            ControlInfo {
                paired_fan: paired.map(|f| f.id.clone()),
                percent: r.value.unwrap_or(0.0).clamp(0.0, 100.0),
                id: r.id,
                label,
                chip: r.chip,
            }
        })
        .collect();
    snap
}

impl Hardware for Lhm {
    fn name(&self) -> String {
        "LibreHardwareMonitor".into()
    }

    fn is_demo(&self) -> bool {
        false
    }

    fn status(&self) -> Option<String> {
        self.status.clone()
    }

    fn address(&self) -> Option<String> {
        Some(format!("http://{}", Lhm::address(self)))
    }

    fn read(&mut self, _dt: f32) -> Snapshot {
        let result = self
            .get("/data.json")
            .and_then(|(status, body)| match status {
                200 => serde_json::from_str::<Value>(&body)
                    .map_err(|_| "data.json ist kein gültiges JSON".to_string()),
                401 => Err(
                    "Der LHM-Web-Server verlangt eine Anmeldung – bitte dort ausschalten".into(),
                ),
                s => Err(format!("LibreHardwareMonitor antwortet mit HTTP {s}")),
            });
        match result {
            Ok(json) => {
                self.status = None;
                parse_tree(&json)
            }
            Err(e) => {
                // LHM wurde beendet: Beim Neustart setzt es seine Ausgänge selbst zurück.
                self.taken.clear();
                self.status = Some(e);
                Snapshot::default()
            }
        }
    }

    fn set_percent(&mut self, id: &str, percent: f32) -> Result<(), String> {
        self.set_value(id, &format!("{:.1}", percent.clamp(0.0, 100.0)))?;
        self.taken.insert(id.to_string());
        Ok(())
    }

    fn release(&mut self, id: &str) -> Result<(), String> {
        if !self.taken.remove(id) {
            return Ok(());
        }
        self.set_value(id, "null")
    }

    fn release_all(&mut self) {
        for id in std::mem::take(&mut self.taken) {
            let _ = self.set_value(&id, "null");
        }
    }
}

impl Drop for Lhm {
    fn drop(&mut self) {
        self.release_all();
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Ausschnitt eines Sensorbaums im Format von `data.json`.
    pub const SAMPLE: &str = r#"{"id":0,"Text":"Sensor","Min":"Min","Value":"Value","Max":"Max","ImageURL":"","Children":[
      {"id":1,"Text":"DESKTOP","Min":"","Value":"","Max":"","ImageURL":"images_icon/computer.png","Children":[
        {"id":2,"Text":"ASUS PRIME B550-PLUS","HardwareId":"/motherboard","Min":"","Value":"","Max":"","Children":[
          {"id":3,"Text":"Nuvoton NCT6798D","HardwareId":"/lpc/nct6798d/0","Min":"","Value":"","Max":"","Children":[
            {"id":4,"Text":"Temperatures","Min":"","Value":"","Max":"","Children":[
              {"id":5,"Text":"CPU","SensorId":"/lpc/nct6798d/0/temperature/0","Type":"Temperature","Min":"38,0 °C","Value":"45,5 °C","Max":"61,0 °C","RawMin":38.0,"RawValue":45.5,"RawMax":61.0,"Children":[]},
              {"id":6,"Text":"Motherboard","SensorId":"/lpc/nct6798d/0/temperature/1","Type":"Temperature","RawValue":null,"Children":[]}]},
            {"id":7,"Text":"Fans","Children":[
              {"id":8,"Text":"CPU Fan","SensorId":"/lpc/nct6798d/0/fan/1","Type":"Fan","RawValue":1043.4,"Children":[]}]},
            {"id":9,"Text":"Controls","Children":[
              {"id":10,"Text":"Fan Control #2","SensorId":"/lpc/nct6798d/0/control/1","Type":"Control","RawValue":42.0,"Children":[]},
              {"id":11,"Text":"Fan Control #3","SensorId":"/lpc/nct6798d/0/control/2","Type":"Control","RawValue":null,"Children":[]}]}]}]},
        {"id":12,"Text":"NVIDIA GeForce RTX 4070","HardwareId":"/gpu-nvidia/0","Children":[
          {"id":13,"Text":"Temperatures","Children":[
            {"id":14,"Text":"GPU Core","SensorId":"/gpu-nvidia/0/temperature/0","Type":"Temperature","RawValue":51.0,"Children":[]}]},
          {"id":15,"Text":"Loads","Children":[
            {"id":16,"Text":"GPU Core","SensorId":"/gpu-nvidia/0/load/0","Type":"Load","RawValue":12.0,"Children":[]}]}]}]}]}"#;

    #[test]
    fn parses_sensor_tree() {
        let snap = parse_tree(&serde_json::from_str(SAMPLE).unwrap());
        assert_eq!(
            snap.temps.len(),
            2,
            "Sensoren ohne Wert werden übersprungen"
        );
        assert_eq!(snap.temps[0].chip, "Nuvoton NCT6798D");
        assert_eq!(snap.temps[1].label, "GPU Core");
        assert_eq!(snap.temps[1].chip, "NVIDIA GeForce RTX 4070");
        assert_eq!(snap.fans.len(), 1);
        assert_eq!(snap.controls.len(), 2);
        let c = &snap.controls[0];
        assert_eq!(c.paired_fan.as_deref(), Some("/lpc/nct6798d/0/fan/1"));
        assert_eq!(c.label, "CPU Fan");
        assert_eq!(c.percent, 42.0);
        assert_eq!(snap.controls[1].paired_fan, None);
        assert_eq!(snap.controls[1].label, "Fan Control #3");
    }

    #[test]
    fn parses_http() {
        let (s, b) = parse_response(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}").unwrap();
        assert_eq!((s, b.as_str()), (200, "{}"));
        let chunked = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\n{\"a\"\r\n3\r\n:1}\r\n0\r\n\r\n";
        assert_eq!(parse_response(chunked).unwrap().1, "{\"a\":1}");
        assert!(parse_response(b"HTTP/1.1 200").is_err());
    }

    #[test]
    fn parses_urls_and_encodes_ids() {
        assert_eq!(
            Lhm::new("http://localhost:9000/").unwrap().address(),
            "localhost:9000"
        );
        assert_eq!(Lhm::new("127.0.0.1").unwrap().address(), "127.0.0.1:8085");
        assert!(Lhm::new("https://x").is_err());
        assert!(Lhm::new("http://user:pw@host:1").is_err());
        assert_eq!(
            encode("/lpc/nct6798d/0/control/1"),
            "/lpc/nct6798d/0/control/1"
        );
        assert_eq!(encode("/a b&c"), "/a%20b%26c");
    }
}
