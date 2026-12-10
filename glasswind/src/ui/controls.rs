//! Lüfter-Seite: eine Karte je steuerbarem Ausgang.

use super::View;
use super::glass::Glass;
use super::theme::{Palette, W, alpha, font};
use super::widgets::{self, fmt_num, fmt_rpm};
use crate::config::ControlMode;
use crate::curve::CurveId;
use crate::engine::Shared;
use eframe::egui::{self, Id, Sense, Ui, vec2};

pub fn page(ui: &mut Ui, pal: &Palette, s: &mut Shared, view: &View) {
    if s.snapshot.controls.is_empty() {
        if s.hw_status.is_some() {
            super::setup::lhm_card(ui, pal, s);
            return;
        }
        let hint = if cfg!(windows) {
            "LibreHardwareMonitor meldet keine steuerbaren Ausgänge. Prüfe, ob es als Administrator läuft \
             und ob unter „Motherboard“ bzw. bei der Grafikkarte Einträge vom Typ „Controls“ erscheinen."
        } else {
            "Der Treiber deines Mainboards stellt keine PWM-Ausgänge bereit. Prüfe, ob das passende \
             hwmon-Modul geladen ist (z. B. nct6775 oder it87), oder starte mit --demo."
        };
        widgets::card(
            ui,
            pal,
            Glass::default(),
            ui.available_width(),
            120.0,
            |ui| {
                ui.label(
                    egui::RichText::new("Keine steuerbaren Lüfter gefunden")
                        .font(font(18.0, W::Semibold)),
                );
                widgets::caption(ui, pal, hint);
            },
        );
        return;
    }
    let controls = s.snapshot.controls.clone();
    widgets::grid(ui, controls.len(), 380.0, 18.0, |ui, i, w| {
        control_card(ui, pal, s, view, &controls[i], w);
    });
}

