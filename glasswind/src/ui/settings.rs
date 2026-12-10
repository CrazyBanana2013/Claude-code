//! Sensoren- und Einstellungs-Seite.

use super::View;
use super::glass::Glass;
use super::theme::{Palette, W, font};
use super::widgets::{self, fmt_rpm, fmt_temp};
use crate::engine::Shared;
use eframe::egui::{self, Id, Sense, Ui, vec2};

pub fn sensors_page(ui: &mut Ui, pal: &Palette, s: &Shared, view: &View) {
    widgets::section_title(ui, pal, "Temperaturen");
    let temps = &s.snapshot.temps;
    if temps.is_empty() {
        widgets::caption(ui, pal, "Keine Temperatursensoren gefunden.");
    }
    widgets::grid(ui, temps.len(), 260.0, 16.0, |ui, i, w| {
        let t = &temps[i];
        widgets::card(ui, pal, Glass::default(), w, 170.0, |ui| {
            let color = pal.temp_color(t.value);
            header_row(ui, pal, &t.label, &t.chip);
            ui.label(
                egui::RichText::new(fmt_temp(t.value))
                    .font(font(32.0, W::Display))
                    .color(pal.text),
            );
            if let Some(h) = s.history(&t.id) {
                let v: Vec<f32> = h.iter().copied().collect();
                let lo = v.iter().copied().fold(f32::MAX, f32::min);
                let hi = v.iter().copied().fold(f32::MIN, f32::max);
                let (r, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
                widgets::sparkline(ui.painter(), r, &v, color, 4.0);
                widgets::caption(
                    ui,
                    pal,
                    &format!("min. {} · max. {}", fmt_temp(lo), fmt_temp(hi)),
                );
            }
        });
    });

    ui.add_space(18.0);
    widgets::section_title(ui, pal, "Drehzahlen");
    let fans = &s.snapshot.fans;
    if fans.is_empty() {
        widgets::caption(ui, pal, "Keine Drehzahlsensoren gefunden.");
    }
    widgets::grid(ui, fans.len(), 260.0, 16.0, |ui, i, w| {
        let f = &fans[i];
        widgets::card(ui, pal, Glass::default(), w, 170.0, |ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::hover());
                let col = if f.rpm > 0.0 { pal.blue } else { pal.text3 };
                ui.painter()
                    .circle_filled(r.center(), 20.0, super::theme::alpha(col, 0.18));
                widgets::fan_glyph(ui.painter(), r.center(), 12.0, view.angle(Some(&f.id)), col);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(
                        egui::RichText::new(&f.label)
                            .font(font(15.0, W::Semibold))
                            .color(pal.text),
                    );
                    widgets::caption(ui, pal, &f.chip);
                });
            });
            let text = if f.rpm > 0.0 {
                fmt_rpm(f.rpm)
            } else {
                "steht".into()
            };
            ui.label(
                egui::RichText::new(text)
                    .font(font(28.0, W::Display))
                    .color(pal.text),
            );
            if let Some(h) = s.history(&f.id) {
                let v: Vec<f32> = h.iter().copied().collect();
                let (r, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
                widgets::sparkline(ui.painter(), r, &v, pal.blue, 200.0);
            }
        });
    });
}

fn header_row(ui: &mut Ui, pal: &Palette, title: &str, sub: &str) {
    ui.spacing_mut().item_spacing.y = 2.0;
    ui.label(
        egui::RichText::new(title)
            .font(font(15.0, W::Semibold))
            .color(pal.text),
    );
    widgets::caption(ui, pal, sub);
    ui.spacing_mut().item_spacing.y = 6.0;
}

/// Eine Zeile einer gruppierten Liste: Text links, Bedienelement rechts.
fn row(ui: &mut Ui, pal: &Palette, label: &str, detail: Option<&str>, add: impl FnOnce(&mut Ui)) {
    let size = vec2(ui.available_width(), 44.0);
    ui.allocate_ui_with_layout(
        size,
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_min_height(44.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(
                    egui::RichText::new(label)
                        .font(font(15.5, W::Regular))
                        .color(pal.text),
                );
                if let Some(d) = detail {
                    ui.label(
                        egui::RichText::new(d)
                            .font(font(12.5, W::Regular))
                            .color(pal.text2),
                    );
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), add);
        },
    );
}

fn separator(ui: &mut Ui, pal: &Palette) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().line_segment(
        [r.left_center(), r.right_center()],
        egui::Stroke::new(1.0, pal.separator),
    );
}

fn group(ui: &mut Ui, pal: &Palette, title: &str, w: f32, add: impl FnOnce(&mut Ui)) {
    ui.label(
        egui::RichText::new(title.to_uppercase())
            .font(font(12.5, W::Semibold))
            .color(pal.text2),
    );
    ui.add_space(2.0);
    let g = Glass {
        lens: 12.0,
        ..Glass::default()
    };
    widgets::card(ui, pal, g, w, 0.0, |ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        add(ui);
    });
    ui.add_space(14.0);
}

