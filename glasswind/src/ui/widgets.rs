//! Eigene Bedienelemente im Glas-Look.

use super::glass::{self, Clip, Glass};
use super::theme::{Palette, W, alpha, fade, font, mix};
use eframe::egui::{
    self, Align2, Color32, CursorIcon, Id, InnerResponse, Painter, Pos2, Rect, Response, Sense,
    Shape, Stroke, Ui, Vec2, WidgetInfo, epaint::PathShape, pos2, vec2,
};
use std::f32::consts::{PI, TAU};

fn hover_cursor(resp: &Response) {
    if resp.hovered() && resp.enabled() {
        resp.ctx.set_cursor_icon(CursorIcon::PointingHand);
    }
}

// ---------------------------------------------------------------------------
// Karten und Raster

/// Glas-Karte um beliebigen Inhalt. Die Glasfläche wird nachträglich hinter
/// den Inhalt gelegt, damit sie sich an dessen Höhe anpasst.
pub fn card<R>(
    ui: &mut Ui,
    pal: &Palette,
    g: Glass,
    width: f32,
    min_height: f32,
    add: impl FnOnce(&mut Ui) -> R,
) -> InnerResponse<R> {
    let idx = ui.painter().add(Shape::Noop);
    let pad = 20.0;
    let res = egui::Frame::NONE.inner_margin(pad as i8).show(ui, |ui| {
        // Karten stapeln ihren Inhalt immer senkrecht, auch in Zeilen-Layouts.
        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_width(width - 2.0 * pad);
            ui.set_min_height((min_height - 2.0 * pad).max(0.0));
            add(ui)
        })
        .inner
    });
    let rect = res.response.rect;
    ui.painter()
        .set(idx, Shape::Vec(glass::glass_shapes(rect, 26.0, pal, g)));
    InnerResponse::new(res.inner, res.response)
}

/// Verteilt `n` Elemente auf Zeilen mit gleich breiten Spalten.
pub fn grid(ui: &mut Ui, n: usize, min_w: f32, gap: f32, mut add: impl FnMut(&mut Ui, usize, f32)) {
    let avail = ui.available_width();
    let cols = (((avail + gap) / (min_w + gap)).floor() as usize).clamp(1, n.max(1));
    let w = (avail - gap * (cols as f32 - 1.0)) / cols as f32;
    let mut i = 0;
    while i < n {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for k in i..(i + cols).min(n) {
                add(ui, k, w);
            }
        });
        i += cols;
        if i < n {
            ui.add_space(gap - ui.spacing().item_spacing.y);
        }
    }
}

pub fn section_title(ui: &mut Ui, pal: &Palette, text: &str) {
    ui.add_space(8.0);
    ui.label(
        egui::RichText::new(text)
            .font(font(20.0, W::Bold))
            .color(pal.text),
    );
    ui.add_space(2.0);
}

pub fn caption(ui: &mut Ui, pal: &Palette, text: &str) -> Response {
    ui.label(
        egui::RichText::new(text)
            .font(font(13.0, W::Regular))
            .color(pal.text2),
    )
}

// ---------------------------------------------------------------------------
// Schalter

/// iOS-Schalter. Beim Drücken wird der Knopf breiter (Glas-Knopf).
pub fn toggle(ui: &mut Ui, pal: &Palette, on: &mut bool, label: &str) -> Response {
    let size = vec2(54.0, 32.0);
    let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let on_now = *on;
    resp.widget_info(|| WidgetInfo::selected(egui::Role::Switch, ui.is_enabled(), on_now, label));
    hover_cursor(&resp);

    let ctx = ui.ctx();
    let t = ctx.animate_bool_with_time(resp.id, *on, 0.22);
    let press = ctx.animate_bool_with_time(
        resp.id.with("press"),
        resp.is_pointer_button_down_on(),
        0.12,
    );
    let painter = ui.painter();
    let dim = if ui.is_enabled() { 1.0 } else { 0.45 };
    let track = mix(pal.track, pal.green, t);
    painter.rect_filled(
        rect,
        16.0,
        alpha(track, (f32::from(track.a()) / 255.0 * dim).max(0.0)),
    );
    if t < 0.99 {
        glass::rim(painter, rect, 16.0, pal, 0.5 * (1.0 - t));
    }

    let knob_w = 28.0 + 10.0 * press;
    let x = egui::lerp((rect.left() + 2.0)..=(rect.right() - 2.0 - knob_w), t);
    let knob = Rect::from_min_size(pos2(x, rect.top() + 2.0), vec2(knob_w, 28.0));
    painter.add(
        egui::Shadow {
            offset: [0, 2],
            blur: 6,
            spread: 0,
            color: Color32::from_black_alpha(50),
        }
        .as_shape(knob, 14),
    );
    if press > 0.01 {
        // Beim Ziehen wird der Knopf zur klaren Glaslinse.
        let g = Glass {
            density: 1.6,
            shadow: false,
            lens: 6.0,
            ..Glass::default()
        };
        painter.rect_filled(knob, 14.0, alpha(Color32::WHITE, 1.0 - 0.75 * press));
        glass::glass(painter, knob, 14.0, pal, g);
    } else {
        painter.rect_filled(knob, 14.0, alpha(Color32::WHITE, dim.max(0.85)));
    }
    resp
}