fn control_card(
    ui: &mut Ui,
    pal: &Palette,
    s: &mut Shared,
    view: &View,
    info: &crate::hw::ControlInfo,
    w: f32,
) {
    let out = s.outputs.get(&info.id).cloned().unwrap_or_default();
    let rpm = info
        .paired_fan
        .as_ref()
        .and_then(|f| s.snapshot.fan(f))
        .map(|f| f.rpm);
    let history: Vec<f32> = s
        .history(&format!("ctl:{}", info.id))
        .map(|h| h.iter().copied().collect())
        .unwrap_or_default();
    let curves: Vec<(Option<CurveId>, String)> = std::iter::once((None, "Keine Kurve".to_string()))
        .chain(s.config.curves.iter().map(|c| (Some(c.id), c.name.clone())))
        .collect();
    let paused = s.config.settings.paused;
    let boost = s.config.settings.boost;
    let curve_values = s.curve_values.clone();
    let Some(ctl) = s.config.control_mut(&info.id) else {
        return;
    };
    let active = ctl.enabled && !paused;

    widgets::card(ui, pal, Glass::default(), w, 330.0, |ui| {
        // Kopf: Symbol, Name, Schalter.
        ui.horizontal(|ui| {
            let (ic, _) = ui.allocate_exact_size(vec2(46.0, 46.0), Sense::hover());
            let painter = ui.painter();
            let tint = if active { pal.blue } else { pal.text3 };
            painter.circle_filled(ic.center(), 23.0, alpha(tint, 0.2));
            widgets::fan_glyph(
                painter,
                ic.center(),
                14.0,
                view.angle(info.paired_fan.as_deref()),
                tint,
            );
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.add(
                    egui::TextEdit::singleline(&mut ctl.name)
                        .font(font(17.0, W::Semibold))
                        .text_color(pal.text)
                        .frame(egui::Frame::NONE)
                        .desired_width(w - 190.0),
                )
                .on_hover_text("Zum Umbenennen klicken");
                widgets::caption(ui, pal, &format!("{} · {}", info.chip, info.id));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                widgets::toggle(ui, pal, &mut ctl.enabled, "Software-Steuerung")
                    .on_hover_text("Aus: Das BIOS regelt diesen Lüfter");
            });
        });

        // Große Zahl und Verlauf.
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let shown = ui.ctx().animate_value_with_time(
                Id::unique(("ctl_out", &info.id)),
                out.percent,
                0.5,
            );
            ui.label(
                egui::RichText::new(format!("{} %", fmt_num(shown, 0)))
                    .font(font(40.0, W::Display))
                    .color(pal.text),
            );
            ui.vertical(|ui| {
                ui.add_space(8.0);
                ui.spacing_mut().item_spacing.y = 2.0;
                let rpm_text = match rpm {
                    Some(r) if r > 0.0 => fmt_rpm(r),
                    Some(_) => "Lüfter steht".into(),
                    None => "keine Drehzahl".into(),
                };
                ui.label(
                    egui::RichText::new(rpm_text)
                        .font(font(14.0, W::Semibold))
                        .color(pal.text2),
                );
                let state = if !ctl.enabled {
                    "BIOS regelt".to_string()
                } else if paused {
                    "pausiert – BIOS regelt".to_string()
                } else if boost {
                    "Boost".to_string()
                } else if (out.target - out.percent).abs() > 0.5 {
                    format!("→ Ziel {} %", fmt_num(out.target, 0))
                } else {
                    "stabil".to_string()
                };
                ui.label(
                    egui::RichText::new(state)
                        .font(font(13.0, W::Regular))
                        .color(pal.text3),
                );
            });
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::hover());
            widgets::sparkline(
                ui.painter(),
                r.shrink2(vec2(6.0, 4.0)),
                &history,
                pal.blue,
                10.0,
            );
        });
        ui.add_space(4.0);

        ui.add_enabled_ui(ctl.enabled, |ui| {
            let mut mode = usize::from(ctl.mode == ControlMode::Curve);
            let seg = widgets::segmented(
                ui,
                pal,
                Id::unique(("mode", &info.id)),
                &mut mode,
                &["Manuell", "Kurve"],
                ui.available_width(),
            );
            if seg.changed() {
                ctl.mode = if mode == 1 {
                    ControlMode::Curve
                } else {
                    ControlMode::Manual
                };
            }
            ui.add_space(4.0);
            match ctl.mode {
                ControlMode::Manual => {
                    widgets::labeled_slider(
                        ui,
                        pal,
                        "Leistung",
                        &mut ctl.manual,
                        (0.0, 100.0),
                        "%",
                        pal.blue,
                    );
                }
                ControlMode::Curve => {
                    let label = curves
                        .iter()
                        .find(|(id, _)| *id == ctl.curve)
                        .map_or_else(|| "Keine Kurve".into(), |(_, n)| n.clone());
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [118.0, 30.0],
                            egui::Label::new(
                                egui::RichText::new("Kurve")
                                    .font(font(14.0, W::Regular))
                                    .color(pal.text2),
                            ),
                        );
                        let mut sel = ctl.curve;
                        if widgets::picker(ui, pal, &label, &curves, &mut sel, ui.available_width())
                        {
                            ctl.curve = sel;
                        }
                    });
                    let value = ctl.curve.and_then(|c| curve_values.get(&c)).copied();
                    let text = match value {
                        Some(v) => format!(
                            "Kurve liefert {} % · Offset {} % · Minimum {} %",
                            fmt_num(v, 0),
                            fmt_num(ctl.offset, 0),
                            fmt_num(ctl.min_percent, 0)
                        ),
                        None => "Ohne gültige Kurve regelt das BIOS".into(),
                    };
                    widgets::caption(ui, pal, &text);
                }
            }
            if active && let Some(err) = &out.error {
                ui.label(
                    egui::RichText::new(err)
                        .font(font(13.0, W::Semibold))
                        .color(pal.red),
                );
            }
            ui.add_space(2.0);
            widgets::disclosure(
                ui,
                pal,
                Id::unique(("fine", &info.id)),
                "Feinabstimmung",
                |ui| {
                    widgets::labeled_slider(
                        ui,
                        pal,
                        "Anstieg",
                        &mut ctl.step_up,
                        (0.0, 50.0),
                        "%/s",
                        pal.orange,
                    );
                    widgets::labeled_slider(
                        ui,
                        pal,
                        "Abfall",
                        &mut ctl.step_down,
                        (0.0, 50.0),
                        "%/s",
                        pal.teal,
                    );
                    widgets::labeled_slider(
                        ui,
                        pal,
                        "Minimum",
                        &mut ctl.min_percent,
                        (0.0, 100.0),
                        "%",
                        pal.blue,
                    );
                    widgets::labeled_slider(
                        ui,
                        pal,
                        "Aus unter",
                        &mut ctl.off_below,
                        (0.0, 60.0),
                        "%",
                        pal.indigo,
                    );
                    widgets::labeled_slider(
                        ui,
                        pal,
                        "Offset",
                        &mut ctl.offset,
                        (-30.0, 30.0),
                        "%",
                        pal.purple,
                    );
                    widgets::caption(
                        ui,
                        pal,
                        "Anstieg/Abfall 0 = sofort · Aus unter 0 = Lüfter läuft immer",
                    );
                },
            );
        });
    });
}
