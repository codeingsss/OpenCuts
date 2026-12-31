use eframe::egui::{self, Color32 as C, FontFamily, FontId, RichText, Stroke, pos2, vec2};
pub const BG: C = C::from_rgb(11, 13, 17);
pub const PANEL: C = C::from_rgb(26, 29, 35);
pub const LIFT: C = C::from_rgb(39, 43, 51);
pub const BORDER: C = C::from_rgb(55, 60, 70);
pub const MINT: C = C::from_rgb(71, 224, 195);
pub const MUTED: C = C::from_rgb(162, 171, 186);
pub const WHITE: C = C::from_rgb(237, 241, 248);

/// Use an installed Korean typeface without bundling OS fonts.
pub fn apply(ctx: &egui::Context) -> bool {
    let mut fonts = egui::FontDefinitions::default();
    let font = [
        "C:/Windows/Fonts/malgun.ttf",
        "/System/Library/Fonts/AppleSDGothicNeo.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
    ]
    .into_iter()
    .find_map(|file| std::fs::read(file).ok());
    let korean = font.is_some();
    if let Some(data) = font {
        fonts.font_data.insert(
            "System Hangul".into(),
            egui::FontData::from_owned(data).into(),
        );
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            fonts
                .families
                .entry(family)
                .or_default()
                .push("System Hangul".into());
        }
        ctx.set_fonts(fonts);
    }
    let mut style = (*ctx.style()).clone();
    style.visuals = egui::Visuals::dark();
    let v = &mut style.visuals;
    v.panel_fill = PANEL;
    v.window_fill = PANEL;
    v.extreme_bg_color = BG;
    v.faint_bg_color = LIFT;
    v.window_stroke = Stroke::new(1.0_f32, BORDER);
    v.override_text_color = Some(WHITE);
    v.selection.bg_fill = C::from_rgb(22, 100, 93);
    v.selection.stroke = Stroke::new(1.0_f32, MINT);
    v.widgets.inactive.bg_fill = LIFT;
    v.widgets.inactive.weak_bg_fill = LIFT;
    v.widgets.inactive.bg_stroke = Stroke::NONE;
    v.widgets.hovered.weak_bg_fill = C::from_rgb(58, 65, 76);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, BORDER);
    v.widgets.active.weak_bg_fill = C::from_rgb(34, 95, 91);
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, MINT);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    style.spacing.item_spacing = vec2(7., 7.);
    style.spacing.button_padding = vec2(10., 6.);
    style.spacing.interact_size.y = 26.;
    style
        .text_styles
        .insert(egui::TextStyle::Body, FontId::proportional(13.));
    style
        .text_styles
        .insert(egui::TextStyle::Button, FontId::proportional(13.));
    ctx.set_style(style);
    korean
}
pub fn title(ui: &mut egui::Ui, label: &str) {
    ui.label(RichText::new(label).size(15.).strong().color(WHITE));
}
pub fn muted(ui: &mut egui::Ui, label: impl Into<String>) {
    ui.label(RichText::new(label.into()).size(12.).color(MUTED));
}
pub fn primary(label: &str) -> egui::Button<'_> {
    egui::Button::new(RichText::new(label).color(BG).strong())
        .fill(MINT)
        .corner_radius(6.)
}
pub fn card() -> egui::Frame {
    egui::Frame::new()
        .inner_margin(12)
        .fill(PANEL)
        .corner_radius(9.)
}
pub fn logo(ui: &mut egui::Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(31., 28.), egui::Sense::hover());
    let p = ui.painter();
    for (x, y, c) in [(0., 4., MINT), (10., 10., WHITE)] {
        let pts = [(0., 0.), (20., 0.), (11., 14.), (0., 14.), (7., 5.)]
            .map(|(a, b)| r.min + vec2(x + a, y + b));
        p.add(egui::Shape::convex_polygon(pts.to_vec(), c, Stroke::NONE));
    }
}
pub fn clock(ns: u64) -> String {
    let f = ns as u128 * 30 / 1_000_000_000;
    format!(
        "{:02}:{:02}:{:02}:{:02}",
        f / 108000,
        f / 1800 % 60,
        f / 30 % 60,
        f % 30
    )
}
pub fn symbol(ui: &mut egui::Ui, icon: &str, tip: &str, enabled: bool) -> bool {
    let size = if matches!(icon, "play" | "pause") {
        34.
    } else {
        28.
    };
    let (rect, res) = ui.allocate_exact_size(
        vec2(size, size),
        if enabled {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        },
    );
    let p = ui.painter();
    let c = rect.center();
    let point = |x: f32, y: f32| pos2(c.x + x, c.y + y);
    let active = enabled && res.hovered();
    let ink = if !enabled {
        BORDER
    } else if active {
        MINT
    } else {
        WHITE
    };
    let line = |a: (f32, f32), b: (f32, f32)| {
        p.line_segment(
            [point(a.0, a.1), point(b.0, b.1)],
            Stroke::new(1.6_f32, ink),
        );
    };
    let tri = |dir: f32| {
        p.add(egui::Shape::convex_polygon(
            vec![
                point(-4. * dir, -7.),
                point(7. * dir, 0.),
                point(-4. * dir, 7.),
            ],
            ink,
            Stroke::NONE,
        ));
    };
    if active {
        p.rect_filled(rect, 5., LIFT);
    }
    match icon {
        "play" => tri(1.),
        "pause" => {
            for x in [-3., 3.] {
                p.rect_filled(
                    egui::Rect::from_center_size(point(x, 0.), vec2(3., 14.)),
                    1.,
                    ink,
                );
            }
        }
        "back" | "next" => {
            let d = if icon == "back" { -1. } else { 1. };
            tri(d);
            line((8. * d, -7.), (8. * d, 7.));
        }
        "cut" | "cutall" => {
            for y in [-4., 4.] {
                p.circle_stroke(point(-6., y), 2.7, Stroke::new(1.4_f32, ink));
                line((-3., y), (8., -y * 1.5));
            }
            if icon == "cutall" {
                line((9., -8.), (9., 8.));
            }
        }
        "trash" => {
            line((-7., -5.), (7., -5.));
            line((-3., -8.), (3., -8.));
            line((-5., -3.), (-4., 7.));
            line((5., -3.), (4., 7.));
            line((-4., 7.), (4., 7.));
        }
        "ripple" => {
            line((-8., -5.), (-8., 5.));
            line((6., -5.), (6., 5.));
            line((4., 0.), (-5., 0.));
            line((-5., 0.), (-2., -3.));
            line((-5., 0.), (-2., 3.));
        }
        "copy" => {
            for (x, y) in [(-2., -2.), (2., 2.)] {
                p.rect_stroke(
                    egui::Rect::from_center_size(point(x, y), vec2(11., 13.)),
                    2.,
                    Stroke::new(1.3_f32, ink),
                    egui::StrokeKind::Inside,
                );
            }
        }
        "undo" | "redo" => {
            let d = if icon == "undo" { 1. } else { -1. };
            let pts = [
                (-7., -2.),
                (2., -2.),
                (6., 0.),
                (7., 4.),
                (5., 7.),
                (1., 8.),
            ]
            .map(|(x, y)| point(x * d, y));
            p.add(egui::Shape::line(pts.to_vec(), Stroke::new(1.6_f32, ink)));
            line((-7. * d, -2.), (-2. * d, -7.));
            line((-7. * d, -2.), (-2. * d, 3.));
        }
        "fit" => {
            for d in [-1., 1.] {
                line((d * 8., -7.), (d * 8., 7.));
                line((0., 0.), (d * 6., 0.));
                line((d * 6., 0.), (d * 3., -3.));
                line((d * 6., 0.), (d * 3., 3.));
            }
        }
        _ => unreachable!("internal icon"),
    }
    if enabled {
        res.on_hover_text(tip)
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
    } else {
        false
    }
}
