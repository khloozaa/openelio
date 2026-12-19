//! A small software 3D viewer for STL bodies: orbit (drag), pan (right drag), zoom (scroll).
//! Triangles are sorted back to front and drawn as one coloured mesh, so no GPU code is needed.
use eframe::egui::{self, Color32, PointerButton, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use openelio::geometry::{shade, view_rotate};
use openelio::stl::Tri;

pub struct Viewer3D {
    pub yaw: f32,
    pub pitch: f32,
    pub zoom: f32,
    pub pan: [f32; 2],
    pub wire: bool,
    pub show_box: bool,
}

impl Default for Viewer3D {
    fn default() -> Self {
        Self { yaw: 0.6, pitch: 0.35, zoom: 1.0, pan: [0.0, 0.0], wire: false, show_box: true }
    }
}

const PALETTE: [Color32; 6] = [
    Color32::from_rgb(70, 170, 200),
    Color32::from_rgb(230, 150, 70),
    Color32::from_rgb(120, 200, 120),
    Color32::from_rgb(200, 110, 190),
    Color32::from_rgb(220, 200, 90),
    Color32::from_rgb(150, 150, 230),
];

/// Maximum triangles drawn per frame; bigger models are thinned out for display only.
const MAX_TRIS: usize = 60_000;

impl Viewer3D {
    pub fn reset(&mut self) {
        *self = Self { show_box: self.show_box, wire: self.wire, ..Default::default() };
    }

    /// `bodies` are in metres; `selected` is highlighted; `domain` is the (min, max) corners of the fluid box.
    pub fn draw(&mut self, ui: &mut Ui, bodies: &[Vec<Tri>], selected: usize, domain: Option<([f64; 3], [f64; 3])>) -> Rect {
        let (resp, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
        let rect = resp.rect;
        painter.rect_filled(rect, 8.0, Color32::from_rgb(15, 17, 21));

        if resp.dragged_by(PointerButton::Primary) {
            let d = resp.drag_delta();
            self.yaw -= d.x * 0.01;
            self.pitch = (self.pitch + d.y * 0.01).clamp(-1.55, 1.55);
        }
        if resp.dragged_by(PointerButton::Secondary) || resp.dragged_by(PointerButton::Middle) {
            let d = resp.drag_delta();
            self.pan[0] += d.x;
            self.pan[1] += d.y;
        }
        if resp.hovered() {
            let s = ui.input(|i| i.raw_scroll_delta.y);
            if s != 0.0 {
                self.zoom = (self.zoom * (s * 0.003).exp()).clamp(0.1, 100.0);
            }
        }
        if resp.double_clicked() {
            self.reset();
        }

        // bounds of everything shown (the bodies, plus the box when it is on)
        let mut lo = [f32::MAX; 3];
        let mut hi = [f32::MIN; 3];
        let mut grow = |p: [f32; 3]| {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        };
        for b in bodies {
            for t in b {
                for v in t {
                    grow([v[0] as f32, v[1] as f32, v[2] as f32]);
                }
            }
        }
        if self.show_box {
            if let Some((a, b)) = domain {
                grow([a[0] as f32, a[1] as f32, a[2] as f32]);
                grow([b[0] as f32, b[1] as f32, b[2] as f32]);
            }
        }
        if lo[0] > hi[0] {
            painter.text(rect.center(), egui::Align2::CENTER_CENTER, "Add an STL body to see it here", egui::FontId::proportional(16.0), Color32::GRAY);
            return rect;
        }
        let center = [0.5 * (lo[0] + hi[0]), 0.5 * (lo[1] + hi[1]), 0.5 * (lo[2] + hi[2])];
        let radius = ((hi[0] - lo[0]).powi(2) + (hi[1] - lo[1]).powi(2) + (hi[2] - lo[2]).powi(2)).sqrt() * 0.5;
        let scale = rect.width().min(rect.height()) * 0.45 / radius.max(1e-9) * self.zoom;
        let origin = Pos2::new(rect.center().x + self.pan[0], rect.center().y + self.pan[1]);
        let (yaw, pitch) = (self.yaw, self.pitch);
        let project = |p: [f32; 3]| -> (Pos2, f32) {
            let v = view_rotate([p[0] - center[0], p[1] - center[1], p[2] - center[2]], yaw, pitch);
            (Pos2::new(origin.x + v[0] * scale, origin.y - v[2] * scale), v[1])
        };

        // domain box
        if self.show_box {
            if let Some((a, b)) = domain {
                let c: Vec<[f32; 3]> = (0..8)
                    .map(|i| [if i & 1 == 0 { a[0] } else { b[0] } as f32, if i & 2 == 0 { a[1] } else { b[1] } as f32, if i & 4 == 0 { a[2] } else { b[2] } as f32])
                    .collect();
                for (i, j) in [(0, 1), (2, 3), (4, 5), (6, 7), (0, 2), (1, 3), (4, 6), (5, 7), (0, 4), (1, 5), (2, 6), (3, 7)] {
                    painter.line_segment([project(c[i]).0, project(c[j]).0], Stroke::new(1.0, Color32::from_rgb(70, 80, 100)));
                }
            }
        }

        // triangles of all bodies, sorted far to near
        let total: usize = bodies.iter().map(|b| b.len()).sum();
        let step = (total / MAX_TRIS).max(1);
        struct Item {
            depth: f32,
            pts: [Pos2; 3],
            color: Color32,
        }
        let mut items: Vec<Item> = Vec::with_capacity(total / step + 1);
        for (bi, b) in bodies.iter().enumerate() {
            let base = if bi == selected { Color32::from_rgb(255, 215, 90) } else { PALETTE[bi % PALETTE.len()] };
            for t in b.iter().step_by(step) {
                let mut pts = [Pos2::ZERO; 3];
                let mut vs = [[0.0f32; 3]; 3];
                let mut depth = 0.0;
                for k in 0..3 {
                    let w = [t[k][0] as f32, t[k][1] as f32, t[k][2] as f32];
                    let (p, d) = project(w);
                    pts[k] = p;
                    vs[k] = view_rotate([w[0] - center[0], w[1] - center[1], w[2] - center[2]], yaw, pitch);
                    depth += d / 3.0;
                }
                let e1 = [vs[1][0] - vs[0][0], vs[1][1] - vs[0][1], vs[1][2] - vs[0][2]];
                let e2 = [vs[2][0] - vs[0][0], vs[2][1] - vs[0][1], vs[2][2] - vs[0][2]];
                let n = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]];
                let k = shade(n);
                let color = Color32::from_rgb((base.r() as f32 * k) as u8, (base.g() as f32 * k) as u8, (base.b() as f32 * k) as u8);
                items.push(Item { depth, pts, color });
            }
        }
        items.sort_by(|a, b| b.depth.partial_cmp(&a.depth).unwrap_or(std::cmp::Ordering::Equal));

        if self.wire {
            for it in items.iter().take(15_000) {
                painter.add(egui::Shape::closed_line(it.pts.to_vec(), Stroke::new(0.7, it.color)));
            }
        } else {
            let mut mesh = egui::epaint::Mesh::default();
            mesh.reserve_triangles(items.len());
            mesh.reserve_vertices(items.len() * 3);
            for it in &items {
                let i = mesh.vertices.len() as u32;
                for p in it.pts {
                    mesh.colored_vertex(p, it.color);
                }
                mesh.add_triangle(i, i + 1, i + 2);
            }
            painter.add(egui::Shape::mesh(mesh));
        }

        // axis triad (x red, y green, z blue)
        let o = Pos2::new(rect.left() + 40.0, rect.bottom() - 40.0);
        for (axis, color, name) in [([1.0f32, 0.0, 0.0], Color32::from_rgb(230, 80, 80), "x"), ([0.0, 1.0, 0.0], Color32::from_rgb(90, 200, 90), "y"), ([0.0, 0.0, 1.0], Color32::from_rgb(90, 140, 240), "z")] {
            let v = view_rotate(axis, yaw, pitch);
            let tip = Pos2::new(o.x + v[0] * 26.0, o.y - v[2] * 26.0);
            painter.line_segment([o, tip], Stroke::new(2.0, color));
            painter.text(tip + Vec2::new(4.0, -4.0), egui::Align2::LEFT_BOTTOM, name, egui::FontId::monospace(12.0), color);
        }
        painter.text(
            rect.left_top() + Vec2::new(12.0, 8.0),
            egui::Align2::LEFT_TOP,
            if step > 1 { format!("{total} triangles (showing every {step}th)") } else { format!("{total} triangles") },
            egui::FontId::monospace(12.0),
            Color32::from_gray(190),
        );
        painter.rect_stroke(rect, 8.0, Stroke::new(1.0, Color32::from_rgb(52, 58, 70)));
        rect
    }
}
