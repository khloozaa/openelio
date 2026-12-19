//! Geometry Studio: move / rotate / scale bodies, clean degenerate triangles, import STEP through
//! Gmsh, and the maths behind the 3D viewer.
use crate::stl::{info_from_triangles, read_triangles, scale_triangles, StlInfo, Tri};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::process::Command;

/// Placement of one body: rotation about its own centre (degrees, applied x then y then z), then a shift in metres.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BodyXf {
    pub translate: [f64; 3],
    pub rotate_deg: [f64; 3],
}

impl BodyXf {
    pub fn is_identity(&self) -> bool {
        self.translate.iter().all(|v| v.abs() < 1e-15) && self.rotate_deg.iter().all(|v| v.abs() < 1e-12)
    }
}

/// Rotates `p` about `c` by `deg` degrees around x, then y, then z.
pub fn rotate_about(p: [f64; 3], c: [f64; 3], deg: [f64; 3]) -> [f64; 3] {
    let mut v = [p[0] - c[0], p[1] - c[1], p[2] - c[2]];
    let (rx, ry, rz) = (deg[0].to_radians(), deg[1].to_radians(), deg[2].to_radians());
    // about x
    v = [v[0], v[1] * rx.cos() - v[2] * rx.sin(), v[1] * rx.sin() + v[2] * rx.cos()];
    // about y
    v = [v[0] * ry.cos() + v[2] * ry.sin(), v[1], -v[0] * ry.sin() + v[2] * ry.cos()];
    // about z
    v = [v[0] * rz.cos() - v[1] * rz.sin(), v[0] * rz.sin() + v[1] * rz.cos(), v[2]];
    [v[0] + c[0], v[1] + c[1], v[2] + c[2]]
}

fn bbox_center(tris: &[Tri]) -> [f64; 3] {
    let mut min = [f64::MAX; 3];
    let mut max = [f64::MIN; 3];
    for t in tris {
        for v in t {
            for k in 0..3 {
                min[k] = min[k].min(v[k]);
                max[k] = max[k].max(v[k]);
            }
        }
    }
    [0.5 * (min[0] + max[0]), 0.5 * (min[1] + max[1]), 0.5 * (min[2] + max[2])]
}