pub fn settings_page(ui: &mut Ui, pal: &Palette, s: &mut Shared) {
    let w = ui.available_width().min(760.0);
    let backend = s.backend.clone();
    let demo = s.demo;
    let path = s.config_path.display().to_string();
    let save_error = s.save_error.clone();
    let address = s.address.clone();
    let hw_status = s.hw_status.clone();
    let is_lhm = address.is_some();
    let (n_temps, n_fans, n_ctl) = (
        s.snapshot.temps.len(),
        s.snapshot.fans.len(),
        s.snapshot.controls.len(),
    );
    let st = &mut s.config.settings;

    group(ui, pal, "Darstellung", w, |ui| {
        row(ui, pal, "Dunkelmodus", None, |ui| {
            widgets::toggle(ui, pal, &mut st.dark, "Dunkelmodus");
        });
        separator(ui, pal);
        row(
            ui,
            pal,
            "Animationen",
            Some("Drehende Lüfter und bewegter Hintergrund"),
            |ui| {
                widgets::toggle(ui, pal, &mut st.animations, "Animationen");
            },
        );
    });

    group(ui, pal, "Regelung", w, |ui| {
        row(
            ui,
            pal,
            "Messintervall",
            Some("Wie oft Sensoren gelesen und Lüfter gesetzt werden"),
            |ui| {
                let opts = [500u64, 1000, 2000];
                let mut idx = opts.iter().position(|o| *o == st.interval_ms).unwrap_or(1);
                if widgets::segmented(
                    ui,
                    pal,
                    Id::unique("interval"),
                    &mut idx,
                    &["0,5 s", "1 s", "2 s"],
                    220.0,
                )
                .changed()
                {
                    st.interval_ms = opts[idx];
                }
            },
        );
        separator(ui, pal);
        row(
            ui,
            pal,
            "Boost",
            Some("Alle gesteuerten Lüfter auf 100 % – gilt bis zum Neustart"),
            |ui| {
                widgets::toggle(ui, pal, &mut st.boost, "Boost");
            },
        );
        separator(ui, pal);
        row(
            ui,
            pal,
            "Steuerung pausieren",
            Some("Das BIOS übernimmt alle Lüfter"),
            |ui| {
                widgets::toggle(ui, pal, &mut st.paused, "Pausieren");
            },
        );
    });

    group(ui, pal, "Hardware", w, |ui| {
        row(ui, pal, "Quelle", None, |ui| {
            ui.label(
                egui::RichText::new(&backend)
                    .font(font(15.0, W::Semibold))
                    .color(pal.text),
            );
        });
        if let Some(addr) = &address {
            separator(ui, pal);
            let (dot, state) = match &hw_status {
                Some(e) => (pal.red, e.clone()),
                None => (pal.green, "Verbunden".to_string()),
            };
            row(ui, pal, "Verbindung", Some(addr), |ui| {
                ui.label(
                    egui::RichText::new(state)
                        .font(font(14.0, W::Semibold))
                        .color(dot),
                );
            });
        }
        separator(ui, pal);
        row(ui, pal, "Gefunden", None, |ui| {
            let text = format!("{n_temps} Temperaturen · {n_fans} Drehzahlen · {n_ctl} Ausgänge");
            ui.label(
                egui::RichText::new(text)
                    .font(font(14.0, W::Regular))
                    .color(pal.text2),
            );
        });
        separator(ui, pal);
        row(ui, pal, "Konfiguration", Some(&path), |_| {});
        if let Some(e) = &save_error {
            ui.label(egui::RichText::new(format!("Speichern fehlgeschlagen: {e}")).color(pal.red));
        }
    });

    group(ui, pal, "Hinweise", w, |ui| {
        let notes: &[&str] = if demo {
            &[
                "Demo-Modus: Sensoren und Lüfter werden simuliert. Die Temperaturen reagieren auf deine Einstellungen.",
                "Unter Windows nutzt Glasswind LibreHardwareMonitor, unter Linux die hwmon-Treiber.",
            ]
        } else if is_lhm {
            &[
                "LibreHardwareMonitor muss als Administrator laufen und den Remote Web Server aktiviert haben.",
                "Nicht gleichzeitig mit FanControl, Herstellertools (Armoury Crate, iCUE …) oder anderen Lüfterprogrammen betreiben.",
                "Deaktivierte Ausgänge und alle Lüfter beim Beenden gibt Glasswind an das BIOS bzw. den Treiber zurück.",
                "Grafikkarten-Lüfter von NVIDIA und AMD lassen sich über LibreHardwareMonitor ebenfalls steuern.",
            ]
        } else {
            &[
                "Zum Setzen der Lüfter braucht Glasswind Schreibrechte auf /sys/class/hwmon (z. B. sudo).",
                "Beim Beenden – auch mit Strg+C – übernimmt wieder das BIOS.",
                "NVIDIA-Grafikkarten stellen ihre Lüfter nicht über hwmon bereit.",
            ]
        };
        for n in notes {
            ui.label(
                egui::RichText::new(*n)
                    .font(font(14.0, W::Regular))
                    .color(pal.text2),
            );
        }
    });
}
