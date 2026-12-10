//! Zeichen-Grundlagen für den Glas-Look: abgerundete Rechtecke als Meshes
//! mit Verläufen, Lichtkanten und weicher Kantenglättung.

use super::theme::{Palette, alpha, mix};
use eframe::egui::{Color32, Mesh, Painter, Pos2, Rect, Shadow, Shape, Vec2, pos2, vec2};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

/// Randpunkt eines abgerundeten Rechtecks samt Außennormale.
#[derive(Clone, Copy)]
struct Edge {
    pos: Pos2,
    normal: Vec2,
}

fn segments_for(radius: f32) -> usize {
    ((radius * 0.6) as usize).clamp(3, 20)
}

/// Umriss eines um `inset` verkleinerten abgerundeten Rechtecks. Für
/// gleiche `segs` haben alle Umrisse gleich viele Punkte, sodass sich Ringe
/// Punkt für Punkt verbinden lassen.
fn outline(rect: Rect, radius: f32, inset: f32, segs: usize) -> Vec<Edge> {
    let r0 = radius.min(rect.width() * 0.5).min(rect.height() * 0.5);
    let r = (r0 - inset).max(0.0);
    let (l, t, rt, b) = (
        rect.left() + r0,
        rect.top() + r0,
        rect.right() - r0,
        rect.bottom() - r0,
    );
    let corners = [
        (l, t, PI),
        (rt, t, PI + FRAC_PI_2),
        (rt, b, 0.0),
        (l, b, FRAC_PI_2),
    ];
    let mut out = Vec::with_capacity(4 * (segs + 1));
    for (cx, cy, start) in corners {
        for i in 0..=segs {
            let a = start + FRAC_PI_2 * i as f32 / segs as f32;
            let n = vec2(a.cos(), a.sin());
            out.push(Edge {
                pos: pos2(cx, cy) + n * r,
                normal: n,
            });
        }
    }
    out
}

/// Ein Ring des Meshes: Abstand nach innen und Farbe je Randpunkt.
struct Ring<'a> {
    inset: f32,
    color: &'a dyn Fn(Pos2, Vec2) -> Color32,
}