// ---------------------------------------------------------------------------
// Schieberegler

/// Waagerechter Regler mit Glas-Knopf.
pub fn slider(
    ui: &mut Ui,
    pal: &Palette,
    value: &mut f32,
    range: (f32, f32),
    width: f32,
    color: Color32,
) -> Response {
    let (rect, mut resp) = ui.allocate_exact_size(vec2(width, 30.0), Sense::click_and_drag());
    let (lo, hi) = range;
    if let Some(p) = resp.interact_pointer_pos()
        && (resp.dragged() || resp.clicked())
    {
        let f = ((p.x - rect.left() - 14.0) / (rect.width() - 28.0)).clamp(0.0, 1.0);
        let v = (lo + f * (hi - lo)).round();
        if v != *value {
            *value = v;
            resp.mark_changed();
        }
    }
    let v = *value;
    resp.widget_info(|| WidgetInfo::slider(true, f64::from(v), ""));
    hover_cursor(&resp);

    let f = ((*value - lo) / (hi - lo).max(1e-6)).clamp(0.0, 1.0);
    let ctx = ui.ctx();
    let active = ctx.animate_bool_with_time(
        resp.id,
        resp.dragged() || resp.is_pointer_button_down_on(),
        0.15,
    );
    let painter = ui.painter();
    let track = Rect::from_center_size(rect.center(), vec2(rect.width() - 4.0, 6.0 + 2.0 * active));
    painter.rect_filled(track, 4.0, pal.track);
    let knob_x = egui::lerp((rect.left() + 14.0)..=(rect.right() - 14.0), f);
    let fill = Rect::from_min_max(track.min, pos2(knob_x, track.max.y));
    painter.rect_filled(
        fill,
        4.0,
        if ui.is_enabled() {
            color
        } else {
            alpha(color, 0.4)
        },
    );

    let size = vec2(36.0, 24.0) * (1.0 + 0.25 * active);
    let knob = Rect::from_center_size(pos2(knob_x, rect.center().y), size);
    let r = size.y * 0.5;
    painter.add(
        egui::Shadow {
            offset: [0, 2],
            blur: 8,
            spread: 0,
            color: Color32::from_black_alpha(55),
        }
        .as_shape(knob, r as u8),
    );
    painter.rect_filled(knob, r, alpha(Color32::WHITE, 1.0 - 0.8 * active));
    if active > 0.01 {
        let g = Glass {
            density: 1.4,
            shadow: false,
            lens: 7.0,
            ..Glass::default()
        };
        glass::glass(painter, knob, r, pal, g);
    }
    resp
}

/// Regler mit Beschriftung und Wertanzeige in einer Zeile.
pub fn labeled_slider(
    ui: &mut Ui,
    pal: &Palette,
    label: &str,
    value: &mut f32,
    range: (f32, f32),
    unit: &str,
    color: Color32,
) -> Response {
    ui.horizontal(|ui| {
        ui.add_sized(
            [118.0, 30.0],
            egui::Label::new(
                egui::RichText::new(label)
                    .font(font(14.0, W::Regular))
                    .color(pal.text2),
            ),
        );
        let w = (ui.available_width() - 70.0).max(80.0);
        let r = slider(ui, pal, value, range, w, color);
        ui.label(
            egui::RichText::new(format!("{} {unit}", fmt_num(*value, 0)))
                .font(font(14.0, W::Semibold))
                .color(pal.text),
        );
        r
    })
    .inner
}

