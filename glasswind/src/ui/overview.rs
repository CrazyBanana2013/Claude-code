//! Übersicht: große Temperaturanzeigen und Schnellsteuerung im Stil eines
//! Kontrollzentrums.

use super::View;
use super::glass::Glass;
use super::theme::{Palette, W, alpha, font};
use super::widgets::{self, Icon, fmt_num, fmt_rpm, fmt_temp};
use crate::config::ControlMode;
use crate::engine::Shared;
use eframe::egui::{self, Align2, Rect, Sense, Ui, pos2, vec2};

pub fn page(ui: &mut Ui, pal: &Palette, s: &mut Shared, view: &mut View) {
    if s.hw_status.is_some() {
        super::setup::lhm_card(ui, pal, s);
        if s.snapshot.temps.is_empty() {
            return;
        }
        ui.add_space(18.0);
    }
    hero_row(ui, pal, s, view);
    ui.add_space(18.0);
    widgets::section_title(ui, pal, "Schnellsteuerung");
    quick_controls(ui, pal, s, view);
    ui.add_space(18.0);
    widgets::section_title(ui, pal, "Temperaturen");
    temp_tiles(ui, pal, s);
}

/// Die zwei wichtigsten Temperaturen plus eine Lüfterliste.
fn hero_row(ui: &mut Ui, pal: &Palette, s: &Shared, view: &View) {
    // Schlüssel in Rangfolge: „Tctl“ schlägt den CPU-Fühler des Mainboards.
    let pick = |keys: &[&str]| {
        keys.iter().find_map(|k| {
            s.snapshot
                .temps
                .iter()
                .find(|t| format!("{} {}", t.id, t.label).to_lowercase().contains(k))
                .cloned()
        })
    };
    let cpu =
        pick(&["package", "tctl", "tdie", "cpu"]).or_else(|| s.snapshot.temps.first().cloned());
    let gpu = pick(&["gpu", "edge", "junction"]).or_else(|| s.snapshot.temps.get(1).cloned());
    let heroes: Vec<_> = [cpu, gpu].into_iter().flatten().collect();

    widgets::grid(ui, heroes.len() + 1, 300.0, 18.0, |ui, i, w| {
        if let Some(t) = heroes.get(i) {
            widgets::card(ui, pal, Glass::default(), w, 300.0, |ui| {
                let shown = ui.ctx().animate_value_with_time(
                    ui.scope_id().with(("hero", &t.id)),
                    t.value,
                    0.6,
                );
                ui.label(
                    egui::RichText::new(&t.label)
                        .font(font(17.0, W::Semibold))
                        .color(pal.text),
                );
                widgets::caption(ui, pal, &t.chip);
                let (rect, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 170.0), Sense::hover());
                let painter = ui.painter();
                let c = pos2(rect.center().x, rect.center().y + 6.0);
                let color = pal.temp_color(shown);
                widgets::ring_gauge(painter, pal, c, 66.0, 13.0, (shown - 20.0) / 80.0, color);
                painter.text(
                    c - vec2(0.0, 6.0),
                    Align2::CENTER_CENTER,
                    fmt_num(shown, 0),
                    font(46.0, W::Display),
                    pal.text,
                );
                painter.text(
                    c + vec2(0.0, 26.0),
                    Align2::CENTER_CENTER,
                    "°C",
                    font(15.0, W::Semibold),
                    pal.text2,
                );
                if let Some(h) = s.history(&t.id) {
                    let v: Vec<f32> = h.iter().copied().collect();
                    let (r, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
                    widgets::sparkline(ui.painter(), r, &v, color, 6.0);
                }
            });
        } else {
            fans_card(ui, pal, s, view, w);
        }
    });
}

fn fans_card(ui: &mut Ui, pal: &Palette, s: &Shared, view: &View, w: f32) {
    widgets::card(ui, pal, Glass::default(), w, 300.0, |ui| {
        ui.label(
            egui::RichText::new("Lüfter")
                .font(font(17.0, W::Semibold))
                .color(pal.text),
        );
        widgets::caption(ui, pal, "Drehzahl und Leistung");
        ui.add_space(4.0);
        for f in &s.snapshot.fans {
            let control = s
                .snapshot
                .controls
                .iter()
                .find(|c| c.paired_fan.as_deref() == Some(&f.id));
            let percent = control
                .and_then(|c| s.outputs.get(&c.id))
                .map(|o| o.percent);
            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
            let painter = ui.painter();
            let ic = pos2(row.left() + 16.0, row.center().y);
            painter.circle_filled(
                ic,
                16.0,
                alpha(pal.blue, if f.rpm > 0.0 { 0.22 } else { 0.08 }),
            );
            widgets::fan_glyph(
                painter,
                ic,
                10.0,
                view.angle(Some(&f.id)),
                if f.rpm > 0.0 { pal.blue } else { pal.text3 },
            );
            painter.text(
                pos2(row.left() + 42.0, row.center().y - 7.0),
                Align2::LEFT_CENTER,
                &f.label,
                font(14.0, W::Semibold),
                pal.text,
            );
            let rpm = if f.rpm > 0.0 {
                fmt_rpm(f.rpm)
            } else {
                "steht".into()
            };
            painter.text(
                pos2(row.right(), row.center().y - 7.0),
                Align2::RIGHT_CENTER,
                rpm,
                font(13.5, W::Regular),
                pal.text2,
            );
            // Dünner Balken mit der Leistung des zugehörigen Ausgangs.
            let bar = Rect::from_min_max(
                pos2(row.left() + 42.0, row.center().y + 8.0),
                pos2(row.right(), row.center().y + 12.0),
            );
            painter.rect_filled(bar, 2.0, pal.track);
            if let Some(p) = percent {
                let fill = Rect::from_min_max(
                    bar.min,
                    pos2(bar.left() + bar.width() * p / 100.0, bar.max.y),
                );
                painter.rect_filled(fill, 2.0, pal.blue);
            }
        }
    });
}

