//! Farben, Schriften und Grundstil im Liquid-Glass-Look.

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Shadow,
    Stroke, Visuals,
};
use std::sync::Arc;

#[derive(Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub base: Color32,
    /// Weiche Farbflecken des Hintergrunds (Farbe, Deckkraft).
    pub blobs: [(Color32, f32); 5],
    pub text: Color32,
    pub text2: Color32,
    pub text3: Color32,
    /// Deckkraft der Glasfüllung (weiß) in Mitte und am Rand.
    pub glass_center: f32,
    pub glass_edge: f32,
    pub rim: f32,
    pub shadow: Color32,
    pub track: Color32,
    pub separator: Color32,
    pub blue: Color32,
    pub green: Color32,
    pub orange: Color32,
    pub red: Color32,
    pub teal: Color32,
    pub indigo: Color32,
    pub purple: Color32,
}

impl Palette {
    pub fn dark() -> Self {
        Self {
            dark: true,
            base: Color32::from_rgb(7, 9, 18),
            blobs: [
                (Color32::from_rgb(38, 84, 214), 0.55),
                (Color32::from_rgb(0, 170, 190), 0.40),
                (Color32::from_rgb(132, 60, 220), 0.42),
                (Color32::from_rgb(255, 120, 60), 0.26),
                (Color32::from_rgb(20, 40, 120), 0.50),
            ],
            text: Color32::from_rgb(245, 247, 250),
            text2: Color32::from_rgba_unmultiplied(235, 240, 255, 168),
            text3: Color32::from_rgba_unmultiplied(235, 240, 255, 120),
            glass_center: 0.07,
            glass_edge: 0.13,
            rim: 0.55,
            shadow: Color32::from_black_alpha(90),
            track: Color32::from_white_alpha(38),
            separator: Color32::from_white_alpha(22),
            blue: Color32::from_rgb(10, 132, 255),
            green: Color32::from_rgb(48, 209, 88),
            orange: Color32::from_rgb(255, 159, 10),
            red: Color32::from_rgb(255, 69, 58),
            teal: Color32::from_rgb(64, 200, 224),
            indigo: Color32::from_rgb(94, 92, 230),
            purple: Color32::from_rgb(191, 90, 242),
        }
    }

    pub fn light() -> Self {
        Self {
            dark: false,
            base: Color32::from_rgb(232, 237, 246),
            blobs: [
                (Color32::from_rgb(120, 170, 255), 0.60),
                (Color32::from_rgb(110, 230, 210), 0.50),
                (Color32::from_rgb(200, 160, 255), 0.50),
                (Color32::from_rgb(255, 186, 140), 0.50),
                (Color32::from_rgb(150, 200, 255), 0.45),
            ],
            text: Color32::from_rgb(16, 18, 24),
            text2: Color32::from_rgba_unmultiplied(28, 32, 44, 175),
            text3: Color32::from_rgba_unmultiplied(28, 32, 44, 128),
            glass_center: 0.42,
            glass_edge: 0.62,
            rim: 0.95,
            shadow: Color32::from_rgba_unmultiplied(40, 60, 110, 40),
            track: Color32::from_rgba_unmultiplied(30, 40, 70, 30),
            separator: Color32::from_rgba_unmultiplied(30, 40, 70, 24),
            blue: Color32::from_rgb(0, 122, 255),
            green: Color32::from_rgb(52, 199, 89),
            orange: Color32::from_rgb(255, 149, 0),
            red: Color32::from_rgb(255, 59, 48),
            teal: Color32::from_rgb(48, 176, 199),
            indigo: Color32::from_rgb(88, 86, 214),
            purple: Color32::from_rgb(175, 82, 222),
        }
    }

    pub fn get(dark: bool) -> Self {
        if dark { Self::dark() } else { Self::light() }
    }

    /// Ampelfarbe für eine Temperatur.
    pub fn temp_color(&self, t: f32) -> Color32 {
        if t < 50.0 {
            self.teal
        } else if t < 65.0 {
            self.green
        } else if t < 78.0 {
            self.orange
        } else {
            self.red
        }
    }

    /// Text auf farbigen Flächen.
    pub fn on_tint(&self) -> Color32 {
        Color32::WHITE
    }
}

/// Opake Farbe mit Deckkraft `a` (0..1) – liefert vormultipliziertes Color32.
pub fn alpha(c: Color32, a: f32) -> Color32 {
    let [r, g, b, _] = c.to_srgba_unmultiplied();
    Color32::from_rgba_unmultiplied(r, g, b, (a.clamp(0.0, 1.0) * 255.0).round() as u8)
}