/// Hoher Regler wie im Kontrollzentrum. Ziehen ändert den Wert relativ.
pub fn level_tile(
    ui: &mut Ui,
    pal: &Palette,
    value: &mut f32,
    size: Vec2,
    color: Color32,
    icon_angle: f32,
    active: bool,
) -> Response {
    let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
    if resp.dragged() {
        let dv = -resp.drag_delta().y / rect.height() * 100.0;
        if dv != 0.0 {
            *value = (*value + dv).clamp(0.0, 100.0);
            resp.mark_changed();
        }
    }
    let v = *value;
    resp.widget_info(|| WidgetInfo::slider(true, f64::from(v), "Lüfterleistung"));
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
    }
    let shown = ui.ctx().animate_value_with_time(resp.id, *value, 0.25);
    let press = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("p"), resp.dragged(), 0.15);
    let painter = ui.painter();
    let r = 30.0;
    let rect_d = rect.expand(4.0 * press);
    glass::glass(painter, rect_d, r, pal, Glass::default());
    let level = rect_d.bottom() - rect_d.height() * (shown / 100.0);
    let top = if active {
        mix(color, Color32::WHITE, 0.25)
    } else {
        alpha(Color32::WHITE, 0.75)
    };
    let bottom = if active {
        color
    } else {
        alpha(Color32::WHITE, 0.55)
    };
    glass::gradient_rrect(painter, rect_d, r, top, bottom, Some(Clip::Below(level)));
    glass::rim(painter, rect_d, r, pal, 0.8);

    // Lüfter-Symbol unten, Prozentwert oben.
    let ic = pos2(rect_d.center().x, rect_d.bottom() - 30.0);
    let on_fill = level < ic.y + 4.0;
    let icon_color = if on_fill && active {
        Color32::WHITE
    } else if on_fill {
        Color32::from_gray(40)
    } else {
        pal.text
    };
    fan_glyph(painter, ic, 12.0, icon_angle, icon_color);
    let text_color = if level < rect_d.top() + 34.0 && active {
        Color32::WHITE
    } else {
        pal.text
    };
    painter.text(
        pos2(rect_d.center().x, rect_d.top() + 22.0),
        Align2::CENTER_CENTER,
        format!("{} %", fmt_num(shown, 0)),
        font(15.0, W::Semibold),
        text_color,
    );
    resp
}

// ---------------------------------------------------------------------------
// Segmente, Knöpfe, Auswahl

/// Segmentierte Auswahl mit gleitendem Glas-Daumen.
pub fn segmented(
    ui: &mut Ui,
    pal: &Palette,
    id: Id,
    selected: &mut usize,
    labels: &[&str],
    width: f32,
) -> Response {
    let h = 36.0;
    let (rect, mut resp) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
    let n = labels.len().max(1);
    let seg_w = (rect.width() - 4.0) / n as f32;
    let painter = ui.painter().clone();
    painter.rect_filled(rect, h * 0.5, pal.track);

    let pos = ui.ctx().animate_value_with_time(id, *selected as f32, 0.22);
    let thumb = Rect::from_min_size(
        pos2(rect.left() + 2.0 + pos * seg_w, rect.top() + 2.0),
        vec2(seg_w, h - 4.0),
    );
    let thumb_fill = if pal.dark {
        Color32::from_white_alpha(52)
    } else {
        Color32::WHITE
    };
    painter.add(
        egui::Shadow {
            offset: [0, 2],
            blur: 8,
            spread: 0,
            color: Color32::from_black_alpha(if pal.dark { 60 } else { 28 }),
        }
        .as_shape(thumb, 16),
    );
    painter.rect_filled(thumb, (h - 4.0) * 0.5, thumb_fill);
    glass::rim(&painter, thumb, (h - 4.0) * 0.5, pal, 0.7);

    for (i, label) in labels.iter().enumerate() {
        let seg = Rect::from_min_size(
            pos2(rect.left() + 2.0 + i as f32 * seg_w, rect.top()),
            vec2(seg_w, h),
        );
        let r = ui.interact(seg, id.with(i), Sense::click());
        hover_cursor(&r);
        if r.clicked() && *selected != i {
            *selected = i;
            resp.mark_changed();
        }
        let sel = i == *selected;
        let f = if sel {
            font(14.0, W::Semibold)
        } else {
            font(14.0, W::Regular)
        };
        let color = if !ui.is_enabled() {
            pal.text3
        } else if sel {
            pal.text
        } else {
            pal.text2
        };
        painter.text(seg.center(), Align2::CENTER_CENTER, *label, f, color);
    }
    resp
}

