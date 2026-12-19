//! Visualization maths on a slice plane: fast cell lookup, streamlines, vector sampling, line graphs.
use crate::vtk::{plane_axes, CellData};

/// Grid of bins over the cells that a plane cuts, so "which cell is at this point" is fast.
pub struct SliceIndex {
    pub axis: usize,
    pub a: usize,
    pub b: usize,
    pub cells: Vec<usize>,
    origin: [f32; 2],
    bin: f32,
    nx: usize,
    ny: usize,
    bins: Vec<Vec<u32>>,
}

impl SliceIndex {
    pub fn build(d: &CellData, axis: usize, pos: f32) -> Option<SliceIndex> {
        let cells = d.cells_on_plane(axis, pos);
        if cells.is_empty() {
            return None;
        }
        let (a, b) = plane_axes(axis);
        let mut area = 0.0f32;
        let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
        for &i in &cells {
            let bb = &d.bbox[i];
            area += (bb[3 + a] - bb[a]) * (bb[3 + b] - bb[b]);
            lo = [lo[0].min(bb[a]), lo[1].min(bb[b])];
            hi = [hi[0].max(bb[3 + a]), hi[1].max(bb[3 + b])];
        }
        let bin = (2.0 * (area / cells.len() as f32).sqrt()).max(1e-9);
        let nx = (((hi[0] - lo[0]) / bin).ceil() as usize + 1).clamp(1, 4096);
        let ny = (((hi[1] - lo[1]) / bin).ceil() as usize + 1).clamp(1, 4096);
        let mut bins = vec![Vec::new(); nx * ny];
        for (k, &i) in cells.iter().enumerate() {
            let bb = &d.bbox[i];
            let x0 = (((bb[a] - lo[0]) / bin) as usize).min(nx - 1);
            let x1 = (((bb[3 + a] - lo[0]) / bin) as usize).min(nx - 1);
            let y0 = (((bb[b] - lo[1]) / bin) as usize).min(ny - 1);
            let y1 = (((bb[3 + b] - lo[1]) / bin) as usize).min(ny - 1);
            for y in y0..=y1 {
                for x in x0..=x1 {
                    bins[y * nx + x].push(k as u32);
                }
            }
        }
        Some(SliceIndex { axis, a, b, cells, origin: lo, bin, nx, ny, bins })
    }

    /// Cell (index into the CellData) containing the in-plane point.
    pub fn lookup(&self, d: &CellData, pa: f32, pb: f32) -> Option<usize> {
        let fx = (pa - self.origin[0]) / self.bin;
        let fy = (pb - self.origin[1]) / self.bin;
        if fx < 0.0 || fy < 0.0 {
            return None;
        }
        let (x, y) = (fx as usize, fy as usize);
        if x >= self.nx || y >= self.ny {
            return None;
        }
        for &k in &self.bins[y * self.nx + x] {
            let i = self.cells[k as usize];
            let bb = &d.bbox[i];
            if bb[self.a] <= pa && pa <= bb[3 + self.a] && bb[self.b] <= pb && pb <= bb[3 + self.b] {
                return Some(i);
            }
        }
        None
    }

    /// In-plane velocity components at a point.
    pub fn velocity(&self, d: &CellData, pa: f32, pb: f32) -> Option<[f32; 2]> {
        let i = self.lookup(d, pa, pb)?;
        Some([d.u[i][self.a], d.u[i][self.b]])
    }

    /// Smallest cell edge in the slice (a good streamline step size).
    pub fn min_edge(&self, d: &CellData) -> f32 {
        self.cells
            .iter()
            .map(|&i| {
                let bb = &d.bbox[i];
                (bb[3 + self.a] - bb[self.a]).min(bb[3 + self.b] - bb[self.b])
            })
            .fold(f32::MAX, f32::min)
    }
}

/// Follows the in-plane velocity from `seed` with second-order (midpoint) steps.
/// `dir` is 1.0 to follow the flow and -1.0 to go upstream.
pub fn streamline(d: &CellData, idx: &SliceIndex, seed: [f32; 2], step: f32, max_steps: usize, dir: f32) -> Vec<[f32; 2]> {
    let mut pts = vec![seed];
    let mut p = seed;
    for _ in 0..max_steps {
        let Some(v1) = idx.velocity(d, p[0], p[1]) else { break };
        let n1 = (v1[0] * v1[0] + v1[1] * v1[1]).sqrt();
        if n1 < 1e-6 {
            break;
        }
        let mid = [p[0] + 0.5 * step * dir * v1[0] / n1, p[1] + 0.5 * step * dir * v1[1] / n1];
        let v2 = idx.velocity(d, mid[0], mid[1]).unwrap_or(v1);
        let n2 = (v2[0] * v2[0] + v2[1] * v2[1]).sqrt().max(1e-9);
        let next = [p[0] + step * dir * v2[0] / n2, p[1] + step * dir * v2[1] / n2];
        if idx.lookup(d, next[0], next[1]).is_none() {
            break;
        }
        pts.push(next);
        p = next;
    }
    pts
}

/// Regular grid of seed points over the slice (for streamlines or arrows).
pub fn seed_grid(lo: [f32; 2], hi: [f32; 2], nx: usize, ny: usize) -> Vec<[f32; 2]> {
    let mut v = Vec::with_capacity(nx * ny);
    for j in 0..ny {
        for i in 0..nx {
            v.push([lo[0] + (hi[0] - lo[0]) * (i as f32 + 0.5) / nx as f32, lo[1] + (hi[1] - lo[1]) * (j as f32 + 0.5) / ny as f32]);
        }
    }
    v
}

