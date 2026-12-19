//! Interactive slice of the 3D flow field: pick an axis and a position, colour by U, p or T,
//! show vector arrows, streamlines and mesh edges, probe a line, and export the slice.
//! Scroll = zoom, drag = move, double-click = reset, hover = read values.
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use openelio::flowviz::{sample_line, seed_grid, streamline, LineSample, SliceIndex};
use openelio::vtk::{plane_axes, CellData};

use crate::theme::colormap;

#[derive(Clone, Copy, PartialEq)]
pub enum SField {
    Speed,
    Ux,
    Uy,
    Uz,
    P,
    T,
}

impl SField {
    pub const ALL: [SField; 6] = [SField::Speed, SField::Ux, SField::Uy, SField::Uz, SField::P, SField::T];
    pub fn label(self) -> &'static str {
        match self {
            SField::Speed => "Speed |U| (m/s)",
            SField::Ux => "Ux (m/s)",
            SField::Uy => "Uy (m/s)",
            SField::Uz => "Uz (m/s)",
            SField::P => "Pressure p (m²/s²)",
            SField::T => "Temperature T (K)",
        }
    }
    fn value(self, d: &CellData, i: usize) -> f32 {
        let u = d.u[i];
        match self {
            SField::Speed => (u[0] * u[0] + u[1] * u[1] + u[2] * u[2]).sqrt(),
            SField::Ux => u[0],
            SField::Uy => u[1],
            SField::Uz => u[2],
            SField::P => d.p[i],
            SField::T => d.t.as_ref().map_or(0.0, |t| t[i]),
        }
    }
}

struct Cache {
    key: (usize, u32, u8, bool),
    cells: Vec<usize>,
    vals: Vec<f32>,
    lo: f32,
    hi: f32,
    index: Option<SliceIndex>,
    streams: Option<Vec<Vec<[f32; 2]>>>,
}

pub struct SliceView {
    pub data: CellData,
    pub axis: usize,
    pub pos: f32,
    pub field: SField,
    pub robust: bool,
    pub show_edges: bool,
    pub arrows: bool,
    pub streams: bool,
    pub probe_mode: bool,
    pub probe: [Option<[f32; 2]>; 2],
    zoom: f32,
    pan: [f32; 2],
    cache: Option<Cache>,
}

const AXIS_NAMES: [&str; 3] = ["x", "y", "z"];

impl SliceView {
    pub fn new(data: CellData) -> Self {
        // start with a vertical slice through the middle (plane y = centre), which cuts the body
        let axis = 1;
        let pos = 0.5 * (data.min[axis] + data.max[axis]);
        Self {
            data, axis, pos, field: SField::Speed, robust: true, show_edges: false, arrows: false, streams: false,
            probe_mode: false, probe: [None, None], zoom: 1.0, pan: [0.0, 0.0], cache: None,
        }
    }

    pub fn controls(&mut self, ui: &mut Ui) {
        ui.label("Slice plane normal:");
        ui.horizontal(|ui| {
            for a in 0..3 {
                if ui.selectable_value(&mut self.axis, a, AXIS_NAMES[a]).clicked() {
                    self.pos = 0.5 * (self.data.min[a] + self.data.max[a]);
                    self.reset_view();
                    self.probe = [None, None];
                }
            }
        });
        let (lo, hi) = (self.data.min[self.axis], self.data.max[self.axis]);
        ui.label(format!("Position along {} (m):", AXIS_NAMES[self.axis]));
        ui.add(egui::Slider::new(&mut self.pos, lo..=hi).fixed_decimals(3));
        ui.add_space(4.0);
        ui.label("Colour by:");
        for f in SField::ALL {
            if f == SField::T && self.data.t.is_none() {
                continue; // no temperature in this run
            }
            ui.radio_value(&mut self.field, f, f.label());
        }
        ui.checkbox(&mut self.robust, "Ignore extreme 2 % (clearer colours)");
        ui.checkbox(&mut self.show_edges, "Show mesh cell edges");
        ui.checkbox(&mut self.arrows, "Velocity arrows");
        ui.checkbox(&mut self.streams, "Streamlines (in the plane)");
        if ui.checkbox(&mut self.probe_mode, "Probe a line: click two points").changed() && self.probe_mode {
            self.probe = [None, None];
        }
        if ui.button("Reset view").clicked() {
            self.reset_view();
        }
        ui.weak("Scroll = zoom, drag = move, double-click = reset");
        ui.weak(format!("{} cells in the file", self.data.len()));
    }

