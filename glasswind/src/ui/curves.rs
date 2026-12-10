//! Kurven-Seite: Liste aller Kurven und Editor mit ziehbaren Punkten.

use super::View;
use super::glass::{self, Glass};
use super::theme::{Palette, W, alpha, fade, font};
use super::widgets::{self, Icon, fmt_num, fmt_temp};
use crate::curve::{self, Curve, CurveId, CurveKind, KindTag, MixFn, Point};
use crate::engine::Shared;
use eframe::egui::{
    self, Align2, Color32, Id, Pos2, Rect, Sense, Stroke, Ui, epaint::PathShape, pos2, vec2,
};

const T_MIN: f32 = 20.0;
const T_MAX: f32 = 100.0;

pub fn page(ui: &mut Ui, pal: &Palette, s: &mut Shared, view: &mut View) {
    if view
        .selected_curve
        .is_none_or(|id| s.config.curve(id).is_none())
    {
        view.selected_curve = s.config.curves.first().map(|c| c.id);
    }
    let avail = ui.available_width();
    let wide = avail > 900.0;
    let list_w = if wide { 330.0 } else { avail };
    let gap = 18.0;
    if wide {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.vertical(|ui| list(ui, pal, s, view, list_w));
            ui.vertical(|ui| editor(ui, pal, s, view, avail - list_w - gap));
        });
    } else {
        list(ui, pal, s, view, list_w);
        ui.add_space(gap);
        editor(ui, pal, s, view, avail);
    }
}

fn kind_icon(tag: KindTag) -> Icon {
    match tag {
        KindTag::Graph | KindTag::Linear => Icon::Curve,
        KindTag::Flat => Icon::Pause,
        KindTag::Trigger => Icon::Bolt,
        KindTag::Mix => Icon::Sparkle,
    }
}

fn list(ui: &mut Ui, pal: &Palette, s: &mut Shared, view: &mut View, w: f32) {
    widgets::card(ui, pal, Glass::default(), w, 200.0, |ui| {
        ui.label(
            egui::RichText::new("Alle Kurven")
                .font(font(17.0, W::Semibold))
                .color(pal.text),
        );
        ui.add_space(4.0);
        for c in &s.config.curves {
            let selected = view.selected_curve == Some(c.id);
            let (row, resp) =
                ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::click());
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if resp.clicked() {
                view.selected_curve = Some(c.id);
            }
            let painter = ui.painter();
            let hover = ui
                .ctx()
                .animate_bool_with_time(resp.id, resp.hovered(), 0.15);
            if selected {
                painter.rect_filled(
                    row,
                    16.0,
                    alpha(pal.blue, if pal.dark { 0.35 } else { 0.22 }),
                );
                glass::rim(painter, row, 16.0, pal, 0.7);
            } else if hover > 0.0 {
                painter.rect_filled(row, 16.0, fade(pal.track, hover));
            }
            let ic = pos2(row.left() + 24.0, row.center().y);
            painter.circle_filled(ic, 15.0, alpha(pal.blue, 0.18));
            widgets::icon_paint(
                painter,
                Rect::from_center_size(ic, vec2(15.0, 15.0)),
                kind_icon(c.kind.tag()),
                pal.blue,
            );
            painter.text(
                pos2(row.left() + 50.0, row.center().y - 8.0),
                Align2::LEFT_CENTER,
                &c.name,
                font(14.5, W::Semibold),
                pal.text,
            );
            painter.text(
                pos2(row.left() + 50.0, row.center().y + 10.0),
                Align2::LEFT_CENTER,
                c.kind.tag().label(),
                font(12.5, W::Regular),
                pal.text2,
            );
            let value = s
                .curve_values
                .get(&c.id)
                .map_or("–".into(), |v| format!("{} %", fmt_num(*v, 0)));
            painter.text(
                pos2(row.right() - 14.0, row.center().y),
                Align2::RIGHT_CENTER,
                value,
                font(15.0, W::Semibold),
                pal.text,
            );
        }
        ui.add_space(6.0);
        let resp = widgets::glass_button(ui, pal, "Neue Kurve", Some(Icon::Plus), Some(pal.blue));
        egui::Popup::menu(&resp).show(|ui| {
            ui.set_min_width(200.0);
            for tag in KindTag::ALL {
                if ui
                    .button(egui::RichText::new(tag.label()).font(font(14.0, W::Regular)))
                    .clicked()
                {
                    let sensor = s
                        .snapshot
                        .temps
                        .first()
                        .map(|t| t.id.clone())
                        .unwrap_or_default();
                    let id = s.config.next_curve_id();
                    s.config.curves.push(Curve {
                        id,
                        name: format!("{} {}", tag.label(), id),
                        kind: CurveKind::default_for(tag, &sensor),
                        hysteresis: 0.0,
                    });
                    view.selected_curve = Some(id);
                }
            }
        });
    });
}

