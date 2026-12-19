//! Analysis Studio: engineering quantities computed from the simulation data.
use crate::vtk::{plane_axes, CellData};

// ------------------------------------------------------------------ forces and power

#[derive(Debug, Clone, Copy)]
pub struct Forces {
    pub dynamic_pressure: f64, // Pa
    pub drag_n: f64,
    pub lift_n: f64,
    pub drag_power_w: f64, // power needed to push the body through the fluid at this speed
}

pub fn forces(cd: f64, cl: f64, rho: f64, speed: f64, aref: f64) -> Forces {
    let q = 0.5 * rho * speed * speed;
    let drag_n = q * aref * cd;
    Forces { dynamic_pressure: q, drag_n, lift_n: q * aref * cl, drag_power_w: drag_n * speed }
}

// ------------------------------------------------------------------ convergence quality

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    NotEnoughData,
    Converged,
    Converging,
    Oscillating,
    Drifting,
}

impl Verdict {
    pub fn label(self) -> &'static str {
        match self {
            Verdict::NotEnoughData => "not enough data",
            Verdict::Converged => "converged",
            Verdict::Converging => "still settling",
            Verdict::Oscillating => "oscillating",
            Verdict::Drifting => "still drifting",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct SeriesQuality {
    pub mean: f64,
    pub rel_std: f64,
    pub rel_drift: f64,
    pub verdict: Verdict,
}

/// Judges a monitored quantity (for example Cd) from its last 30 %.
/// `rel_std` is the noise around a straight-line trend, `rel_drift` is how far that trend moves over the window,
/// both relative to the mean. A noisy signal is "oscillating" even if its halves happen to differ.
pub fn series_quality(values: &[f64]) -> SeriesQuality {
    if values.len() < 20 {
        return SeriesQuality { mean: values.last().copied().unwrap_or(0.0), rel_std: 0.0, rel_drift: 0.0, verdict: Verdict::NotEnoughData };
    }
    let tail = &values[values.len() - (values.len() * 3 / 10).max(10)..];
    let n = tail.len() as f64;
    let mean = tail.iter().sum::<f64>() / n;
    // least-squares line through the window
    let xm = (n - 1.0) / 2.0;
    let sxx: f64 = (0..tail.len()).map(|i| (i as f64 - xm).powi(2)).sum();
    let sxy: f64 = tail.iter().enumerate().map(|(i, v)| (i as f64 - xm) * (v - mean)).sum();
    let slope = sxy / sxx;
    let sd = (tail.iter().enumerate().map(|(i, v)| (v - (mean + slope * (i as f64 - xm))).powi(2)).sum::<f64>() / n).sqrt();
    let scale = mean.abs().max(1e-12);
    let (rel_std, rel_drift) = (sd / scale, slope * (n - 1.0) / scale);
    let verdict = if rel_std > 0.02 && rel_drift.abs() < 3.0 * rel_std {
        Verdict::Oscillating
    } else if rel_drift.abs() > 0.02 {
        Verdict::Drifting
    } else if rel_std <= 0.005 && rel_drift.abs() <= 0.005 {
        Verdict::Converged
    } else {
        Verdict::Converging
    };
    SeriesQuality { mean, rel_std, rel_drift, verdict }
}

// ------------------------------------------------------------------ mesh independence (GCI)

#[derive(Debug, Clone, Copy)]
pub struct Gci {
    pub order: f64,
    pub ratio: f64,
    pub extrapolated: f64,
    pub gci_fine_percent: f64,
    pub monotonic: bool,
}

/// Grid Convergence Index (Roache) from three solutions on fine, medium and coarse meshes.
/// `n_*` are cell counts; the refinement ratio is taken as the geometric mean of the two ratios.
pub fn gci(f_fine: f64, f_med: f64, f_coarse: f64, n_fine: f64, n_med: f64, n_coarse: f64) -> Option<Gci> {
    if n_fine <= n_med || n_med <= n_coarse || n_coarse <= 0.0 {
        return None;
    }
    let r21 = (n_fine / n_med).cbrt();
    let r32 = (n_med / n_coarse).cbrt();
    let r = (r21 * r32).sqrt();
    let e21 = f_med - f_fine;
    let e32 = f_coarse - f_med;
    if e21.abs() < 1e-15 {
        return Some(Gci { order: f64::NAN, ratio: r, extrapolated: f_fine, gci_fine_percent: 0.0, monotonic: true });
    }
    let q = e32 / e21;
    if q <= 0.0 {
        return Some(Gci { order: f64::NAN, ratio: r, extrapolated: f64::NAN, gci_fine_percent: f64::NAN, monotonic: false });
    }
    let p = q.ln().abs() / r.ln();
    let rp = r.powf(p) - 1.0;
    let ext = f_fine + (f_fine - f_med) / rp;
    let rel = ((f_med - f_fine) / f_fine).abs();
    Some(Gci { order: p, ratio: r, extrapolated: ext, gci_fine_percent: 100.0 * 1.25 * rel / rp, monotonic: true })
}

// ------------------------------------------------------------------ plane analysis (flow rate, pressure, uniformity)

#[derive(Debug, Clone)]
pub struct PlaneStats {
    pub axis: usize,
    pub pos: f32,
    pub cells: usize,
    pub area: f64,
    pub mean_speed: f64,
    /// Volume flow through the plane in the +axis direction (m3/s)
    pub flow_rate: f64,
    /// Area-weighted static pressure (kinematic, m2/s2)
    pub mean_pressure: f64,
    pub mean_temperature: Option<f64>,
    /// 1 = perfectly uniform normal velocity (Weltens index)
    pub uniformity: f64,
}

/// Flow quantities on the plane `coordinate[axis] = pos`, from the cells the plane cuts through.
pub fn plane_stats(d: &CellData, axis: usize, pos: f32) -> Option<PlaneStats> {
    let cells = d.cells_on_plane(axis, pos);
    if cells.is_empty() {
        return None;
    }
    let (a, b) = plane_axes(axis);
    let (mut area, mut q, mut sp, mut pp, mut tt) = (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64);
    let mut areas = Vec::with_capacity(cells.len());
    let mut normals = Vec::with_capacity(cells.len());
    for &i in &cells {
        let bb = &d.bbox[i];
        let ai = ((bb[3 + a] - bb[a]) as f64) * ((bb[3 + b] - bb[b]) as f64);
        let u = d.u[i];
        let un = u[axis] as f64;
        area += ai;
        q += un * ai;
        sp += ((u[0] * u[0] + u[1] * u[1] + u[2] * u[2]) as f64).sqrt() * ai;
        pp += d.p[i] as f64 * ai;
        if let Some(t) = &d.t {
            tt += t[i] as f64 * ai;
        }
        areas.push(ai);
        normals.push(un);
    }
    if area <= 0.0 {
        return None;
    }
    let mean_un = q / area;
    let dev: f64 = normals.iter().zip(&areas).map(|(u, a)| (u - mean_un).abs() * a).sum();
    let uniformity = if mean_un.abs() < 1e-12 { 0.0 } else { 1.0 - dev / (2.0 * mean_un.abs() * area) };
    Some(PlaneStats {
        axis,
        pos,
        cells: cells.len(),
        area,
        mean_speed: sp / area,
        flow_rate: q,
        mean_pressure: pp / area,
        mean_temperature: d.t.as_ref().map(|_| tt / area),
        uniformity,
    })
}

/// Static pressure difference (plane 1 minus plane 2) in Pa, from the kinematic pressures.
pub fn pressure_drop_pa(a: &PlaneStats, b: &PlaneStats, rho: f64) -> f64 {
    (a.mean_pressure - b.mean_pressure) * rho
}

/// Hydraulic power needed to push `q` m3/s through a pressure drop (W).
pub fn pumping_power_w(q: f64, dp_pa: f64) -> f64 {
    (q * dp_pa).abs()
}

// ------------------------------------------------------------------ cost

#[derive(Debug, Clone, Copy)]
pub struct Cost {
    pub core_hours: f64,
    /// cell-updates per core-second (higher is cheaper)
    pub cell_iterations_per_core_s: f64,
}

pub fn cost(cells: f64, iterations: f64, seconds: f64, cores: u32) -> Option<Cost> {
    if seconds <= 0.0 || cores == 0 {
        return None;
    }
    let core_s = seconds * cores as f64;
    Some(Cost { core_hours: core_s / 3600.0, cell_iterations_per_core_s: cells * iterations / core_s })
}

// ------------------------------------------------------------------ polynomial surrogate

/// Least-squares polynomial fit y(x). This is a regression surrogate, not a neural network.
#[derive(Debug, Clone)]
pub struct Surrogate {
    pub degree: usize,
    pub coeffs: Vec<f64>, // lowest power first
    pub rms: f64,
    pub n: usize,
    pub xmin: f64,
    pub xmax: f64,
}

fn solve(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Option<Vec<f64>> {
    let n = b.len();
    for i in 0..n {
        let piv = (i..n).max_by(|&x, &y| a[x][i].abs().partial_cmp(&a[y][i].abs()).unwrap())?;
        if a[piv][i].abs() < 1e-14 {
            return None;
        }
        a.swap(i, piv);
        b.swap(i, piv);
        for r in i + 1..n {
            let f = a[r][i] / a[i][i];
            for c in i..n {
                a[r][c] -= f * a[i][c];
            }
            b[r] -= f * b[i];
        }
    }
    let mut x = vec![0.0; n];
    for i in (0..n).rev() {
        let s: f64 = (i + 1..n).map(|j| a[i][j] * x[j]).sum();
        x[i] = (b[i] - s) / a[i][i];
    }
    Some(x)
}

pub fn fit(xs: &[f64], ys: &[f64], degree: usize) -> Option<Surrogate> {
    let n = xs.len();
    if n != ys.len() || n < degree + 1 || degree > 4 {
        return None;
    }
    // scale x to [-1, 1] for a well-conditioned system
    let (xmin, xmax) = xs.iter().fold((f64::MAX, f64::MIN), |(a, b), &x| (a.min(x), b.max(x)));
    if (xmax - xmin).abs() < 1e-15 {
        return None;
    }
    let t = |x: f64| 2.0 * (x - xmin) / (xmax - xmin) - 1.0;
    let m = degree + 1;
    let mut ata = vec![vec![0.0; m]; m];
    let mut atb = vec![0.0; m];
    for (x, y) in xs.iter().zip(ys) {
        let tx = t(*x);
        let pw: Vec<f64> = (0..m).map(|k| tx.powi(k as i32)).collect();
        for i in 0..m {
            atb[i] += pw[i] * y;
            for j in 0..m {
                ata[i][j] += pw[i] * pw[j];
            }
        }
    }
    let coeffs = solve(ata, atb)?;
    let s = Surrogate { degree, coeffs, rms: 0.0, n, xmin, xmax };
    let rms = (xs.iter().zip(ys).map(|(x, y)| (s.value(*x) - y).powi(2)).sum::<f64>() / n as f64).sqrt();
    Some(Surrogate { rms, ..s })
}

impl Surrogate {
    pub fn value(&self, x: f64) -> f64 {
        let t = 2.0 * (x - self.xmin) / (self.xmax - self.xmin) - 1.0;
        self.coeffs.iter().enumerate().map(|(k, c)| c * t.powi(k as i32)).sum()
    }

    /// (prediction, 1-sigma uncertainty if it can be estimated, true when x is outside the data range)
    pub fn predict(&self, x: f64) -> (f64, Option<f64>, bool) {
        let dof = self.n as f64 - (self.degree + 1) as f64;
        let sigma = if dof > 0.0 { Some(self.rms * (self.n as f64 / dof).sqrt()) } else { None };
        (self.value(x), sigma, x < self.xmin || x > self.xmax)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell(b: [f32; 6], u: [f32; 3], p: f32) -> ([f32; 6], [f32; 3], f32) {
        (b, u, p)
    }

    fn data(cells: &[([f32; 6], [f32; 3], f32)]) -> CellData {
        CellData {
            bbox: cells.iter().map(|c| c.0).collect(),
            u: cells.iter().map(|c| c.1).collect(),
            p: cells.iter().map(|c| c.2).collect(),
            t: None,
            min: [0.0; 3],
            max: [2.0; 3],
        }
    }

    #[test]
    fn forces_follow_the_definition() {
        let f = forces(0.5, 0.1, 1.2, 10.0, 2.0);
        assert!((f.dynamic_pressure - 60.0).abs() < 1e-9);
        assert!((f.drag_n - 60.0).abs() < 1e-9 && (f.lift_n - 12.0).abs() < 1e-9);
        assert!((f.drag_power_w - 600.0).abs() < 1e-9);
    }

    #[test]
    fn convergence_quality_classes() {
        let flat: Vec<f64> = (0..100).map(|i| 0.4 + 1e-4 * (i as f64 * 7.0).sin()).collect();
        assert_eq!(series_quality(&flat).verdict, Verdict::Converged);
        let drifting: Vec<f64> = (0..100).map(|i| 0.3 + 0.002 * i as f64).collect();
        assert_eq!(series_quality(&drifting).verdict, Verdict::Drifting);
        let wobble: Vec<f64> = (0..100).map(|i| 0.4 + 0.05 * (i as f64).sin()).collect();
        assert_eq!(series_quality(&wobble).verdict, Verdict::Oscillating);
        let noisy_drift: Vec<f64> = (0..100).map(|i| 0.3 + 0.004 * i as f64 + 0.002 * (i as f64 * 1.3).sin()).collect();
        assert_eq!(series_quality(&noisy_drift).verdict, Verdict::Drifting);
        assert_eq!(series_quality(&[1.0, 2.0]).verdict, Verdict::NotEnoughData);
    }

    #[test]
    fn gci_recovers_a_second_order_scheme() {
        // exact solution 2.0, error = h^2: fine h=0.25, medium 0.5, coarse 1 (cells scale as 1/h^3)
        let g = gci(2.0625, 2.25, 3.0, 64.0, 8.0, 1.0).unwrap();
        assert!((g.order - 2.0).abs() < 1e-9 && (g.ratio - 2.0).abs() < 1e-9);
        assert!((g.extrapolated - 2.0).abs() < 1e-9);
        assert!(g.gci_fine_percent > 0.0 && g.gci_fine_percent < 5.0 && g.monotonic);
        // oscillating convergence is flagged
        assert!(!gci(1.0, 1.2, 1.1, 64.0, 8.0, 1.0).unwrap().monotonic);
        assert!(gci(1.0, 2.0, 3.0, 1.0, 8.0, 64.0).is_none(), "cell counts must grow with refinement");
    }

    #[test]
    fn plane_flow_rate_pressure_and_uniformity() {
        // two unit cells side by side in y, plane x = 0.5 cuts both
        let d = data(&[
            cell([0.0, 0.0, 0.0, 1.0, 1.0, 1.0], [2.0, 0.0, 0.0], 10.0),
            cell([0.0, 1.0, 0.0, 1.0, 2.0, 1.0], [4.0, 0.0, 0.0], 20.0),
        ]);
        let s = plane_stats(&d, 0, 0.5).unwrap();
        assert_eq!(s.cells, 2);
        assert!((s.area - 2.0).abs() < 1e-9 && (s.flow_rate - 6.0).abs() < 1e-9);
        assert!((s.mean_speed - 3.0).abs() < 1e-9 && (s.mean_pressure - 15.0).abs() < 1e-9);
        assert!((s.uniformity - (1.0 - 1.0 / 6.0)).abs() < 1e-9);
        assert!(plane_stats(&d, 0, 5.0).is_none());
        // identical cells: perfectly uniform
        let same = data(&[
            cell([0.0, 0.0, 0.0, 1.0, 1.0, 1.0], [3.0, 0.0, 0.0], 0.0),
            cell([0.0, 1.0, 0.0, 1.0, 2.0, 1.0], [3.0, 0.0, 0.0], 0.0),
        ]);
        assert!((plane_stats(&same, 0, 0.5).unwrap().uniformity - 1.0).abs() < 1e-12);
    }

    #[test]
    fn pressure_drop_and_pumping_power() {
        let mk = |p: f64| PlaneStats { axis: 0, pos: 0.0, cells: 1, area: 1.0, mean_speed: 1.0, flow_rate: 0.5, mean_pressure: p, mean_temperature: None, uniformity: 1.0 };
        let dp = pressure_drop_pa(&mk(30.0), &mk(10.0), 1000.0);
        assert!((dp - 20_000.0).abs() < 1e-9);
        assert!((pumping_power_w(0.5, dp) - 10_000.0).abs() < 1e-9);
    }

    #[test]
    fn computational_cost() {
        let c = cost(1.0e6, 500.0, 3600.0, 6).unwrap();
        assert!((c.core_hours - 6.0).abs() < 1e-9);
        assert!((c.cell_iterations_per_core_s - 1.0e6 * 500.0 / 21600.0).abs() < 1e-6);
        assert!(cost(1.0, 1.0, 0.0, 6).is_none());
    }

    #[test]
    fn surrogate_fits_a_parabola_exactly_and_reports_extrapolation() {
        let xs = [0.0, 1.0, 2.0, 3.0, 4.0];
        let ys: Vec<f64> = xs.iter().map(|x| 0.5 + 0.1 * x + 0.02 * x * x).collect();
        let s = fit(&xs, &ys, 2).unwrap();
        assert!(s.rms < 1e-12);
        let (v, sigma, out) = s.predict(2.5);
        assert!((v - (0.5 + 0.25 + 0.125)).abs() < 1e-9 && !out);
        assert!(sigma.unwrap() < 1e-9);
        assert!(s.predict(10.0).2, "outside the data range must be flagged");
        assert!(fit(&[1.0, 2.0], &[1.0, 2.0], 2).is_none(), "too few points");
        assert!(fit(&[1.0, 1.0, 1.0], &[1.0, 2.0, 3.0], 1).is_none());
        // exactly determined fits have no uncertainty estimate
        assert!(fit(&[0.0, 1.0, 2.0], &[1.0, 2.0, 5.0], 2).unwrap().predict(1.5).1.is_none());
    }
}