/// Füllt bzw. umrandet ein abgerundetes Rechteck mit mehreren Ringen.
/// Der innerste Ring wird als Fläche geschlossen, wenn `fill` gesetzt ist.
fn rings_mesh(rect: Rect, radius: f32, rings: &[Ring<'_>], fill: bool) -> Mesh {
    rings_mesh_clipped(rect, radius, rings, fill, None)
}

/// Halbebene, auf die eine Form beschnitten wird.
#[derive(Clone, Copy)]
pub enum Clip {
    /// Nur der Teil unterhalb von y.
    Below(f32),
}

/// Ausdehnung eines abgerundeten Rechtecks entlang einer Linie (für Clip).
fn extent_at(lo: f32, hi: f32, r: f32, c: f32) -> f32 {
    let d = if c < lo + r {
        lo + r - c
    } else if c > hi - r {
        c - (hi - r)
    } else {
        0.0
    };
    r - (r * r - d.min(r) * d.min(r)).max(0.0).sqrt()
}

fn clip_point(p: Pos2, rect: Rect, r: f32, clip: Clip) -> Pos2 {
    match clip {
        Clip::Below(c) => {
            if p.y >= c {
                return p;
            }
            let inset = extent_at(rect.top(), rect.bottom(), r, c);
            pos2(p.x.clamp(rect.left() + inset, rect.right() - inset), c)
        }
    }
}

fn rings_mesh_clipped(
    rect: Rect,
    radius: f32,
    rings: &[Ring<'_>],
    fill: bool,
    clip: Option<Clip>,
) -> Mesh {
    let segs = segments_for(radius);
    let r0 = radius.min(rect.width() * 0.5).min(rect.height() * 0.5);
    let mut mesh = Mesh::default();
    let mut prev: Option<u32> = None;
    let mut count = 0u32;
    for ring in rings {
        let pts = outline(rect, radius, ring.inset, segs);
        count = pts.len() as u32;
        let start = mesh.vertices.len() as u32;
        for e in &pts {
            let pos = match clip {
                Some(c) => clip_point(e.pos, rect, r0, c),
                None => e.pos,
            };
            mesh.colored_vertex(pos, (ring.color)(pos, e.normal));
        }
        if let Some(p) = prev {
            for i in 0..count {
                let j = (i + 1) % count;
                mesh.add_triangle(p + i, p + j, start + i);
                mesh.add_triangle(p + j, start + j, start + i);
            }
        }
        prev = Some(start);
    }
    if fill && let Some(p) = prev {
        for i in 1..count.saturating_sub(1) {
            mesh.add_triangle(p, p + i, p + i + 1);
        }
    }
    mesh
}

/// Lichtrichtung (von oben links) für die Glanzkante.
fn specular(normal: Vec2) -> f32 {
    let l = vec2(-0.55, -0.83);
    let front = normal.dot(l).max(0.0).powf(2.2);
    let back = (-normal.dot(l)).max(0.0).powf(3.0) * 0.55;
    front + back
}

#[derive(Clone, Copy)]
pub struct Glass {
    /// Farbiger Glaston (z. B. aktive Kachel). `None` = klares Glas.
    pub tint: Option<Color32>,
    pub tint_strength: f32,
    /// Faktor für die Deckkraft der Füllung.
    pub density: f32,
    pub rim: f32,
    pub shadow: bool,
    /// Breite des hellen Innenrands („Linsen“-Effekt) in pt.
    pub lens: f32,
}

impl Default for Glass {
    fn default() -> Self {
        Self {
            tint: None,
            tint_strength: 0.85,
            density: 1.0,
            rim: 1.0,
            shadow: true,
            lens: 14.0,
        }
    }
}

/// Zeichnet eine Glasfläche: Schatten, Füllung mit Linsenrand und Glanzkante.
pub fn glass(painter: &Painter, rect: Rect, radius: f32, pal: &Palette, g: Glass) {
    painter.add(Shape::Vec(glass_shapes(rect, radius, pal, g)));
}

/// Wie [`glass`], liefert aber die Formen (z. B. um sie nachträglich
/// hinter bereits gezeichneten Inhalt zu legen).
pub fn glass_shapes(rect: Rect, radius: f32, pal: &Palette, g: Glass) -> Vec<Shape> {
    let mut shapes = Vec::with_capacity(3);
    if g.shadow {
        let s = Shadow {
            offset: [0, if pal.dark { 10 } else { 8 }],
            blur: 28,
            spread: 0,
            color: pal.shadow,
        };
        shapes.push(Shape::Rect(s.as_shape(rect, radius.min(255.0) as u8)));
    }

    let top = rect.top();
    let h = rect.height().max(1.0);
    let base = |p: Pos2, edge: bool| -> Color32 {
        // Oben etwas heller als unten.
        let v = 1.0 - (p.y - top) / h;
        let a = if edge {
            pal.glass_edge
        } else {
            pal.glass_center
        };
        let a = (a * (0.85 + 0.3 * v) * g.density).clamp(0.0, 1.0);
        match g.tint {
            Some(tint) => {
                let lift = if pal.dark { 0.10 } else { 0.18 };
                let c = mix(
                    tint,
                    Color32::WHITE,
                    if edge { lift + 0.1 } else { lift * v },
                );
                alpha(c, g.tint_strength * (0.92 + 0.08 * v))
            }
            None => alpha(Color32::WHITE, a),
        }
    };
    let feather = |_: Pos2, _: Vec2| Color32::TRANSPARENT;
    let edge = |p: Pos2, _: Vec2| base(p, true);
    let center = |p: Pos2, _: Vec2| base(p, false);
    let lens = g.lens.min(rect.width() * 0.3).min(rect.height() * 0.3);
    shapes.push(Shape::mesh(rings_mesh(
        rect,
        radius,
        &[
            Ring {
                inset: -0.7,
                color: &feather,
            },
            Ring {
                inset: 0.3,
                color: &edge,
            },
            Ring {
                inset: lens,
                color: &center,
            },
        ],
        true,
    )));
    if let Some(r) = rim_shape(rect, radius, pal, g.rim) {
        shapes.push(r);
    }
    shapes
}

/// Glanzkante: dünner Rand, dessen Helligkeit vom Lichteinfall abhängt.
pub fn rim(painter: &Painter, rect: Rect, radius: f32, pal: &Palette, strength: f32) {
    if let Some(s) = rim_shape(rect, radius, pal, strength) {
        painter.add(s);
    }
}

fn rim_shape(rect: Rect, radius: f32, pal: &Palette, strength: f32) -> Option<Shape> {
    if strength <= 0.0 {
        return None;
    }
    let base = if pal.dark { 0.10 } else { 0.35 };
    let line = |_: Pos2, n: Vec2| {
        let a = (base + pal.rim * specular(n)) * strength;
        alpha(Color32::WHITE, a)
    };
    let soft = |_: Pos2, n: Vec2| {
        let a = (base + pal.rim * specular(n)) * strength * 0.25;
        alpha(Color32::WHITE, a)
    };
    let feather = |_: Pos2, _: Vec2| Color32::TRANSPARENT;
    Some(Shape::mesh(rings_mesh(
        rect,
        radius,
        &[
            Ring {
                inset: -0.6,
                color: &feather,
            },
            Ring {
                inset: 0.25,
                color: &line,
            },
            Ring {
                inset: 1.0,
                color: &line,
            },
            Ring {
                inset: 2.6,
                color: &soft,
            },
            Ring {
                inset: 4.5,
                color: &feather,
            },
        ],
        false,
    )))
}

/// Gefülltes abgerundetes Rechteck mit senkrechtem Verlauf (oben → unten),
/// optional auf eine Halbebene beschnitten (Füllstand von Schiebereglern).
pub fn gradient_rrect(
    painter: &Painter,
    rect: Rect,
    radius: f32,
    top: Color32,
    bottom: Color32,
    clip: Option<Clip>,
) {
    let (y0, h) = (rect.top(), rect.height().max(1.0));
    let color = |p: Pos2, _: Vec2| mix(top, bottom, (p.y - y0) / h);
    let feather = |p: Pos2, _: Vec2| alpha(mix(top, bottom, (p.y - y0) / h), 0.0);
    painter.add(rings_mesh_clipped(
        rect,
        radius,
        &[
            Ring {
                inset: -0.7,
                color: &feather,
            },
            Ring {
                inset: 0.3,
                color: &color,
            },
        ],
        true,
        clip,
    ));
}

/// Weicher, radialer Farbfleck für den Hintergrund.
pub fn blob(painter: &Painter, center: Pos2, radius: Vec2, color: Color32, strength: f32) {
    const N: usize = 56;
    let falloff = [1.0, 0.82, 0.55, 0.28, 0.1, 0.0];
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, alpha(color, strength));
    for (k, f) in falloff.iter().enumerate() {
        let rr = (k + 1) as f32 / falloff.len() as f32;
        for i in 0..N {
            let a = TAU * i as f32 / N as f32;
            let p = center + vec2(a.cos() * radius.x, a.sin() * radius.y) * rr;
            mesh.colored_vertex(p, alpha(color, strength * f));
        }
    }
    let n = N as u32;
    for i in 0..n {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    for k in 0..(falloff.len() as u32 - 1) {
        let a = 1 + k * n;
        let b = a + n;
        for i in 0..n {
            let j = (i + 1) % n;
            mesh.add_triangle(a + i, a + j, b + i);
            mesh.add_triangle(a + j, b + j, b + i);
        }
    }
    painter.add(mesh);
}

/// Hintergrund: dunkle bzw. helle Fläche mit langsam wandernden Farbflecken.
pub fn background(painter: &Painter, rect: Rect, pal: &Palette, time: f32) {
    painter.rect_filled(rect, 0.0, pal.base);
    let (w, h) = (rect.width(), rect.height());
    let s = w.max(h);
    let spots = [
        (0.12, 0.10, 0.55, 0.50),
        (0.88, 0.22, 0.45, 0.42),
        (0.70, 0.92, 0.55, 0.45),
        (0.18, 0.86, 0.40, 0.36),
        (0.50, 0.45, 0.70, 0.55),
    ];
    for (i, ((cx, cy, rx, ry), (color, strength))) in spots.iter().zip(pal.blobs).enumerate() {
        let ph = i as f32 * 1.7;
        let drift = vec2((time * 0.05 + ph).sin(), (time * 0.04 + ph * 1.3).cos()) * s * 0.035;
        let c = rect.min + vec2(cx * w, cy * h) + drift;
        blob(painter, c, vec2(rx * s, ry * s) * 0.75, color, strength);
    }
}

/// Senkrechter Verlauf unter einer Linie (für Sparklines und Kurven).
pub fn area_under(painter: &Painter, points: &[Pos2], bottom: f32, color: Color32, top_alpha: f32) {
    if points.len() < 2 {
        return;
    }
    let mut mesh = Mesh::default();
    for p in points {
        mesh.colored_vertex(*p, alpha(color, top_alpha));
        mesh.colored_vertex(pos2(p.x, bottom), alpha(color, 0.0));
    }
    for i in 0..(points.len() as u32 - 1) {
        let a = i * 2;
        mesh.add_triangle(a, a + 1, a + 2);
        mesh.add_triangle(a + 1, a + 3, a + 2);
    }
    painter.add(mesh);
}