/// Kapselförmiger Glasknopf mit optionalem Symbol.
pub fn glass_button(
    ui: &mut Ui,
    pal: &Palette,
    text: &str,
    icon: Option<Icon>,
    tint: Option<Color32>,
) -> Response {
    let f = font(14.0, W::Semibold);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), f, pal.text);
    let icon_w = if icon.is_some() { 22.0 } else { 0.0 };
    let size = vec2(galley.size().x + icon_w + 32.0, 38.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    hover_cursor(&resp);
    let press = ui
        .ctx()
        .animate_bool_with_time(resp.id, resp.is_pointer_button_down_on(), 0.1);
    let hover = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.15);
    let rect_d = rect.expand(2.0 * press);
    let g = Glass {
        tint,
        shadow: false,
        density: 1.0 + 0.6 * hover,
        lens: 8.0,
        ..Glass::default()
    };
    let painter = ui.painter();
    glass::glass(painter, rect_d, 19.0, pal, g);
    let fg = if tint.is_some() {
        pal.on_tint()
    } else {
        pal.text
    };
    let mut x = rect.left() + 16.0;
    if let Some(ic) = icon {
        icon_paint(
            painter,
            Rect::from_center_size(pos2(x + 8.0, rect.center().y), vec2(16.0, 16.0)),
            ic,
            fg,
        );
        x += icon_w;
    }
    painter.galley(pos2(x, rect.center().y - galley.size().y * 0.5), galley, fg);
    resp
}

/// Kleiner runder Symbolknopf (z. B. Löschen).
pub fn icon_button(
    ui: &mut Ui,
    _pal: &Palette,
    icon: Icon,
    color: Color32,
    tooltip: &str,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::click());
    hover_cursor(&resp);
    let hover = ui
        .ctx()
        .animate_bool_with_time(resp.id, resp.hovered(), 0.15);
    let painter = ui.painter();
    painter.circle_filled(rect.center(), 18.0, alpha(color, 0.10 + 0.12 * hover));
    icon_paint(
        painter,
        Rect::from_center_size(rect.center(), vec2(16.0, 16.0)),
        icon,
        color,
    );
    resp.on_hover_text(tooltip)
}

/// Runde Schaltfläche wie im Kontrollzentrum (aktiv = farbig).
pub fn round_toggle(
    ui: &mut Ui,
    pal: &Palette,
    on: bool,
    color: Color32,
    icon: Icon,
    label: &str,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(96.0, 112.0), Sense::click());
    resp.widget_info(|| WidgetInfo::selected(egui::Role::Switch, true, on, label));
    hover_cursor(&resp);
    let t = ui.ctx().animate_bool_with_time(resp.id, on, 0.2);
    let press =
        ui.ctx()
            .animate_bool_with_time(resp.id.with("p"), resp.is_pointer_button_down_on(), 0.1);
    let painter = ui.painter();
    let c = pos2(rect.center().x, rect.top() + 36.0);
    let r = 34.0 + 3.0 * press;
    let circle = Rect::from_center_size(c, vec2(2.0 * r, 2.0 * r));
    glass::glass(painter, circle, r, pal, Glass::default());
    if t > 0.01 {
        painter.circle_filled(c, r - 0.5, alpha(color, t));
        glass::rim(painter, circle, r, pal, 0.8 * t);
    }
    let fg = mix(pal.text, Color32::WHITE, t);
    icon_paint(
        painter,
        Rect::from_center_size(c, vec2(26.0, 26.0)),
        icon,
        fg,
    );
    painter.text(
        pos2(rect.center().x, rect.bottom() - 18.0),
        Align2::CENTER_CENTER,
        label,
        font(12.5, W::Semibold),
        pal.text,
    );
    resp
}

