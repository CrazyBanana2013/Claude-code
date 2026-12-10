//! Glasswind – Lüftersteuerung mit Liquid-Glass-Oberfläche.
//!
//! Aufruf: `glasswind [--demo] [--tab <Name>]`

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
  --tab <NAME>   Startseite: uebersicht, luefter, kurven, sensoren, einstellungen
  -h, --help     Diese Hilfe
  -V, --version  Version

Unter Linux werden Sensoren und Lüfter über /sys/class/hwmon gelesen.
Zum Setzen der Lüfter sind root-Rechte nötig (z. B. sudo).";

fn parse_tab(name: &str) -> Option<ui::Tab> {
    let normalized = name.to_lowercase().replace("ue", "ü");
    ui::Tab::from_name(&normalized).or_else(|| ui::Tab::from_name(name))
}

fn main() -> eframe::Result {
    let mut demo = false;
    let mut tab = ui::Tab::Overview;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--demo" => demo = true,
            "--tab" => match args.next().as_deref().and_then(parse_tab) {
                Some(t) => tab = t,
                None => {
                    eprintln!(
                        "Unbekannte Seite. Erlaubt: uebersicht, luefter, kurven, sensoren, einstellungen"
                    );
                    std::process::exit(2);
                }
            },
            "-h" | "--help" => {
                println!("{HELP}");
                return Ok(());
            }
            "-V" | "--version" => {
                println!("glasswind {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            other => {
                eprintln!("Unbekannte Option: {other}\n\n{HELP}");
                std::process::exit(2);
            }
        }
    }

    let hardware = hw::detect(demo);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Glasswind")
            .with_app_id("glasswind")
            .with_inner_size([1280.0, 860.0])
            .with_min_inner_size([720.0, 560.0]),
        ..Default::default()
    };
    eframe::run_native(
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
    )
}
