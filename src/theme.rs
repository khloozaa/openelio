//! Look and feel: dark theme, teal accent, cards, workflow step bar, colour map.
use eframe::egui::{self, Color32, FontFamily, FontId, RichText, Rounding, Stroke, TextStyle, Ui, Vec2};

pub const ACCENT: Color32 = Color32::from_rgb(45, 190, 170);
pub const GOOD: Color32 = Color32::from_rgb(80, 200, 120);
pub const WARN: Color32 = Color32::from_rgb(240, 180, 60);
pub const BAD: Color32 = Color32::from_rgb(235, 90, 90);
const PANEL: Color32 = Color32::from_rgb(24, 27, 33);
const CARD: Color32 = Color32::from_rgb(33, 37, 45);
const BORDER: Color32 = Color32::from_rgb(52, 58, 70);

pub fn apply(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = PANEL;
    v.window_fill = CARD;
    v.extreme_bg_color = Color32::from_rgb(15, 17, 21);
    v.faint_bg_color = Color32::from_rgb(30, 34, 41);
    v.selection.bg_fill = ACCENT.gamma_multiply(0.45);
    v.selection.stroke = Stroke::new(1.0, ACCENT);
    v.hyperlink_color = ACCENT;
    let r = Rounding::same(8.0);
    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.rounding = r;
    }
    v.widgets.inactive.bg_fill = Color32::from_rgb(44, 49, 59);
    v.widgets.inactive.weak_bg_fill = Color32::from_rgb(44, 49, 59);
    v.widgets.hovered.bg_fill = Color32::from_rgb(58, 66, 80);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(58, 66, 80);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT);
    ctx.set_visuals(v);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = Vec2::new(8.0, 7.0);
    style.spacing.button_padding = Vec2::new(12.0, 6.0);
    style.text_styles = [
        (TextStyle::Heading, FontId::new(22.0, FontFamily::Proportional)),
        (TextStyle::Body, FontId::new(14.5, FontFamily::Proportional)),
        (TextStyle::Button, FontId::new(14.5, FontFamily::Proportional)),
        (TextStyle::Small, FontId::new(12.0, FontFamily::Proportional)),
        (TextStyle::Monospace, FontId::new(13.0, FontFamily::Monospace)),
    ]
    .into();
    ctx.set_style(style);
}

/// A titled rounded panel.
pub fn card(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui)) {
    egui::Frame::none()
        .fill(CARD)
        .rounding(10.0)
        .stroke(Stroke::new(1.0, BORDER))
        .inner_margin(12.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title).strong().size(15.5).color(ACCENT));
            ui.add_space(2.0);
            add(ui);
        });
    ui.add_space(4.0);
}

/// Wide accent-coloured main action button.
pub fn primary_button(ui: &mut Ui, text: &str, enabled: bool) -> bool {
    let (fill, fg) = if enabled { (ACCENT, Color32::from_rgb(10, 20, 20)) } else { (Color32::from_rgb(44, 49, 59), Color32::from_rgb(120, 128, 142)) };
    ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(text).strong().color(fg)).fill(fill).min_size(Vec2::new(ui.available_width(), 34.0)),
    )
    .clicked()
}

pub fn pill(ui: &mut Ui, text: &str, color: Color32) {
    egui::Frame::none()
        .fill(color.gamma_multiply(0.22))
        .stroke(Stroke::new(1.0, color))
        .rounding(12.0)
        .inner_margin(Vec2::new(10.0, 3.0))
        .show(ui, |ui| {
            ui.label(RichText::new(text).color(color).strong());
        });
}

#[derive(Clone, Copy, PartialEq)]
pub enum Step {
    Todo,
    Active,
    Done,
    Failed,
}

/// "1 Geometry > 2 Mesh > 3 Solve > 4 Results" progress bar.
pub fn stepper(ui: &mut Ui, steps: &[(&str, Step)]) {
    ui.horizontal(|ui| {
        for (i, (name, st)) in steps.iter().enumerate() {
            let (color, mark) = match st {
                Step::Todo => (Color32::from_rgb(120, 128, 142), "○"),
                Step::Active => (ACCENT, "◉"),
                Step::Done => (GOOD, "✔"),
                Step::Failed => (BAD, "✖"),
            };
            pill(ui, &format!("{mark}  {}  {name}", i + 1), color);
            if i + 1 < steps.len() {
                ui.label(RichText::new("›").size(18.0).color(Color32::from_rgb(120, 128, 142)));
            }
        }
    });
}

/// Purple -> teal -> yellow colour map (viridis-like). `t` is 0..1.
pub fn colormap(t: f64) -> Color32 {
    const STOPS: [(f64, [u8; 3]); 5] = [
        (0.00, [68, 1, 84]),
        (0.25, [59, 82, 139]),
        (0.50, [33, 145, 140]),
        (0.75, [94, 201, 98]),
        (1.00, [253, 231, 37]),
    ];
    let t = t.clamp(0.0, 1.0);
    for w in STOPS.windows(2) {
        let (t0, c0) = w[0];
        let (t1, c1) = w[1];
        if t <= t1 {
            let f = (t - t0) / (t1 - t0);
            let mix = |a: u8, b: u8| (a as f64 + (b as f64 - a as f64) * f) as u8;
            return Color32::from_rgb(mix(c0[0], c1[0]), mix(c0[1], c1[1]), mix(c0[2], c1[2]));
        }
    }
    Color32::WHITE
}