/// Runde Schalter und hohe Regler wie im Kontrollzentrum.
fn quick_controls(ui: &mut Ui, pal: &Palette, s: &mut Shared, view: &View) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(14.0, 14.0);
        let st = &mut s.config.settings;
        if widgets::round_toggle(ui, pal, st.boost, pal.orange, Icon::Bolt, "Boost")
            .on_hover_text("Alle gesteuerten Lüfter sofort auf 100 %")
            .clicked()
        {
            st.boost = !st.boost;
        }
        if widgets::round_toggle(ui, pal, st.paused, pal.indigo, Icon::Pause, "Pausieren")
            .on_hover_text("Steuerung anhalten – das BIOS übernimmt")
            .clicked()
        {
            st.paused = !st.paused;
        }
        if widgets::round_toggle(ui, pal, st.dark, pal.blue, Icon::Contrast, "Dunkel").clicked() {
            st.dark = !st.dark;
        }
        if widgets::round_toggle(
            ui,
            pal,
            st.animations,
            pal.purple,
            Icon::Sparkle,
            "Animation",
        )
        .clicked()
        {
            st.animations = !st.animations;
        }
        ui.add_space(10.0);

        let ids: Vec<(String, Option<String>, String)> = s
            .snapshot
            .controls
            .iter()
            .map(|c| (c.id.clone(), c.paired_fan.clone(), c.label.clone()))
            .collect();
        for (id, fan, label) in ids {
            let out = s.outputs.get(&id).map_or(0.0, |o| o.percent);
            let boost = s.config.settings.boost;
            let paused = s.config.settings.paused;
            let Some(ctl) = s.config.control_mut(&id) else {
                continue;
            };
            let active = ctl.enabled && !paused;
            let mut v = if active && ctl.mode == ControlMode::Manual && !boost {
                ctl.manual
            } else {
                out
            };
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                let resp = widgets::level_tile(
                    ui,
                    pal,
                    &mut v,
                    vec2(88.0, 206.0),
                    pal.blue,
                    view.angle(fan.as_deref()),
                    active,
                );
                let resp = resp.on_hover_text("Ziehen stellt den Lüfter auf einen festen Wert");
                if resp.changed() {
                    ctl.enabled = true;
                    ctl.mode = ControlMode::Manual;
                    ctl.manual = v.round();
                }
                let name = if ctl.name.is_empty() {
                    &label
                } else {
                    &ctl.name
                };
                let mode = if !active {
                    "BIOS"
                } else if ctl.mode == ControlMode::Manual {
                    "Manuell"
                } else {
                    "Kurve"
                };
                ui.allocate_ui(vec2(88.0, 34.0), |ui| {
                    ui.vertical_centered(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(name)
                                    .font(font(12.5, W::Semibold))
                                    .color(pal.text),
                            )
                            .truncate(),
                        );
                        ui.label(
                            egui::RichText::new(mode)
                                .font(font(11.5, W::Regular))
                                .color(pal.text2),
                        );
                    });
                });
            });
        }
    });
}

fn temp_tiles(ui: &mut Ui, pal: &Palette, s: &Shared) {
    let temps = s.snapshot.temps.clone();
    widgets::grid(ui, temps.len(), 200.0, 14.0, |ui, i, w| {
        let t = &temps[i];
        let g = Glass {
            lens: 10.0,
            ..Glass::default()
        };
        widgets::card(ui, pal, g, w, 120.0, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.label(
                egui::RichText::new(&t.label)
                    .font(font(13.5, W::Semibold))
                    .color(pal.text2),
            );
            let color = pal.temp_color(t.value);
            ui.label(
                egui::RichText::new(fmt_temp(t.value))
                    .font(font(26.0, W::Display))
                    .color(pal.text),
            );
            if let Some(h) = s.history(&t.id) {
                let v: Vec<f32> = h.iter().rev().take(60).rev().copied().collect();
                let (r, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
                widgets::sparkline(ui.painter(), r, &v, color, 4.0);
            }
        });
    });
}