/// Auswahlknopf, der ein Menü öffnet. Liefert `true`, wenn sich der Wert ändert.
pub fn picker<T: PartialEq + Clone>(
    ui: &mut Ui,
    pal: &Palette,
    current_label: &str,
    options: &[(T, String)],
    value: &mut T,
    width: f32,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 38.0), Sense::click());
    hover_cursor(&resp);
    let hover = ui
        .ctx()
        .animate_bool_with_time(resp.id, resp.hovered(), 0.15);
    let painter = ui.painter();
    painter.rect_filled(rect, 19.0, fade(pal.track, 1.0 + 0.7 * hover));
    let text_rect = rect.shrink2(vec2(16.0, 0.0));
    let galley = painter.layout(
        current_label.to_owned(),
        font(14.0, W::Semibold),
        pal.text,
        text_rect.width() - 20.0,
    );
    painter.galley(
        pos2(
            text_rect.left(),
            rect.center().y - galley.size().y.min(18.0) * 0.5,
        ),
        galley,
        pal.text,
    );
    icon_paint(
        painter,
        Rect::from_center_size(pos2(rect.right() - 20.0, rect.center().y), vec2(12.0, 12.0)),
        Icon::ChevronDown,
        pal.text2,
    );
    let mut changed = false;
    egui::Popup::menu(&resp).show(|ui| {
        ui.set_min_width(width.max(200.0));
        for (v, label) in options {
            let sel = v == value;
            let text = egui::RichText::new(label).font(if sel {
                font(14.0, W::Semibold)
            } else {
                font(14.0, W::Regular)
            });
            if ui.add(egui::Button::selectable(sel, text)).clicked() && !sel {
                *value = v.clone();
                changed = true;
            }
        }
    });
    changed
}

/// Einklappbarer Bereich mit Pfeil.
pub fn disclosure(ui: &mut Ui, pal: &Palette, id: Id, title: &str, add: impl FnOnce(&mut Ui)) {
    let open = ui.data_mut(|d| *d.get_temp_mut_or(id, false));
    let resp = ui
        .horizontal(|ui| {
            let (rect, resp) =
                ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
            hover_cursor(&resp);
            let t = ui.ctx().animate_bool_with_time(id, open, 0.18);
            let painter = ui.painter();
            painter.text(
                pos2(rect.left(), rect.center().y),
                Align2::LEFT_CENTER,
                title,
                font(14.0, W::Semibold),
                pal.text2,
            );
            let c = pos2(rect.right() - 8.0, rect.center().y);
            let a = t * PI * 0.5;
            let (s, co) = a.sin_cos();
            let rot = |v: Vec2| c + vec2(v.x * co - v.y * s, v.x * s + v.y * co);
            painter.add(PathShape::line(
                vec![
                    rot(vec2(-2.5, -5.0)),
                    rot(vec2(2.5, 0.0)),
                    rot(vec2(-2.5, 5.0)),
                ],
                Stroke::new(1.8, pal.text2),
            ));
            resp
        })
        .inner;
    if resp.clicked() {
        ui.data_mut(|d| d.insert_temp(id, !open));
    }
    if open {
        add(ui);
    }
}

// ---------------------------------------------------------------------------
// Anzeigen

/// Ringanzeige über 270°.
pub fn ring_gauge(
    painter: &Painter,
    pal: &Palette,
    center: Pos2,
    radius: f32,
    thickness: f32,
    frac: f32,
    color: Color32,
) {
    let start = 0.75 * PI;
    let sweep = 1.5 * PI;
    let arc = |from: f32, to: f32| -> Vec<Pos2> {
        let n = ((to - from).abs() * radius / 3.0).max(2.0) as usize;
        (0..=n)
            .map(|i| {
                let a = from + (to - from) * i as f32 / n as f32;
                center + vec2(a.cos(), a.sin()) * radius
            })
            .collect()
    };
    let cap = |a: f32, c: Color32| {
        painter.circle_filled(center + vec2(a.cos(), a.sin()) * radius, thickness * 0.5, c)
    };
    painter.add(PathShape::line(
        arc(start, start + sweep),
        Stroke::new(thickness, pal.track),
    ));
    cap(start, pal.track);
    cap(start + sweep, pal.track);
    let f = frac.clamp(0.0, 1.0);
    if f > 0.001 {
        painter.add(PathShape::line(
            arc(start, start + sweep * f),
            Stroke::new(thickness, color),
        ));
        cap(start, color);
        cap(start + sweep * f, color);
        // Leuchtender Endpunkt.
        let end = center + vec2((start + sweep * f).cos(), (start + sweep * f).sin()) * radius;
        painter.circle_filled(end, thickness * 0.28, alpha(Color32::WHITE, 0.9));
    }
}