fn tri_area(t: &Tri) -> f64 {
    let a = [t[1][0] - t[0][0], t[1][1] - t[0][1], t[1][2] - t[0][2]];
    let b = [t[2][0] - t[0][0], t[2][1] - t[0][1], t[2][2] - t[0][2]];
    let c = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    0.5 * (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt()
}

/// Removes triangles with (almost) zero area. Returns how many were removed.
pub fn remove_degenerate(tris: &mut Vec<Tri>) -> usize {
    let c = bbox_center(tris);
    let _ = c;
    let ext = {
        let mut m = 0.0f64;
        for t in tris.iter() {
            for v in t {
                for k in 0..3 {
                    m = m.max(v[k].abs());
                }
            }
        }
        m.max(1e-12)
    };
    let tol = 1e-14 * ext * ext;
    let before = tris.len();
    tris.retain(|t| tri_area(t) > tol);
    before - tris.len()
}

/// Scale (to metres), then rotate about the body centre, then translate; optionally clean up.
/// Returns the prepared triangles and the number of degenerate triangles removed.
pub fn prepare(tris: &[Tri], scale: f64, xf: &BodyXf, cleanup: bool) -> (Vec<Tri>, usize) {
    let mut out: Vec<Tri> = tris.to_vec();
    if (scale - 1.0).abs() > 1e-12 {
        scale_triangles(&mut out, scale);
    }
    if !xf.is_identity() {
        let c = bbox_center(&out);
        for t in out.iter_mut() {
            for v in t.iter_mut() {
                let r = rotate_about(*v, c, xf.rotate_deg);
                *v = [r[0] + xf.translate[0], r[1] + xf.translate[1], r[2] + xf.translate[2]];
            }
        }
    }
    let removed = if cleanup { remove_degenerate(&mut out) } else { 0 };
    (out, removed)
}

pub fn load_prepared(path: &Path, scale: f64, xf: &BodyXf, cleanup: bool) -> Result<(Vec<Tri>, usize), String> {
    let tris = read_triangles(path)?;
    Ok(prepare(&tris, scale, xf, cleanup))
}

/// Size, area and closed-surface check of one body after placement.
pub fn read_info_prepared(path: &Path, scale: f64, xf: &BodyXf, cleanup: bool) -> Result<(StlInfo, usize), String> {
    let (tris, removed) = load_prepared(path, scale, xf, cleanup)?;
    Ok((info_from_triangles(&tris)?, removed))
}

/// Moves a body so its lowest point sits at z = `height` (e.g. standing a car on the road).
pub fn z_offset_to_ground(info: &StlInfo, height: f64) -> f64 {
    height - info.min[2]
}

// ------------------------------------------------------------------ STEP import (needs Gmsh)

pub fn gmsh_available() -> bool {
    Command::new("gmsh").arg("--version").output().map(|o| o.status.success() || !o.stdout.is_empty() || !o.stderr.is_empty()).unwrap_or(false)
}

/// Gmsh command line that turns a STEP file into a surface mesh in STL format.
pub fn gmsh_args(step: &Path, out: &Path, max_size: f64) -> Vec<String> {
    vec![
        step.display().to_string(),
        "-2".into(),
        "-format".into(),
        "stl".into(),
        "-clmax".into(),
        format!("{max_size}"),
        "-o".into(),
        out.display().to_string(),
    ]
}

/// STEP/IGES to STL. STEP files are normally in millimetres, so the result needs the "mm" unit.
pub fn step_to_stl(step: &Path, out: &Path, max_size: f64) -> Result<(), String> {
    if !gmsh_available() {
        return Err("Gmsh is not installed. Install it with: sudo apt install gmsh".into());
    }
    let o = Command::new("gmsh").args(gmsh_args(step, out, max_size)).output().map_err(|e| e.to_string())?;
    if !out.exists() {
        return Err(format!("Gmsh did not create an STL file:\n{}", String::from_utf8_lossy(&o.stdout).lines().rev().take(6).collect::<Vec<_>>().join("\n")));
    }
    Ok(())
}

pub fn is_cad_file(path: &str) -> bool {
    let p = path.to_ascii_lowercase();
    [".step", ".stp", ".iges", ".igs"].iter().any(|e| p.ends_with(e))
}

// ------------------------------------------------------------------ 3D viewer maths (z is up)

/// Rotates a world point into the view: first about z by `yaw`, then about x by `pitch`.
/// After this, x is screen-right, z is screen-up and y is depth (larger = farther away).
pub fn view_rotate(p: [f32; 3], yaw: f32, pitch: f32) -> [f32; 3] {
    let (sy, cy) = yaw.sin_cos();
    let a = [p[0] * cy - p[1] * sy, p[0] * sy + p[1] * cy, p[2]];
    let (sp, cp) = pitch.sin_cos();
    [a[0], a[1] * cp - a[2] * sp, a[1] * sp + a[2] * cp]
}

/// Brightness 0.3..1 of a triangle for a light from the camera's upper left.
pub fn shade(normal_view: [f32; 3]) -> f32 {
    let l = [-0.4f32, -0.6, 0.7];
    let ln = (l[0] * l[0] + l[1] * l[1] + l[2] * l[2]).sqrt();
    let n = (normal_view[0].powi(2) + normal_view[1].powi(2) + normal_view[2].powi(2)).sqrt().max(1e-12);
    let d = (normal_view[0] * l[0] + normal_view[1] * l[1] + normal_view[2] * l[2]) / (n * ln);
    0.3 + 0.7 * d.abs()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stl::sphere_triangles;

    #[test]
    fn rotation_turns_points_about_the_centre() {
        let p = rotate_about([1.0, 0.0, 0.0], [0.0; 3], [0.0, 0.0, 90.0]);
        assert!((p[0]).abs() < 1e-12 && (p[1] - 1.0).abs() < 1e-12);
        let q = rotate_about([2.0, 1.0, 1.0], [1.0, 1.0, 1.0], [0.0, 0.0, 180.0]);
        assert!((q[0] - 0.0).abs() < 1e-12 && (q[1] - 1.0).abs() < 1e-12);
        let r = rotate_about([0.0, 1.0, 0.0], [0.0; 3], [90.0, 0.0, 0.0]);
        assert!((r[2] - 1.0).abs() < 1e-12);
    }

    #[test]
    fn prepare_scales_rotates_and_translates() {
        let tris = sphere_triangles(500.0, [0.0; 3], 12, 24); // 1000 mm wide
        let xf = BodyXf { translate: [2.0, 0.0, 1.0], rotate_deg: [0.0, 0.0, 45.0] };
        let (out, removed) = prepare(&tris, 0.001, &xf, true);
        assert_eq!(removed, 0);
        let info = info_from_triangles(&out).unwrap();
        assert!((info.center()[0] - 2.0).abs() < 1e-6 && (info.center()[2] - 1.0).abs() < 1e-6);
        assert!((info.max_extent() - 1.0).abs() < 0.02, "a rotated sphere keeps its size");
        assert_eq!(info.open_edges, 0);
        assert!(BodyXf::default().is_identity() && !xf.is_identity());
    }

    #[test]
    fn degenerate_triangles_are_removed() {
        let mut tris = sphere_triangles(0.5, [0.0; 3], 12, 24);
        let n = tris.len();
        tris.push([[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]]); // collinear: zero area
        tris.push([[0.1, 0.1, 0.1], [0.1, 0.1, 0.1], [0.3, 0.1, 0.1]]); // repeated vertex
        assert_eq!(remove_degenerate(&mut tris), 2);
        assert_eq!(tris.len(), n);
    }

    #[test]
    fn standing_on_the_ground() {
        let info = info_from_triangles(&sphere_triangles(0.5, [0.0, 0.0, 3.0], 12, 24)).unwrap();
        assert!((z_offset_to_ground(&info, 0.0) + 2.5).abs() < 1e-9);
    }

    #[test]
    fn gmsh_command_line_and_cad_detection() {
        let a = gmsh_args(Path::new("a.step"), Path::new("a.stl"), 0.05);
        assert_eq!(a[0], "a.step");
        assert!(a.contains(&"-2".to_string()) && a.contains(&"stl".to_string()) && a.contains(&"0.05".to_string()));
        assert!(is_cad_file("Part.STEP") && is_cad_file("x.igs") && !is_cad_file("x.stl"));
    }

    #[test]
    fn viewer_rotation_matches_the_conventions() {
        let id = view_rotate([1.0, 2.0, 3.0], 0.0, 0.0);
        assert_eq!(id, [1.0, 2.0, 3.0]);
        let yaw = view_rotate([1.0, 0.0, 0.0], std::f32::consts::FRAC_PI_2, 0.0);
        assert!(yaw[0].abs() < 1e-6 && (yaw[1] - 1.0).abs() < 1e-6);
        let pitch = view_rotate([0.0, 1.0, 0.0], 0.0, std::f32::consts::FRAC_PI_2);
        assert!((pitch[2] - 1.0).abs() < 1e-6);
        // a face turned towards the light is brighter than one turned away at a grazing angle
        assert!(shade([0.4, 0.6, -0.7]) > shade([0.7, 0.0, 0.0]));
        assert!(shade([1.0, 0.0, 0.0]) >= 0.3 && shade([0.0, 0.0, 1.0]) <= 1.0);
    }
}
