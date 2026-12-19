//! Validation helpers: compare the cavity result with the Ghia et al. (1982) benchmark.
use crate::results::ResultData;

/// u-velocity along the vertical centre line (x = 0.5) of the lid-driven cavity at Re = 100:
/// (y / L, u / U_lid). Transcribed from Table I of Ghia, Ghia & Shin, J. Comput. Phys. 48 (1982).
/// VERIFY these numbers against the paper before you publish a validation claim.
pub const GHIA_RE100_U: [(f64, f64); 17] = [
    (0.0000, 0.00000),
    (0.0547, -0.03717),
    (0.0625, -0.04192),
    (0.0703, -0.04775),
    (0.1016, -0.06434),
    (0.1719, -0.10150),
    (0.2813, -0.15662),
    (0.4531, -0.21090),
    (0.5000, -0.20581),
    (0.6172, -0.13641),
    (0.7344, 0.00332),
    (0.8516, 0.23151),
    (0.9531, 0.68717),
    (0.9609, 0.73722),
    (0.9688, 0.78871),
    (0.9766, 0.84123),
    (1.0000, 1.00000),
];

/// Normalised u profile at x = 0.5, with the wall (u = 0) and lid (u = 1) as end points.
fn profile(d: &ResultData, lid: f64) -> Vec<(f64, f64)> {
    let n = d.n;
    let u_at = |j: usize| -> f64 {
        let v = |i: usize| d.u[i + j * n][0] / lid;
        if n % 2 == 0 { 0.5 * (v(n / 2 - 1) + v(n / 2)) } else { v(n / 2) }
    };
    let mut pts = vec![(0.0, 0.0)];
    for j in 0..n {
        pts.push(((j as f64 + 0.5) / n as f64, u_at(j)));
    }
    pts.push((1.0, 1.0));
    pts
}

/// Linear interpolation of the centre-line profile at the given y/L values.
pub fn centerline_u(d: &ResultData, lid: f64, ys: &[f64]) -> Vec<f64> {
    let pts = profile(d, lid);
    ys.iter()
        .map(|&y| {
            let k = pts.partition_point(|p| p.0 <= y).clamp(1, pts.len() - 1);
            let (a, b) = (pts[k - 1], pts[k]);
            a.1 + (b.1 - a.1) * (y - a.0) / (b.0 - a.0)
        })
        .collect()
}

pub fn rms_error(sim: &[f64], reference: &[f64]) -> f64 {
    let n = sim.len().min(reference.len()).max(1) as f64;
    (sim.iter().zip(reference).map(|(s, r)| (s - r).powi(2)).sum::<f64>() / n).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_table_is_sane() {
        assert!(GHIA_RE100_U.windows(2).all(|w| w[0].0 < w[1].0), "y must increase");
        assert_eq!(GHIA_RE100_U[0], (0.0, 0.0));
        assert_eq!(GHIA_RE100_U[16], (1.0, 1.0));
        let min = GHIA_RE100_U.iter().map(|p| p.1).fold(f64::MAX, f64::min);
        assert!((min + 0.2109).abs() < 1e-4, "the well-known minimum is -0.2109");
    }

    #[test]
    fn linear_profile_is_interpolated_exactly() {
        // u grows linearly with height: u/U = y/L, which the end points (0 and 1) agree with
        let n = 8;
        let u: Vec<[f64; 3]> = (0..n * n).map(|k| [((k / n) as f64 + 0.5) / n as f64, 0.0, 0.0]).collect();
        let d = ResultData { time: 1.0, n, u, p: vec![0.0; n * n] };
        let ys = [0.1, 0.5, 0.93];
        let got = centerline_u(&d, 1.0, &ys);
        for (g, y) in got.iter().zip(ys) {
            assert!((g - y).abs() < 1e-12, "{g} vs {y}");
        }
        assert!(rms_error(&got, &ys) < 1e-12);
        assert!((rms_error(&[1.0, 1.0], &[0.0, 0.0]) - 1.0).abs() < 1e-12);
    }
}