/// Verlaufslinie der letzten Messwerte.
pub fn sparkline(painter: &Painter, rect: Rect, values: &[f32], color: Color32, min_span: f32) {
    if values.len() < 2 {
        return;
    }
    let lo = values.iter().copied().fold(f32::MAX, f32::min);
    let hi = values.iter().copied().fold(f32::MIN, f32::max);
    let span = (hi - lo).max(min_span);
    let mid = (hi + lo) * 0.5;
    let (lo, hi) = (mid - span * 0.5, mid + span * 0.5);
    let n = values.len();
    let pts: Vec<Pos2> = values
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let x = rect.left() + rect.width() * i as f32 / (n - 1) as f32;
            let y = rect.bottom() - (v - lo) / (hi - lo) * rect.height();
            pos2(x, y)
        })
        .collect();
    glass::area_under(painter, &pts, rect.bottom(), color, 0.28);
    painter.add(PathShape::line(pts, Stroke::new(2.0, color)));
}

/// Lüfterrad mit fünf Flügeln.
pub fn fan_glyph(painter: &Painter, c: Pos2, r: f32, angle: f32, color: Color32) {
    for k in 0..5 {
        let a = angle + TAU * k as f32 / 5.0;
        let dir = vec2(a.cos(), a.sin());
        let perp = vec2(-dir.y, dir.x);
        let center = c + dir * r * 0.52 + perp * r * 0.08;
        let tilt = a + 0.55;
        let (ax, by) = (r * 0.46, r * 0.22);
        let (st, ct) = tilt.sin_cos();
        let pts: Vec<Pos2> = (0..14)
            .map(|i| {
                let t = TAU * i as f32 / 14.0;
                let (x, y) = (t.cos() * ax, t.sin() * by);
                center + vec2(x * ct - y * st, x * st + y * ct)
            })
            .collect();
        painter.add(Shape::convex_polygon(pts, color, Stroke::NONE));
    }
    painter.circle_filled(c, r * 0.22, color);
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    Grid,
    Fan,
    Curve,
    Thermo,
    Gear,
    Bolt,
    Pause,
    Contrast,
    Sparkle,
    Plus,
    Trash,
    ChevronDown,
}