#[derive(Debug, Clone)]
pub struct LineSample {
    /// distance along the line from its start
    pub s: f32,
    pub speed: f32,
    pub p: f32,
    pub t: Option<f32>,
    pub u: [f32; 3],
}

/// Values along a straight line inside the slice plane (points where no cell is found are skipped).
pub fn sample_line(d: &CellData, idx: &SliceIndex, p0: [f32; 2], p1: [f32; 2], n: usize) -> Vec<LineSample> {
    let len = ((p1[0] - p0[0]).powi(2) + (p1[1] - p0[1]).powi(2)).sqrt();
    let mut out = Vec::new();
    for k in 0..n.max(2) {
        let f = k as f32 / (n.max(2) - 1) as f32;
        let pt = [p0[0] + (p1[0] - p0[0]) * f, p0[1] + (p1[1] - p0[1]) * f];
        if let Some(i) = idx.lookup(d, pt[0], pt[1]) {
            let u = d.u[i];
            out.push(LineSample {
                s: len * f,
                speed: (u[0] * u[0] + u[1] * u[1] + u[2] * u[2]).sqrt(),
                p: d.p[i],
                t: d.t.as_ref().map(|t| t[i]),
                u,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// n x n unit cells in the x-z plane at y in [0,1] (plane y = 0.5), velocity from `f(cx, cz)`.
    fn grid(n: usize, f: impl Fn(f32, f32) -> [f32; 3]) -> CellData {
        let (mut bbox, mut u, mut p) = (Vec::new(), Vec::new(), Vec::new());
        for k in 0..n {
            for i in 0..n {
                let (x, z) = (i as f32, k as f32);
                bbox.push([x, 0.0, z, x + 1.0, 1.0, z + 1.0]);
                u.push(f(x + 0.5, z + 0.5));
                p.push(x);
            }
        }
        CellData { bbox, u, p, t: None, min: [0.0; 3], max: [n as f32, 1.0, n as f32] }
    }

    #[test]
    fn lookup_finds_the_right_cell_and_rejects_outside_points() {
        let d = grid(4, |x, _| [x, 0.0, 0.0]);
        let idx = SliceIndex::build(&d, 1, 0.5).unwrap();
        assert_eq!(idx.cells.len(), 16);
        let i = idx.lookup(&d, 2.3, 1.7).unwrap();
        assert_eq!(d.bbox[i][0], 2.0);
        assert_eq!(d.bbox[i][2], 1.0);
        assert!(idx.lookup(&d, -0.5, 1.0).is_none() && idx.lookup(&d, 9.0, 1.0).is_none());
        assert!(SliceIndex::build(&d, 1, 5.0).is_none());
    }

    #[test]
    fn streamlines_follow_a_uniform_flow() {
        // in-plane velocity (ux, uz) = (1, 0.5): lines of slope 0.5
        let d = grid(10, |_, _| [1.0, 0.0, 0.5]);
        let idx = SliceIndex::build(&d, 1, 0.5).unwrap();
        let line = streamline(&d, &idx, [0.5, 0.5], 0.1, 500, 1.0);
        assert!(line.len() > 50, "line should run across the slice, got {}", line.len());
        for p in &line {
            assert!((p[1] - 0.5 - 0.5 * (p[0] - 0.5)).abs() < 1e-3, "off the expected path: {p:?}");
        }
        let up = streamline(&d, &idx, [5.0, 2.0], 0.1, 500, -1.0);
        assert!(up.last().unwrap()[0] < 5.0, "negative direction goes upstream");
        // stagnant fluid: nothing to follow
        let still = grid(3, |_, _| [0.0, 0.0, 0.0]);
        let si = SliceIndex::build(&still, 1, 0.5).unwrap();
        assert_eq!(streamline(&still, &si, [1.0, 1.0], 0.1, 10, 1.0).len(), 1);
    }

    #[test]
    fn streamlines_stop_at_the_slice_boundary() {
        let d = grid(3, |_, _| [1.0, 0.0, 0.0]);
        let idx = SliceIndex::build(&d, 1, 0.5).unwrap();
        let line = streamline(&d, &idx, [0.2, 1.5], 0.1, 10_000, 1.0);
        assert!(line.last().unwrap()[0] <= 3.0 && line.len() < 100);
    }

    #[test]
    fn line_samples_report_cell_values() {
        let d = grid(4, |x, _| [x, 0.0, 0.0]); // ux equals the cell centre x
        let idx = SliceIndex::build(&d, 1, 0.5).unwrap();
        let s = sample_line(&d, &idx, [0.1, 2.5], [3.9, 2.5], 4);
        assert_eq!(s.len(), 4);
        assert!((s[0].u[0] - 0.5).abs() < 1e-6 && (s[3].u[0] - 3.5).abs() < 1e-6);
        assert!((s[3].s - 3.8).abs() < 1e-4 && s[0].s == 0.0);
        // a line leaving the domain only reports the points inside
        assert!(sample_line(&d, &idx, [2.0, 2.5], [8.0, 2.5], 7).len() < 7);
    }

    #[test]
    fn seed_grid_covers_the_box() {
        let g = seed_grid([0.0, 0.0], [10.0, 4.0], 5, 2);
        assert_eq!(g.len(), 10);
        assert_eq!(g[0], [1.0, 1.0]);
        assert_eq!(g[9], [9.0, 3.0]);
    }

    #[test]
    fn min_edge_is_the_smallest_cell_size() {
        let d = grid(2, |_, _| [1.0, 0.0, 0.0]);
        let idx = SliceIndex::build(&d, 1, 0.5).unwrap();
        assert_eq!(idx.min_edge(&d), 1.0);
    }
}