    fn reset_view(&mut self) {
        self.zoom = 1.0;
        self.pan = [0.0, 0.0];
    }

    fn ensure_cache(&mut self) {
        let key = (self.axis, self.pos.to_bits(), self.field as u8, self.robust);
        if self.cache.as_ref().map_or(false, |c| c.key == key) {
            return;
        }
        let cells = self.data.cells_on_plane(self.axis, self.pos);
        let vals: Vec<f32> = cells.iter().map(|&i| self.field.value(&self.data, i)).collect();
        let (mut lo, mut hi) = (0.0f32, 1.0f32);
        if !vals.is_empty() {
            let mut sorted = vals.clone();
            sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            let n = sorted.len();
            let (a, b) = if self.robust { (n * 2 / 100, (n * 98 / 100).min(n - 1)) } else { (0, n - 1) };
            lo = sorted[a];
            hi = sorted[b];
            if hi - lo < 1e-12 {
                hi = lo + 1.0;
            }
        }
        let index = SliceIndex::build(&self.data, self.axis, self.pos);
        self.cache = Some(Cache { key, cells, vals, lo, hi, index, streams: None });
    }

    fn ensure_streams(&mut self) {
        let Some(c) = self.cache.as_mut() else { return };
        if c.streams.is_some() {
            return;
        }
        let Some(idx) = &c.index else { return };
        let d = &self.data;
        let (a, b) = plane_axes(self.axis);
        let (lo, hi) = ([d.min[a], d.min[b]], [d.max[a], d.max[b]]);
        let step = ((hi[0] - lo[0]) / 400.0).max(idx.min_edge(d) * 0.5);
        let mut lines = Vec::new();
        for seed in seed_grid(lo, hi, 14, 9) {
            if idx.lookup(d, seed[0], seed[1]).is_none() {
                continue;
            }
            let mut back = streamline(d, idx, seed, step, 800, -1.0);
            back.reverse();
            let fwd = streamline(d, idx, seed, step, 800, 1.0);
            back.extend(fwd.into_iter().skip(1));
            if back.len() > 2 {
                lines.push(back);
            }
        }
        c.streams = Some(lines);
    }

    /// Values along the probe line (empty until two points are picked).
    pub fn probe_samples(&mut self) -> Vec<LineSample> {
        self.ensure_cache();
        let (Some(p0), Some(p1)) = (self.probe[0], self.probe[1]) else { return Vec::new() };
        match self.cache.as_ref().and_then(|c| c.index.as_ref()) {
            Some(idx) => sample_line(&self.data, idx, p0, p1, 240),
            None => Vec::new(),
        }
    }

