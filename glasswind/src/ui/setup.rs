//! Einrichtungshilfe, solange die Datenquelle nicht erreichbar ist.

use super::glass::Glass;
use super::theme::{Palette, W, alpha, font};
use super::widgets::{self, Icon};
use crate::engine::Shared;
use eframe::egui::{self, Align2, Sense, Ui, pos2, vec2};

const LHM_RELEASES: &str = "https://github.com/LibreHardwareMonitor/LibreHardwareMonitor/releases";

/// Startet Glasswind im Demo-Modus neu.
pub fn relaunch_demo(ctx: &egui::Context) {
    if let Ok(exe) = std::env::current_exe()
        && std::process::Command::new(exe)
            .arg("--demo")
            .spawn()
            .is_ok()
    {
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
}

/// Karte mit Schritt-für-Schritt-Anleitung für LibreHardwareMonitor.
pub fn lhm_card(ui: &mut Ui, pal: &Palette, s: &Shared) {
    let status = s.hw_status.clone().unwrap_or_default();
    widgets::card(ui, pal, Glass::default(), ui.available_width(), 0.0, |ui| {
        ui.label(
            egui::RichText::new("Mit LibreHardwareMonitor verbinden")
                .font(font(24.0, W::Bold))
                .color(pal.text),
        );
        ui.label(
            egui::RichText::new(
                "Unter Windows liest und steuert Glasswind die Lüfter über LibreHardwareMonitor. \
                 Es bringt die Treiber für Mainboard-Chips sowie NVIDIA- und AMD-Grafikkarten mit.",
            )
            .font(font(15.0, W::Regular))
            .color(pal.text2),
        );
        ui.add_space(8.0);
        let steps = [
            "LibreHardwareMonitor herunterladen, entpacken und per Rechtsklick „Als Administrator ausführen“.",
            "Im Menü Options → Remote Web Server → Run aktivieren (Port 8085).",
            "Optional: Options → Run On Windows Startup, damit es automatisch läuft.",
            "Fertig – Glasswind verbindet sich von selbst, sobald der Web-Server läuft.",
        ];
        for (i, text) in steps.iter().enumerate() {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
                ui.painter()
                    .circle_filled(r.center(), 15.0, alpha(pal.blue, 0.9));
                ui.painter().text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    (i + 1).to_string(),
                    font(14.0, W::Bold),
                    egui::Color32::WHITE,
                );
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(*text)
                            .font(font(15.0, W::Regular))
                            .color(pal.text),
                    )
                    .wrap(),
                );
            });
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(12.0, 20.0), Sense::hover());
            let pulse = (ui.input(|i| i.time) as f32 * 3.0).sin() * 0.5 + 0.5;
            ui.painter().circle_filled(
                pos2(r.center().x, r.center().y),
                5.0,
                alpha(pal.orange, 0.5 + 0.5 * pulse),
            );
            widgets::caption(ui, pal, &format!("Warte auf Verbindung – {status}"));
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if widgets::glass_button(
                ui,
                pal,
                "Download-Seite öffnen",
                Some(Icon::Plus),
                Some(pal.blue),
            )
            .clicked()
            {
                ui.ctx().open_url(egui::OpenUrl::new_tab(LHM_RELEASES));
            }
            if widgets::glass_button(ui, pal, "Demo ansehen", Some(Icon::Sparkle), None)
                .on_hover_text("Startet Glasswind mit simulierter Hardware neu")
                .clicked()
            {
                relaunch_demo(ui.ctx());
            }
        });
    });
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(100));
}
