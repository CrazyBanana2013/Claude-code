//! Oberfläche: Hintergrund, Kopfzeile, schwebende Tab-Leiste und Seiten.

mod controls;
mod curves;
mod glass;
mod overview;
mod settings;
mod setup;
mod theme;
mod widgets;

use crate::curve::CurveId;
use crate::engine::{self, Engine, Shared};
use eframe::egui::{self, Align2, Color32, Id, Rect, Sense, pos2, vec2};
use glass::Glass;
use std::collections::HashMap;
use std::f32::consts::TAU;
use std::time::Duration;
use theme::{Palette, W, alpha, font};
use widgets::Icon;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Overview,
    Controls,
    Curves,
    Sensors,
    Settings,
}

impl Tab {
    const ALL: [Tab; 5] = [
        Tab::Overview,
        Tab::Controls,
        Tab::Curves,
        Tab::Sensors,
        Tab::Settings,
    ];

    fn label(self) -> &'static str {
        match self {
            Tab::Overview => "Übersicht",
            Tab::Controls => "Lüfter",
            Tab::Curves => "Kurven",
            Tab::Sensors => "Sensoren",
            Tab::Settings => "Einstellungen",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Tab::Overview => Icon::Grid,
            Tab::Controls => Icon::Fan,
            Tab::Curves => Icon::Curve,
            Tab::Sensors => Icon::Thermo,
            Tab::Settings => Icon::Gear,
        }
    }

    pub fn from_name(name: &str) -> Option<Tab> {
        Tab::ALL.into_iter().find(|t| {
            t.label().to_lowercase() == name.to_lowercase()
                || format!("{t:?}").eq_ignore_ascii_case(name)
        })
    }
}

/// Zustand der Ansicht, der nicht gespeichert wird.
pub struct View {
    pub tab: Tab,
    /// Drehwinkel der animierten Lüftersymbole je Drehzahlsensor.
    pub angles: HashMap<String, f32>,
    pub selected_curve: Option<CurveId>,
    pub time: f32,
}

impl View {
    pub fn angle(&self, fan_id: Option<&str>) -> f32 {
        fan_id
            .and_then(|id| self.angles.get(id))
            .copied()
            .unwrap_or(0.0)
    }
}

pub struct App {
    engine: Engine,
    view: View,
    pal: Palette,
    applied_dark: Option<bool>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, engine: Engine, tab: Tab) -> Self {
        theme::install_fonts(&cc.egui_ctx);
        Self {
            engine,
            view: View {
                tab,
                angles: HashMap::new(),
                selected_curve: None,
                time: 0.0,
            },
            pal: Palette::dark(),
            applied_dark: None,
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let shared = self.engine.shared.clone();
        let mut s = engine::lock(&shared);

        let dark = s.config.settings.dark;
        if self.applied_dark != Some(dark) {
            self.pal = Palette::get(dark);
            theme::apply_style(&ctx, &self.pal);
            self.applied_dark = Some(dark);
        }
        let pal = self.pal;
        let anim = s.config.settings.animations;
        let (time, dt) = ctx.input(|i| (i.time as f32, i.stable_dt.min(0.1)));
        self.view.time = time;
        if anim {
            for f in &s.snapshot.fans {
                let a = self.view.angles.entry(f.id.clone()).or_insert(0.0);
                *a = (*a + f.rpm / 1000.0 * TAU * dt) % TAU;
            }
        }

        let full = ui.max_rect();
        glass::background(ui.painter(), full, &pal, if anim { time } else { 0.0 });

        let before = s.config.clone();
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let avail = ui.available_width();
                let width = (avail - 64.0).clamp(320.0, 1180.0);
                ui.add_space(30.0);
                ui.horizontal(|ui| {
                    ui.add_space(((avail - width) * 0.5).max(0.0));
                    ui.vertical(|ui| {
                        ui.set_width(width);
                        header(ui, &pal, &s, self.view.tab);
                        ui.add_space(14.0);
                        match self.view.tab {
                            Tab::Overview => overview::page(ui, &pal, &mut s, &mut self.view),
                            Tab::Controls => controls::page(ui, &pal, &mut s, &self.view),
                            Tab::Curves => curves::page(ui, &pal, &mut s, &mut self.view),
                            Tab::Sensors => settings::sensors_page(ui, &pal, &s, &self.view),
                            Tab::Settings => settings::settings_page(ui, &pal, &mut s),
                        }
                        ui.add_space(130.0);
                    });
                });
            });
        if s.config != before {
            s.dirty = true;
        }
        drop(s);

        tab_bar(&ctx, &pal, &mut self.view.tab);

        if anim {
            ctx.request_repaint_after(Duration::from_millis(33));
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.engine.shutdown();
    }
}