fn editor(ui: &mut Ui, pal: &Palette, s: &mut Shared, view: &mut View, w: f32) {
    let Some(id) = view.selected_curve else {
        widgets::card(ui, pal, Glass::default(), w, 200.0, |ui| {
            widgets::caption(ui, pal, "Lege links eine Kurve an.");
        });
        return;
    };
    let temps = s.temps_map();
    let sensors: Vec<(String, String)> = s
        .snapshot
        .temps
        .iter()
        .map(|t| (t.id.clone(), format!("{} · {}", t.label, t.chip)))
        .collect();
    let others: Vec<(CurveId, String)> = s
        .config
        .curves
        .iter()
        .filter(|c| c.id != id)
        .map(|c| (c.id, c.name.clone()))
        .collect();
    let used_by: Vec<String> = s
        .config
        .controls
        .iter()
        .filter(|c| c.curve == Some(id))
        .map(|c| c.name.clone())
        .collect();
    let value = s.curve_values.get(&id).copied();
    let mut delete = false;

    let Some(curve) = s.config.curves.iter_mut().find(|c| c.id == id) else {
        return;
    };
    widgets::card(ui, pal, Glass::default(), w, 460.0, |ui| {
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut curve.name)
                    .font(font(24.0, W::Bold))
                    .text_color(pal.text)
                    .frame(egui::Frame::NONE)
                    .desired_width(w - 110.0),
            )
            .on_hover_text("Zum Umbenennen klicken");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::icon_button(ui, pal, Icon::Trash, pal.red, "Kurve löschen").clicked() {
                    delete = true;
                }
            });
        });
        let used = if used_by.is_empty() {
            "von keinem Lüfter verwendet".to_string()
        } else {
            format!("verwendet von {}", used_by.join(", "))
        };
        widgets::caption(ui, pal, &used);
        ui.add_space(8.0);

        // Typ wechseln: neue Standardwerte, Sensor bleibt erhalten.
        let tags = KindTag::ALL;
        let labels: Vec<&str> = tags.iter().map(|t| t.label()).collect();
        let mut idx = tags
            .iter()
            .position(|t| *t == curve.kind.tag())
            .unwrap_or(0);
        if widgets::segmented(
            ui,
            pal,
            Id::unique(("kind", id)),
            &mut idx,
            &labels,
            ui.available_width(),
        )
        .changed()
        {
            let sensor = curve
                .kind
                .sensor()
                .map(str::to_owned)
                .or_else(|| sensors.first().map(|s| s.0.clone()))
                .unwrap_or_default();
            curve.kind = CurveKind::default_for(tags[idx], &sensor);
        }
        ui.add_space(6.0);

        let current_temp = curve.kind.sensor().and_then(|sid| temps.get(sid)).copied();
        if let Some(sensor) = curve.kind.sensor_mut() {
            ui.horizontal(|ui| {
                ui.add_sized(
                    [118.0, 30.0],
                    egui::Label::new(
                        egui::RichText::new("Sensor")
                            .font(font(14.0, W::Regular))
                            .color(pal.text2),
                    ),
                );
                let label = sensors
                    .iter()
                    .find(|(sid, _)| sid == sensor)
                    .map_or_else(|| format!("{sensor} (fehlt)"), |(_, l)| l.clone());
                let mut sel = sensor.clone();
                if widgets::picker(ui, pal, &label, &sensors, &mut sel, ui.available_width()) {
                    *sensor = sel;
                }
            });
            if !matches!(curve.kind, CurveKind::Trigger { .. }) {
                widgets::labeled_slider(
                    ui,
                    pal,
                    "Hysterese",
                    &mut curve.hysteresis,
                    (0.0, 10.0),
                    "°C",
                    pal.teal,
                );
            }
        }
        ui.add_space(4.0);

        let live = current_temp.zip(value);
        match &mut curve.kind {
            CurveKind::Graph { points, .. } => {
                chart(
                    ui,
                    pal,
                    Id::unique(("chart", id)),
                    ChartKind::Points(points),
                    live,
                );
                widgets::caption(
                    ui,
                    pal,
                    "Punkte ziehen · Doppelklick fügt einen Punkt hinzu · Rechtsklick entfernt ihn",
                );
            }
            CurveKind::Linear {
                t_min,
                t_max,
                p_min,
                p_max,
                ..
            } => {
                let mut pts = vec![Point::new(*t_min, *p_min), Point::new(*t_max, *p_max)];
                chart(
                    ui,
                    pal,
                    Id::unique(("chart", id)),
                    ChartKind::Fixed(&mut pts),
                    live,
                );
                (*t_min, *p_min, *t_max, *p_max) =
                    (pts[0].t, pts[0].p, pts[1].t.max(pts[0].t + 1.0), pts[1].p);
                widgets::caption(
                    ui,
                    pal,
                    "Start- und Endpunkt ziehen – dazwischen steigt die Leistung linear",
                );
            }
            CurveKind::Flat { percent } => {
                widgets::labeled_slider(ui, pal, "Leistung", percent, (0.0, 100.0), "%", pal.blue);
            }
            CurveKind::Trigger {
                idle_temp,
                load_temp,
                idle_percent,
                load_percent,
                ..
            } => {
                widgets::labeled_slider(
                    ui,
                    pal,
                    "Leerlauf bis",
                    idle_temp,
                    (20.0, 100.0),
                    "°C",
                    pal.teal,
                );
                widgets::labeled_slider(
                    ui,
                    pal,
                    "Last ab",
                    load_temp,
                    (20.0, 100.0),
                    "°C",
                    pal.orange,
                );
                if *load_temp < *idle_temp + 1.0 {
                    *load_temp = (*idle_temp + 1.0).min(100.0);
                }
                widgets::labeled_slider(
                    ui,
                    pal,
                    "Leerlauf",
                    idle_percent,
                    (0.0, 100.0),
                    "%",
                    pal.blue,
                );
                widgets::labeled_slider(ui, pal, "Last", load_percent, (0.0, 100.0), "%", pal.blue);
                let mut pts = vec![
                    Point::new(*load_temp - 0.01, *idle_percent),
                    Point::new(*load_temp, *load_percent),
                ];
                chart(
                    ui,
                    pal,
                    Id::unique(("chart", id)),
                    ChartKind::Preview(&mut pts),
                    live,
                );
                widgets::caption(
                    ui,
                    pal,
                    "Schaltet erst über „Last ab“ hoch und erst unter „Leerlauf bis“ wieder herunter",
                );
            }
            CurveKind::Mix { curves, func } => {
                let mut fi = MixFn::ALL.iter().position(|f| f == func).unwrap_or(0);
                let labels: Vec<&str> = MixFn::ALL.iter().map(|f| f.label()).collect();
                if widgets::segmented(
                    ui,
                    pal,
                    Id::unique(("mix", id)),
                    &mut fi,
                    &labels,
                    ui.available_width(),
                )
                .changed()
                {
                    *func = MixFn::ALL[fi];
                }
                ui.add_space(6.0);
                if others.is_empty() {
                    widgets::caption(ui, pal, "Lege zuerst weitere Kurven an.");
                }
                for (oid, name) in &others {
                    let mut on = curves.contains(oid);
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(name)
                                .font(font(15.0, W::Regular))
                                .color(pal.text),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if widgets::toggle(ui, pal, &mut on, name).changed() {
                                if on {
                                    curves.push(*oid);
                                } else {
                                    curves.retain(|c| c != oid);
                                }
                            }
                        });
                    });
                }
            }
        }

        ui.add_space(6.0);
        let status = match (current_temp, value) {
            (Some(t), Some(v)) => format!("Aktuell {} → {} %", fmt_temp(t), fmt_num(v, 0)),
            (None, Some(v)) => format!("Aktuell {} %", fmt_num(v, 0)),
            _ => "Kein aktueller Wert – Sensor oder Eingangskurven fehlen".into(),
        };
        ui.label(
            egui::RichText::new(status)
                .font(font(15.0, W::Semibold))
                .color(pal.text),
        );
    });

    if delete {
        s.config.remove_curve(id);
        view.selected_curve = s.config.curves.first().map(|c| c.id);
    }
}