    pub fn draw(&mut self, ui: &mut Ui) -> Rect {
        self.ensure_cache();
        if self.streams {
            self.ensure_streams();
        }
        // take the cache out so `self` can still be changed (pan, zoom, probe) while drawing
        let Some(cache) = self.cache.take() else { return ui.available_rect_before_wrap() };

        let (resp, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
        let rect = resp.rect;
        painter.rect_filled(rect, 8.0, Color32::from_rgb(15, 17, 21));

        let (a, b) = plane_axes(self.axis);
        let (min, max) = (self.data.min, self.data.max);
        let (ext_a, ext_b) = ((max[a] - min[a]).max(1e-9), (max[b] - min[b]).max(1e-9));
        let base = (rect.width() / ext_a).min(rect.height() / ext_b) * 0.92;
        let scale = base * self.zoom;

        if resp.dragged() && !self.probe_mode {
            let d = resp.drag_delta();
            self.pan[0] -= d.x / scale;
            self.pan[1] += d.y / scale;
        }
        if resp.hovered() {
            let s = ui.input(|i| i.raw_scroll_delta.y);
            if s != 0.0 {
                self.zoom = (self.zoom * (s * 0.003).exp()).clamp(0.2, 400.0);
            }
        }
        if resp.double_clicked() {
            self.reset_view();
        }

        let c = [0.5 * (min[a] + max[a]) + self.pan[0], 0.5 * (min[b] + max[b]) + self.pan[1]];
        let to_screen = |pa: f32, pb: f32| Pos2::new(rect.center().x + (pa - c[0]) * scale, rect.center().y - (pb - c[1]) * scale);
        let to_world = |p: Pos2| [c[0] + (p.x - rect.center().x) / scale, c[1] - (p.y - rect.center().y) / scale];
        let span = cache.hi - cache.lo;

        for (k, &ci) in cache.cells.iter().enumerate() {
            let bb = &self.data.bbox[ci];
            let r = Rect::from_two_pos(to_screen(bb[a], bb[3 + b]), to_screen(bb[3 + a], bb[b]));
            if !rect.intersects(r) {
                continue;
            }
            let t = ((cache.vals[k] - cache.lo) / span) as f64;
            painter.rect_filled(r.expand(0.35), 0.0, colormap(t));
            if self.show_edges && r.width() > 3.0 {
                painter.rect_stroke(r, 0.0, Stroke::new(0.6, Color32::from_black_alpha(150)));
            }
        }

        // streamlines
        if self.streams {
            if let Some(lines) = &cache.streams {
                for l in lines {
                    let pts: Vec<Pos2> = l.iter().map(|p| to_screen(p[0], p[1])).collect();
                    painter.add(egui::Shape::line(pts, Stroke::new(1.1, Color32::from_white_alpha(200))));
                }
            }
        }

        // vector arrows on a regular grid over what is visible
        if self.arrows {
            if let Some(idx) = &cache.index {
                let w0 = to_world(rect.left_top());
                let w1 = to_world(rect.right_bottom());
                let (lo, hi) = ([w0[0].max(min[a]), w1[1].max(min[b])], [w1[0].min(max[a]), w0[1].min(max[b])]);
                if lo[0] < hi[0] && lo[1] < hi[1] {
                    let seeds = seed_grid(lo, hi, 34, 22);
                    let vecs: Vec<([f32; 2], [f32; 2])> = seeds.iter().filter_map(|s| Some((*s, idx.velocity(&self.data, s[0], s[1])?))).collect();
                    let umax = vecs.iter().map(|(_, v)| (v[0] * v[0] + v[1] * v[1]).sqrt()).fold(1e-9, f32::max);
                    let len = (rect.width() / 34.0).min(rect.height() / 22.0) * 0.9;
                    for (s, v) in vecs {
                        let arrow = Vec2::new(v[0], -v[1]) * (len / umax);
                        if arrow.length() > 1.0 {
                            painter.arrow(to_screen(s[0], s[1]), arrow, Stroke::new(1.0, Color32::from_black_alpha(220)));
                        }
                    }
                }
            }
        }

        // probe line
        if self.probe_mode && resp.clicked() {
            if let Some(p) = resp.hover_pos() {
                let w = to_world(p);
                match (self.probe[0], self.probe[1]) {
                    (None, _) | (Some(_), Some(_)) => self.probe = [Some(w), None],
                    (Some(_), None) => self.probe[1] = Some(w),
                }
            }
        }
        for (i, p) in self.probe.iter().enumerate() {
            if let Some(p) = p {
                painter.circle_filled(to_screen(p[0], p[1]), 4.0, if i == 0 { Color32::from_rgb(255, 90, 90) } else { Color32::from_rgb(90, 160, 255) });
            }
        }
        if let (Some(p0), Some(p1)) = (self.probe[0], self.probe[1]) {
            painter.line_segment([to_screen(p0[0], p0[1]), to_screen(p1[0], p1[1])], Stroke::new(2.0, Color32::from_rgb(255, 220, 80)));
        }

        // colour bar
        let bar_w = 16.0;
        let bar_top = rect.top() + 28.0;
        let bar_h = (rect.height() - 56.0).clamp(40.0, 260.0);
        let x = rect.right() - 20.0 - bar_w;
        let steps = 48;
        for s in 0..steps {
            let t = 1.0 - s as f64 / (steps - 1) as f64;
            let y0 = bar_top + bar_h * s as f32 / steps as f32;
            painter.rect_filled(Rect::from_min_size(Pos2::new(x, y0), Vec2::new(bar_w, bar_h / steps as f32 + 0.6)), 0.0, colormap(t));
        }
        let font = FontId::monospace(12.0);
        painter.text(Pos2::new(x - 6.0, bar_top), Align2::RIGHT_TOP, format!("{:.3}", cache.hi), font.clone(), Color32::WHITE);
        painter.text(Pos2::new(x - 6.0, bar_top + bar_h), Align2::RIGHT_BOTTOM, format!("{:.3}", cache.lo), font.clone(), Color32::WHITE);
        painter.text(
            rect.left_top() + Vec2::new(12.0, 8.0),
            Align2::LEFT_TOP,
            format!("{}   |   plane {} = {:.3} m   |   {} cells", self.field.label(), AXIS_NAMES[self.axis], self.pos, cache.cells.len()),
            font,
            Color32::from_gray(210),
        );
        painter.rect_stroke(rect, 8.0, Stroke::new(1.0, Color32::from_rgb(52, 58, 70)));

        // hover readout
        if let Some(p) = resp.hover_pos() {
            let w = to_world(p);
            if let Some(ci) = cache.index.as_ref().and_then(|idx| idx.lookup(&self.data, w[0], w[1])) {
                let u = self.data.u[ci];
                let mut text = format!(
                    "{} = {:.3}, {} = {:.3} m\nU = ({:.3}, {:.3}, {:.3}) m/s\np = {:.4}",
                    AXIS_NAMES[a], w[0], AXIS_NAMES[b], w[1], u[0], u[1], u[2], self.data.p[ci]
                );
                if let Some(t) = &self.data.t {
                    text += &format!("\nT = {:.2} K", t[ci]);
                }
                resp.on_hover_text(text);
            }
        }
        self.cache = Some(cache);
        rect
    }

    /// Writes the cells of the current slice (cell-centre position, U, p, optional T) to a CSV file.
    pub fn export_csv(&mut self, path: &std::path::Path) -> Result<usize, String> {
        self.ensure_cache();
        let cache = self.cache.as_ref().ok_or("nothing to export")?;
        let mut out = String::from("x,y,z,Ux,Uy,Uz,p");
        if self.data.t.is_some() {
            out += ",T";
        }
        out += "\n";
        for &i in &cache.cells {
            let b = &self.data.bbox[i];
            let c = [0.5 * (b[0] + b[3]), 0.5 * (b[1] + b[4]), 0.5 * (b[2] + b[5])];
            let u = self.data.u[i];
            out += &format!("{},{},{},{},{},{},{}", c[0], c[1], c[2], u[0], u[1], u[2], self.data.p[i]);
            if let Some(t) = &self.data.t {
                out += &format!(",{}", t[i]);
            }
            out += "\n";
        }
        std::fs::write(path, out).map_err(|e| e.to_string())?;
        Ok(cache.cells.len())
    }
}