fn header(ui: &mut egui::Ui, pal: &Palette, s: &Shared, tab: Tab) {
    let controlled = s
        .snapshot
        .controls
        .iter()
        .filter(|c| s.config.control(&c.id).is_some_and(|x| x.enabled))
        .count();
    let subtitle = match tab {
        Tab::Overview => format!(
            "{} Sensoren · {} Lüfter · {} von {} Ausgängen gesteuert",
            s.snapshot.temps.len(),
            s.snapshot.fans.len(),
            controlled,
            s.snapshot.controls.len()
        ),
        Tab::Controls => "Jeder Ausgang folgt einer Kurve oder einem festen Wert".into(),
        Tab::Curves => "Temperaturen in Lüfterleistung übersetzen".into(),
        Tab::Sensors => "Live-Werte der letzten zweieinhalb Minuten".into(),
        Tab::Settings => "Darstellung, Regelung und Hardware".into(),
    };
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(
                egui::RichText::new(tab.label())
                    .font(font(38.0, W::Display))
                    .color(pal.text),
            );
            ui.label(
                egui::RichText::new(subtitle)
                    .font(font(15.0, W::Regular))
                    .color(pal.text2),
            );
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            status_pill(ui, pal, s);
        });
    });
}

fn status_pill(ui: &mut egui::Ui, pal: &Palette, s: &Shared) {
    let has_error = s.outputs.values().any(|o| o.error.is_some()) || s.save_error.is_some();
    let (dot, text) = if s.hw_status.is_some() {
        (pal.red, format!("Nicht verbunden · {}", s.backend))
    } else if s.config.settings.boost {
        (pal.orange, format!("Boost aktiv · {}", s.backend))
    } else if s.config.settings.paused {
        (pal.indigo, format!("Pausiert · {}", s.backend))
    } else if has_error {
        (pal.red, format!("Achtung · {}", s.backend))
    } else {
        (if s.demo { pal.teal } else { pal.green }, s.backend.clone())
    };
    let galley = ui
        .painter()
        .layout_no_wrap(text, font(13.5, W::Semibold), pal.text);
    let size = vec2(galley.size().x + 44.0, 34.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    glass::glass(
        painter,
        rect,
        17.0,
        pal,
        Glass {
            lens: 8.0,
            ..Glass::default()
        },
    );
    painter.circle_filled(pos2(rect.left() + 18.0, rect.center().y), 4.5, dot);
    painter.circle_filled(
        pos2(rect.left() + 18.0, rect.center().y),
        8.0,
        alpha(dot, 0.25),
    );
    painter.galley(
        pos2(rect.left() + 30.0, rect.center().y - galley.size().y * 0.5),
        galley,
        pal.text,
    );
}

/// Schwebende Tab-Leiste aus Glas mit gleitender Linse für den aktiven Tab.
fn tab_bar(ctx: &egui::Context, pal: &Palette, tab: &mut Tab) {
    let item = vec2(104.0, 58.0);
    let pad = 6.0;
    let size = vec2(
        item.x * Tab::ALL.len() as f32 + 2.0 * pad,
        item.y + 2.0 * pad,
    );
    egui::Area::new(Id::unique("tab_bar"))
        .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -22.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let painter = ui.painter();
            // Ohne echten Weichzeichner: eine milchige Grundschicht dämpft den
            // darunter scrollenden Inhalt, wie es mattes Glas tun würde.
            let frost = if pal.dark {
                alpha(pal.base, 0.82)
            } else {
                alpha(Color32::from_rgb(244, 247, 252), 0.8)
            };
            painter.rect_filled(rect, size.y * 0.5, frost);
            let g = Glass {
                density: if pal.dark { 1.6 } else { 1.25 },
                lens: 18.0,
                ..Glass::default()
            };
            glass::glass(painter, rect, size.y * 0.5, pal, g);

            let idx = Tab::ALL.iter().position(|t| t == tab).unwrap_or(0) as f32;
            let pos = ctx.animate_value_with_time(Id::unique("tab_lens"), idx, 0.28);
            let lens = Rect::from_min_size(
                pos2(rect.left() + pad + pos * item.x, rect.top() + pad),
                item,
            );
            let lens_fill = if pal.dark {
                alpha(Color32::WHITE, 0.12)
            } else {
                alpha(Color32::WHITE, 0.7)
            };
            painter.rect_filled(lens, item.y * 0.5, lens_fill);
            glass::rim(painter, lens, item.y * 0.5, pal, 0.9);

            for (i, t) in Tab::ALL.iter().enumerate() {
                let r = Rect::from_min_size(
                    pos2(rect.left() + pad + i as f32 * item.x, rect.top() + pad),
                    item,
                );
                let resp = ui.interact(r, Id::unique(("tab", i)), Sense::click());
                if resp.hovered() {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if resp.clicked() {
                    *tab = *t;
                }
                let active = *t == *tab;
                let color = if active { pal.blue } else { pal.text };
                widgets::icon_paint(
                    painter,
                    Rect::from_center_size(pos2(r.center().x, r.top() + 21.0), vec2(20.0, 20.0)),
                    t.icon(),
                    color,
                );
                painter.text(
                    pos2(r.center().x, r.bottom() - 13.0),
                    Align2::CENTER_CENTER,
                    t.label(),
                    font(11.5, W::Semibold),
                    color,
                );
            }
        });
}