enum ChartKind<'a> {
    /// Frei editierbar: Punkte ziehen, hinzufügen, entfernen.
    Points(&'a mut Vec<Point>),
    /// Feste Anzahl ziehbarer Punkte.
    Fixed(&'a mut Vec<Point>),
    /// Nur Anzeige.
    Preview(&'a mut Vec<Point>),
}

/// Diagramm Temperatur → Leistung mit Raster, Fläche und Live-Markierung.
fn chart(ui: &mut Ui, pal: &Palette, id: Id, kind: ChartKind<'_>, live: Option<(f32, f32)>) {
    let height = 300.0;
    let (rect, resp) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click_and_drag());
    let plot = Rect::from_min_max(rect.min + vec2(44.0, 10.0), rect.max - vec2(12.0, 30.0));
    let to_screen = |p: Point| {
        pos2(
            plot.left() + (p.t - T_MIN) / (T_MAX - T_MIN) * plot.width(),
            plot.bottom() - p.p / 100.0 * plot.height(),
        )
    };
    let from_screen = |q: Pos2| Point {
        t: (T_MIN + (q.x - plot.left()) / plot.width() * (T_MAX - T_MIN))
            .round()
            .clamp(T_MIN, T_MAX),
        p: ((plot.bottom() - q.y) / plot.height() * 100.0)
            .round()
            .clamp(0.0, 100.0),
    };

    let (points, editable, free) = match kind {
        ChartKind::Points(p) => (p, true, true),
        ChartKind::Fixed(p) => (p, true, false),
        ChartKind::Preview(p) => (p, false, false),
    };

    // Interaktion.
    let drag_id = id.with("drag");
    if editable {
        let nearest = |q: Pos2, pts: &[Point]| {
            pts.iter()
                .enumerate()
                .map(|(i, p)| (i, to_screen(*p).distance(q)))
                .filter(|(_, d)| *d < 18.0)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(i, _)| i)
        };
        if resp.drag_started()
            && let Some(q) = resp.interact_pointer_pos()
        {
            let hit = nearest(q - resp.drag_delta(), points);
            ui.data_mut(|d| d.insert_temp(drag_id, hit));
        }
        let dragging: Option<usize> = ui.data(|d| d.get_temp(drag_id)).flatten();
        if let (Some(i), Some(q)) = (dragging, resp.interact_pointer_pos())
            && resp.dragged()
            && i < points.len()
        {
            let mut p = from_screen(q);
            // Reihenfolge erhalten: zwischen den Nachbarn bleiben.
            let lo = if i > 0 { points[i - 1].t + 1.0 } else { T_MIN };
            let hi = if i + 1 < points.len() {
                points[i + 1].t - 1.0
            } else {
                T_MAX
            };
            p.t = p.t.clamp(lo, hi.max(lo));
            points[i] = p;
        }
        if resp.drag_stopped() {
            ui.data_mut(|d| d.remove::<Option<usize>>(drag_id));
        }
        if free {
            if resp.double_clicked()
                && let Some(q) = resp.interact_pointer_pos()
                && nearest(q, points).is_none()
            {
                points.push(from_screen(q));
                curve::normalize_points(points);
            }
            if resp.secondary_clicked()
                && let Some(q) = resp.interact_pointer_pos()
                && let Some(i) = nearest(q, points)
                && points.len() > 2
            {
                points.remove(i);
            }
        }
        if resp.hovered() {
            let over =
                resp.hover_pos().and_then(|q| nearest(q, points)).is_some() || dragging.is_some();
            ui.ctx().set_cursor_icon(if over {
                egui::CursorIcon::Grab
            } else {
                egui::CursorIcon::Crosshair
            });
        }
    }

    // Raster und Achsen.
    let painter = ui.painter_at(rect);
    painter.rect_filled(plot, 14.0, fade(pal.track, 0.5));
    for k in 0..=8 {
        let t = T_MIN + k as f32 * 10.0;
        let x = to_screen(Point::new(t, 0.0)).x;
        painter.line_segment(
            [pos2(x, plot.top()), pos2(x, plot.bottom())],
            Stroke::new(1.0, pal.separator),
        );
        painter.text(
            pos2(x, plot.bottom() + 14.0),
            Align2::CENTER_CENTER,
            format!("{}°", t as i32),
            font(11.5, W::Regular),
            pal.text3,
        );
    }
    for k in 0..=5 {
        let p = k as f32 * 20.0;
        let y = to_screen(Point::new(T_MIN, p)).y;
        painter.line_segment(
            [pos2(plot.left(), y), pos2(plot.right(), y)],
            Stroke::new(1.0, pal.separator),
        );
        painter.text(
            pos2(plot.left() - 10.0, y),
            Align2::RIGHT_CENTER,
            format!("{} %", p as i32),
            font(11.5, W::Regular),
            pal.text3,
        );
    }

    // Kurve: Linie über die ganze Breite, Fläche darunter.
    let mut line: Vec<Pos2> = Vec::with_capacity(points.len() + 2);
    if let (Some(first), Some(last)) = (points.first(), points.last()) {
        line.push(to_screen(Point::new(T_MIN, first.p)));
        line.extend(points.iter().map(|p| to_screen(*p)));
        line.push(to_screen(Point::new(T_MAX, last.p)));
    }
    glass::area_under(&painter, &line, plot.bottom(), pal.blue, 0.32);
    painter.add(PathShape::line(line, Stroke::new(3.0, pal.blue)));

    // Live-Markierung. Ihre Beschriftung weicht, solange ein Punkt bearbeitet wird.
    let point_active = editable
        && (ui
            .data(|d| d.get_temp::<Option<usize>>(drag_id))
            .flatten()
            .is_some()
            || resp
                .hover_pos()
                .is_some_and(|h| points.iter().any(|p| to_screen(*p).distance(h) < 18.0)));
    if let Some((t, v)) = live {
        let x = to_screen(Point::new(t.clamp(T_MIN, T_MAX), 0.0)).x;
        let mut y = plot.top();
        while y < plot.bottom() {
            painter.line_segment(
                [pos2(x, y), pos2(x, (y + 5.0).min(plot.bottom()))],
                Stroke::new(1.5, pal.orange),
            );
            y += 9.0;
        }
        let dot = to_screen(Point::new(t.clamp(T_MIN, T_MAX), v));
        painter.circle_filled(dot, 9.0, alpha(pal.orange, 0.3));
        painter.circle_filled(dot, 5.0, pal.orange);
    }
    if let Some((t, v)) = live.filter(|_| !point_active) {
        let dot = to_screen(Point::new(t.clamp(T_MIN, T_MAX), v));
        let label = format!("{} · {} %", fmt_temp(t), fmt_num(v, 0));
        let galley = painter.layout_no_wrap(label, font(12.5, W::Semibold), Color32::WHITE);
        let size = galley.size() + vec2(18.0, 10.0);
        let mut at = dot + vec2(12.0, -size.y - 8.0);
        at.x = at.x.min(plot.right() - size.x);
        at.y = at.y.max(plot.top() + 4.0);
        let bubble = Rect::from_min_size(at, size);
        painter.rect_filled(bubble, size.y * 0.5, pal.orange);
        painter.galley(bubble.min + vec2(9.0, 5.0), galley, Color32::WHITE);
    }

    // Punkte als kleine Glas-Knöpfe.
    if editable {
        let dragging: Option<usize> = ui.data(|d| d.get_temp(drag_id)).flatten();
        let hover = resp.hover_pos();
        for (i, p) in points.iter().enumerate() {
            let c = to_screen(*p);
            let near = hover.is_some_and(|h| h.distance(c) < 18.0);
            let r = if dragging == Some(i) {
                11.0
            } else if near {
                9.5
            } else {
                8.0
            };
            let knob = Rect::from_center_size(c, vec2(2.0 * r, 2.0 * r));
            painter.add(
                egui::Shadow {
                    offset: [0, 2],
                    blur: 8,
                    spread: 0,
                    color: Color32::from_black_alpha(70),
                }
                .as_shape(knob, r as u8),
            );
            painter.circle_filled(c, r, Color32::WHITE);
            painter.circle_filled(c, r * 0.45, pal.blue);
            if dragging == Some(i) || near {
                let label = format!("{} · {} %", fmt_temp(p.t), fmt_num(p.p, 0));
                painter.text(
                    c - vec2(0.0, 22.0),
                    Align2::CENTER_CENTER,
                    label,
                    font(12.0, W::Semibold),
                    pal.text,
                );
            }
        }
    }
}