/// Skaliert die vorhandene Deckkraft einer Farbe mit `f`.
pub fn fade(c: Color32, f: f32) -> Color32 {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    Color32::from_rgba_unmultiplied(r, g, b, (f32::from(a) * f).round().clamp(0.0, 255.0) as u8)
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let [ar, ag, ab, aa] = a.to_srgba_unmultiplied();
    let [br, bg, bb, ba] = b.to_srgba_unmultiplied();
    let l = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgba_unmultiplied(l(ar, br), l(ag, bg), l(ab, bb), l(aa, ba))
}

#[derive(Clone, Copy)]
pub enum W {
    Regular,
    Semibold,
    Bold,
    Display,
}

pub fn font(size: f32, w: W) -> FontId {
    let family = match w {
        W::Regular => FontFamily::Proportional,
        W::Semibold => FontFamily::Name("semibold".into()),
        W::Bold => FontFamily::Name("bold".into()),
        W::Display => FontFamily::Name("display".into()),
    };
    FontId::new(size, family)
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let add = |fonts: &mut FontDefinitions, name: &str, bytes: &'static [u8]| {
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
    };
    add(
        &mut fonts,
        "inter",
        include_bytes!("../../assets/fonts/Inter-Regular.otf"),
    );
    add(
        &mut fonts,
        "inter-semibold",
        include_bytes!("../../assets/fonts/Inter-SemiBold.otf"),
    );
    add(
        &mut fonts,
        "inter-bold",
        include_bytes!("../../assets/fonts/Inter-Bold.otf"),
    );
    add(
        &mut fonts,
        "inter-display",
        include_bytes!("../../assets/fonts/InterDisplay-Bold.otf"),
    );

    let fallbacks = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let with_fallback = |primary: &str| {
        let mut v = vec![primary.to_owned()];
        v.extend(fallbacks.iter().cloned());
        v
    };
    fonts
        .families
        .insert(FontFamily::Proportional, with_fallback("inter"));
    fonts.families.insert(
        FontFamily::Name("semibold".into()),
        with_fallback("inter-semibold"),
    );
    fonts
        .families
        .insert(FontFamily::Name("bold".into()), with_fallback("inter-bold"));
    fonts.families.insert(
        FontFamily::Name("display".into()),
        with_fallback("inter-display"),
    );
    ctx.set_fonts(fonts);
}

/// egui-Grundstil (Popups, Texteingaben, Scrollbars) passend zur Palette.
pub fn apply_style(ctx: &egui::Context, pal: &Palette) {
    let mut v = if pal.dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    v.panel_fill = Color32::TRANSPARENT;
    v.window_fill = if pal.dark {
        Color32::from_rgba_unmultiplied(30, 34, 48, 245)
    } else {
        Color32::from_rgba_unmultiplied(250, 251, 255, 248)
    };
    v.window_stroke = Stroke::new(
        1.0,
        alpha(Color32::WHITE, if pal.dark { 0.14 } else { 0.9 }),
    );
    v.window_corner_radius = CornerRadius::same(18);
    v.menu_corner_radius = CornerRadius::same(18);
    v.window_shadow = Shadow {
        offset: [0, 10],
        blur: 30,
        spread: 0,
        color: Color32::from_black_alpha(if pal.dark { 110 } else { 40 }),
    };
    v.popup_shadow = v.window_shadow;
    v.override_text_color = Some(pal.text);
    v.selection.bg_fill = alpha(pal.blue, 0.45);
    v.selection.stroke = Stroke::new(1.0, pal.text);
    v.text_cursor.stroke = Stroke::new(2.0, pal.blue);
    v.extreme_bg_color = alpha(
        if pal.dark {
            Color32::WHITE
        } else {
            Color32::BLACK
        },
        0.06,
    );
    for w in [
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
        &mut v.widgets.noninteractive,
    ] {
        w.corner_radius = CornerRadius::same(12);
        w.fg_stroke.color = pal.text;
    }
    v.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    v.widgets.hovered.weak_bg_fill = alpha(pal.blue, 0.18);
    v.widgets.active.weak_bg_fill = alpha(pal.blue, 0.28);
    v.widgets.hovered.bg_stroke = Stroke::NONE;
    v.widgets.noninteractive.bg_stroke.color = pal.separator;

    ctx.set_visuals(v);
    ctx.global_style_mut(|s| {
        s.spacing.item_spacing = egui::vec2(10.0, 10.0);
        s.spacing.button_padding = egui::vec2(12.0, 7.0);
        s.spacing.menu_margin = Margin::same(8);
        s.spacing.scroll.bar_width = 6.0;
        s.spacing.scroll.floating = true;
        s.text_styles
            .insert(egui::TextStyle::Body, font(15.0, W::Regular));
        s.text_styles
            .insert(egui::TextStyle::Button, font(15.0, W::Regular));
    });
}