/// Zeichnet ein einfaches Strich-Symbol in `rect`.
pub fn icon_paint(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height());
    let w = (s * 0.11).max(1.6);
    let stroke = Stroke::new(w, color);
    let p = |x: f32, y: f32| c + vec2(x, y) * s;
    match icon {
        Icon::Grid => {
            for (x, y) in [(-0.24, -0.24), (0.24, -0.24), (-0.24, 0.24), (0.24, 0.24)] {
                painter.rect_filled(
                    Rect::from_center_size(p(x, y), Vec2::splat(s * 0.38)),
                    s * 0.1,
                    color,
                );
            }
        }
        Icon::Fan => fan_glyph(painter, c, s * 0.5, 0.3, color),
        Icon::Curve => {
            painter.add(PathShape::line(
                vec![p(-0.45, -0.45), p(-0.45, 0.42), p(0.45, 0.42)],
                stroke,
            ));
            let pts = (0..=12)
                .map(|i| {
                    let t = i as f32 / 12.0;
                    p(-0.32 + 0.74 * t, 0.26 - 0.62 * t * t)
                })
                .collect();
            painter.add(PathShape::line(pts, stroke));
        }
        Icon::Thermo => {
            let stem = Rect::from_min_max(p(-0.12, -0.48), p(0.12, 0.18));
            painter.rect_stroke(stem, s * 0.12, stroke, egui::StrokeKind::Middle);
            painter.circle_filled(p(0.0, 0.3), s * 0.2, color);
            painter.line_segment([p(0.0, -0.05), p(0.0, 0.25)], Stroke::new(w * 1.3, color));
        }
        Icon::Gear => {
            painter.circle_stroke(c, s * 0.27, stroke);
            for k in 0..8 {
                let a = TAU * k as f32 / 8.0;
                let d = vec2(a.cos(), a.sin());
                painter.line_segment(
                    [c + d * s * 0.3, c + d * s * 0.46],
                    Stroke::new(w * 1.6, color),
                );
            }
            painter.circle_filled(c, s * 0.09, color);
        }
        Icon::Bolt => {
            let a = vec![p(0.1, -0.5), p(-0.3, 0.08), p(0.04, 0.08)];
            let b = vec![p(-0.04, -0.08), p(0.3, -0.08), p(-0.1, 0.5)];
            painter.add(Shape::convex_polygon(a, color, Stroke::NONE));
            painter.add(Shape::convex_polygon(b, color, Stroke::NONE));
            painter.add(Shape::convex_polygon(
                vec![
                    p(-0.04, -0.08),
                    p(0.12, -0.08),
                    p(0.04, 0.08),
                    p(-0.12, 0.08),
                ],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Pause => {
            for x in [-0.17, 0.17] {
                painter.rect_filled(
                    Rect::from_center_size(p(x, 0.0), vec2(s * 0.18, s * 0.72)),
                    s * 0.07,
                    color,
                );
            }
        }
        Icon::Contrast => {
            painter.circle_stroke(c, s * 0.42, stroke);
            let half: Vec<Pos2> = (0..=16)
                .map(|i| {
                    let a = PI * 0.5 + PI * i as f32 / 16.0;
                    c + vec2(a.cos(), a.sin()) * s * 0.42
                })
                .collect();
            painter.add(Shape::convex_polygon(half, color, Stroke::NONE));
        }
        Icon::Sparkle => {
            painter.add(Shape::convex_polygon(
                vec![p(0.0, -0.5), p(0.11, 0.0), p(0.0, 0.5), p(-0.11, 0.0)],
                color,
                Stroke::NONE,
            ));
            painter.add(Shape::convex_polygon(
                vec![p(-0.5, 0.0), p(0.0, -0.11), p(0.5, 0.0), p(0.0, 0.11)],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Plus => {
            painter.line_segment([p(-0.4, 0.0), p(0.4, 0.0)], stroke);
            painter.line_segment([p(0.0, -0.4), p(0.0, 0.4)], stroke);
        }
        Icon::Trash => {
            painter.line_segment([p(-0.42, -0.3), p(0.42, -0.3)], stroke);
            painter.line_segment([p(-0.14, -0.44), p(0.14, -0.44)], stroke);
            painter.add(PathShape::line(
                vec![p(-0.3, -0.22), p(-0.24, 0.46), p(0.24, 0.46), p(0.3, -0.22)],
                stroke,
            ));
        }
        Icon::ChevronDown => {
            painter.add(PathShape::line(
                vec![p(-0.4, -0.18), p(0.0, 0.22), p(0.4, -0.18)],
                stroke,
            ));
        }
    }
}

// ---------------------------------------------------------------------------
// Zahlenformat (deutsch)

/// Zahl mit Tausenderpunkt und Dezimalkomma.
pub fn fmt_num(v: f32, decimals: usize) -> String {
    let s = format!("{:.*}", decimals, v.abs());
    let (int, frac) = s.split_once('.').unwrap_or((&s, ""));
    let mut grouped = String::new();
    for (i, ch) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            grouped.push('.');
        }
        grouped.push(ch);
    }
    let sign = if v < 0.0 && s.trim_start_matches(['0', '.']).chars().any(|c| c != '0') {
        "-"
    } else {
        ""
    };
    if frac.is_empty() {
        format!("{sign}{grouped}")
    } else {
        format!("{sign}{grouped},{frac}")
    }
}

pub fn fmt_temp(t: f32) -> String {
    format!("{} °C", fmt_num(t, 1))
}

pub fn fmt_rpm(rpm: f32) -> String {
    format!("{} U/min", fmt_num(rpm, 0))
}

#[cfg(test)]
mod tests {
    use super::fmt_num;

    #[test]
    fn german_numbers() {
        assert_eq!(fmt_num(1240.4, 0), "1.240");
        assert_eq!(fmt_num(47.25, 1), "47,2");
        assert_eq!(fmt_num(1234567.0, 0), "1.234.567");
        assert_eq!(fmt_num(-3.5, 1), "-3,5");
        assert_eq!(fmt_num(-0.01, 0), "0");
        assert_eq!(fmt_num(999.0, 0), "999");
    }
}
