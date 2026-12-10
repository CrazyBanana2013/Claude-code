//! Glasswind – Lüftersteuerung mit Liquid-Glass-Oberfläche.
//!
//! Aufruf: `glasswind [--demo] [--lhm <URL>] [--tab <Name>]`

// Unter Windows ohne zusätzliches Konsolenfenster starten (nur im Release-Build).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod config;
mod curve;
mod engine;
mod hw;
mod ui;

use eframe::egui;
use std::sync::atomic::Ordering;

const HELP: &str = "\
Glasswind – Lüftersteuerung im Liquid-Glass-Stil

Aufruf: glasswind [OPTIONEN]

  --demo         Simulierte Hardware statt echter Sensoren
  --lhm <URL>    LibreHardwareMonitor unter dieser Adresse nutzen
                 (Standard unter Windows: http://127.0.0.1:8085)
  --tab <NAME>   Startseite: uebersicht, luefter, kurven, sensoren, einstellungen
  -h, --help     Diese Hilfe
  -V, --version  Version

Windows: Sensoren und Lüfter kommen von LibreHardwareMonitor. Starte es als
Administrator und aktiviere Options → Remote Web Server → Run.
Linux: Sensoren und Lüfter über /sys/class/hwmon; zum Setzen root (sudo).";

fn parse_tab(name: &str) -> Option<ui::Tab> {
    let normalized = name.to_lowercase().replace("ue", "ü");
    ui::Tab::from_name(&normalized).or_else(|| ui::Tab::from_name(name))
}

/// Programmsymbol: Lüfterrad auf blauem Glasquadrat, zur Laufzeit berechnet.
fn app_icon() -> egui::IconData {
    const N: u32 = 64;
    let mut rgba = Vec::with_capacity((N * N * 4) as usize);
    let c = (N as f32 - 1.0) / 2.0;
    for y in 0..N {
        for x in 0..N {
            let (fx, fy) = (x as f32 - c, y as f32 - c);
            // Abgerundetes Quadrat (Superellipse).
            let inside = (fx.abs() / 31.0).powi(5) + (fy.abs() / 31.0).powi(5) <= 1.0;
            if !inside {
                rgba.extend_from_slice(&[0, 0, 0, 0]);
                continue;
            }
            let t = y as f32 / N as f32;
            let mut px = [
                (20.0 + 10.0 * t) as u8,
                (120.0 + 60.0 * t) as u8,
                (255.0 - 40.0 * t) as u8,
                255u8,
            ];
            let r = (fx * fx + fy * fy).sqrt();
            let a = fy.atan2(fx);
            // Fünf geschwungene Flügel und eine Nabe.
            let blade =
                ((a * 5.0 / std::f32::consts::TAU - r / 40.0).rem_euclid(1.0) - 0.5).abs() < 0.2;
            if r < 6.0 || (blade && (8.0..22.0).contains(&r)) {
                px = [255, 255, 255, 255];
            }
            rgba.extend_from_slice(&px);
        }
    }
    egui::IconData {
        rgba,
        width: N,
        height: N,
    }
}

fn main() -> eframe::Result {
    let mut demo = false;
    let mut lhm: Option<String> = None;
    let mut tab = ui::Tab::Overview;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--demo" => demo = true,
            "--lhm" => match args.next() {
                Some(url) => lhm = Some(url),
                None => fail("--lhm braucht eine Adresse, z. B. http://127.0.0.1:8085"),
            },
            "--tab" => match args.next().as_deref().and_then(parse_tab) {
                Some(t) => tab = t,
                None => fail(
                    "Unbekannte Seite. Erlaubt: uebersicht, luefter, kurven, sensoren, einstellungen",
                ),
            },
            "-h" | "--help" => {
                say(HELP, false);
                return Ok(());
            }
            "-V" | "--version" => {
                say(&format!("glasswind {}", env!("CARGO_PKG_VERSION")), false);
                return Ok(());
            }
            other => fail(&format!("Unbekannte Option: {other}\n\n{HELP}")),
        }
    }

    let source = match (demo, lhm) {
        (true, _) => hw::Source::Demo,
        (false, Some(url)) => hw::Source::Lhm(url),
        (false, None) => hw::Source::Auto,
    };
    let hardware = hw::detect(source).unwrap_or_else(|e| fail(&e));
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Glasswind")
            .with_app_id("glasswind")
            .with_icon(app_icon())
            .with_inner_size([1280.0, 860.0])
            .with_min_inner_size([720.0, 560.0]),
        ..Default::default()
    };
    let result = eframe::run_native(
        "Glasswind",
        options,
        Box::new(move |cc| {
            let engine = engine::Engine::start(hardware, Some(cc.egui_ctx.clone()));
            // Strg+C / SIGTERM: Fenster schließen, die Regelschleife gibt die Lüfter frei.
            let stop = engine.stop_flag();
            let ctx = cc.egui_ctx.clone();
            let _ = ctrlc::set_handler(move || {
                stop.store(true, Ordering::SeqCst);
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                ctx.request_repaint();
            });
            Ok(Box::new(ui::App::new(cc, engine, tab)))
        }),
    );
    if let Err(e) = &result {
        say(
            &format!(
                "Das Fenster konnte nicht geöffnet werden: {e}\n\n\
                 Glasswind braucht OpenGL 2.0 – bitte den Grafiktreiber aktualisieren."
            ),
            true,
        );
    }
    result
}

/// Gibt eine Meldung aus und beendet das Programm mit Fehlercode.
fn fail(text: &str) -> ! {
    say(text, true);
    std::process::exit(2);
}

/// Hilfe, Version und Fehler ausgeben. Das Windows-Release hat keine Konsole,
/// dort erscheint die Meldung deshalb in einem Dialogfenster.
fn say(text: &str, error: bool) {
    #[cfg(all(windows, not(debug_assertions)))]
    win::message_box(text, error);
    #[cfg(not(all(windows, not(debug_assertions))))]
    if error {
        eprintln!("{text}");
    } else {
        println!("{text}");
    }
}

#[cfg(all(windows, not(debug_assertions)))]
mod win {
    use std::ffi::c_void;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(hwnd: *mut c_void, text: *const u16, caption: *const u16, kind: u32) -> i32;
    }

    pub fn message_box(text: &str, error: bool) {
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (text, caption) = (wide(text), wide("Glasswind"));
        // MB_ICONERROR bzw. MB_ICONINFORMATION
        let kind = if error { 0x10 } else { 0x40 };
        // SAFETY: Beide Zeiger zeigen auf nullterminierte UTF-16-Puffer, die bis
        // zum Ende des Aufrufs leben; ein Null-Fenster ist als Besitzer erlaubt.
        unsafe {
            MessageBoxW(std::ptr::null_mut(), text.as_ptr(), caption.as_ptr(), kind);
        }
    }
}
