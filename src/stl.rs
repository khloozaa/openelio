//! STL geometry: read size/area information and generate a test sphere.
use std::collections::HashMap;
use std::{fs, io, path::Path};

pub type Tri = [[f64; 3]; 3];

#[derive(Clone, Debug)]
pub struct StlInfo {
    pub min: [f64; 3],
    pub max: [f64; 3],
    pub triangles: usize,
    pub area: f64,
    /// Projected (frontal) area seen along x, y and z.
    pub proj_area: [f64; 3],
    /// Edges used by only one triangle (holes). 0 means the surface is closed.
    pub open_edges: usize,
    /// Edges shared by more than two triangles.
    pub nonmanifold_edges: usize,
}

impl StlInfo {
    pub fn size(&self) -> [f64; 3] {
        [self.max[0] - self.min[0], self.max[1] - self.min[1], self.max[2] - self.min[2]]
    }
    /// Largest side of the bounding box (used as the "body length" scale).
    pub fn max_extent(&self) -> f64 {
        self.size().iter().cloned().fold(0.0, f64::max)
    }
    pub fn center(&self) -> [f64; 3] {
        [
            0.5 * (self.min[0] + self.max[0]),
            0.5 * (self.min[1] + self.max[1]),
            0.5 * (self.min[2] + self.max[2]),
        ]
    }
}

fn is_binary(b: &[u8]) -> bool {
    if b.len() < 84 {
        return false;
    }
    let n = u32::from_le_bytes([b[80], b[81], b[82], b[83]]) as usize;
    b.len() == 84 + 50 * n
}

fn parse_binary(b: &[u8]) -> Vec<Tri> {
    let n = u32::from_le_bytes([b[80], b[81], b[82], b[83]]) as usize;
    let f = |o: usize| f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) as f64;
    (0..n)
        .map(|i| {
            let base = 84 + 50 * i + 12; // skip the 12-byte normal
            let mut t = [[0.0; 3]; 3];
            for (v, vert) in t.iter_mut().enumerate() {
                for (c, x) in vert.iter_mut().enumerate() {
                    *x = f(base + 12 * v + 4 * c);
                }
            }
            t
        })
        .collect()
}

fn parse_ascii(b: &[u8]) -> Result<Vec<Tri>, String> {
    let text = String::from_utf8_lossy(b);
    let mut verts: Vec<[f64; 3]> = Vec::new();
    for line in text.lines() {
        let l = line.trim();
        if let Some(rest) = l.strip_prefix("vertex") {
            let nums: Vec<f64> = rest.split_whitespace().filter_map(|t| t.parse().ok()).collect();
            if nums.len() != 3 {
                return Err(format!("bad vertex line: {l}"));
            }
            verts.push([nums[0], nums[1], nums[2]]);
        }
    }
    if verts.is_empty() || verts.len() % 3 != 0 {
        return Err("no valid triangles found: is this an STL file?".into());
    }
    Ok(verts.chunks(3).map(|c| [c[0], c[1], c[2]]).collect())
}

pub fn info_from_triangles(tris: &[Tri]) -> Result<StlInfo, String> {
    if tris.is_empty() {
        return Err("STL has no triangles".into());
    }
    let mut min = [f64::MAX; 3];
    let mut max = [f64::MIN; 3];
    let mut area = 0.0;
    let mut proj = [0.0; 3];
    for t in tris {
        for v in t {
            for c in 0..3 {
                if !v[c].is_finite() {
                    return Err("STL contains NaN or infinite coordinates".into());
                }
                min[c] = min[c].min(v[c]);
                max[c] = max[c].max(v[c]);
            }
        }
        let a = [t[1][0] - t[0][0], t[1][1] - t[0][1], t[1][2] - t[0][2]];
        let b = [t[2][0] - t[0][0], t[2][1] - t[0][1], t[2][2] - t[0][2]];
        let c = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
        area += 0.5 * (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt();
        for k in 0..3 {
            proj[k] += 0.25 * c[k].abs(); // a closed body is seen twice (front and back)
        }
    }

    // Closed-surface check: every edge must be used by exactly two triangles.
    let extent = (0..3).map(|k| max[k] - min[k]).fold(0.0, f64::max);
    let tol = (extent * 1e-6).max(1e-12);
    let key = |p: [f64; 3]| [(p[0] / tol).round() as i64, (p[1] / tol).round() as i64, (p[2] / tol).round() as i64];
    let mut edges: HashMap<([i64; 3], [i64; 3]), u32> = HashMap::with_capacity(tris.len() * 3 / 2);
    for t in tris {
        for k in 0..3 {
            let (p, q) = (key(t[k]), key(t[(k + 1) % 3]));
            if p == q {
                continue; // degenerate edge
            }
            *edges.entry(if p < q { (p, q) } else { (q, p) }).or_default() += 1;
        }
    }
    let open_edges = edges.values().filter(|&&c| c == 1).count();
    let nonmanifold_edges = edges.values().filter(|&&c| c > 2).count();

    Ok(StlInfo { min, max, triangles: tris.len(), area, proj_area: proj, open_edges, nonmanifold_edges })
}

/// Reads an ASCII or binary STL into triangles.
pub fn read_triangles(path: &Path) -> Result<Vec<Tri>, String> {
    let bytes = fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    if is_binary(&bytes) {
        Ok(parse_binary(&bytes))
    } else {
        parse_ascii(&bytes)
    }
}

pub fn scale_triangles(tris: &mut [Tri], factor: f64) {
    for t in tris.iter_mut() {
        for v in t.iter_mut() {
            for c in v.iter_mut() {
                *c *= factor;
            }
        }
    }
}

/// Reads an ASCII or binary STL and returns its size, triangle count and surface area.
pub fn read_info(path: &Path) -> Result<StlInfo, String> {
    read_info_scaled(path, 1.0)
}

/// Same, after multiplying all coordinates by `scale` (0.001 converts millimetres to metres).
pub fn read_info_scaled(path: &Path, scale: f64) -> Result<StlInfo, String> {
    let mut tris = read_triangles(path)?;
    if (scale - 1.0).abs() > 1e-12 {
        scale_triangles(&mut tris, scale);
    }
    info_from_triangles(&tris)
}

/// Combined information for several bodies that are meshed together.
pub fn combine(infos: &[StlInfo]) -> Option<StlInfo> {
    let first = infos.first()?;
    let mut c = first.clone();
    for i in &infos[1..] {
        for k in 0..3 {
            c.min[k] = c.min[k].min(i.min[k]);
            c.max[k] = c.max[k].max(i.max[k]);
            c.proj_area[k] += i.proj_area[k];
        }
        c.triangles += i.triangles;
        c.area += i.area;
        c.open_edges += i.open_edges;
        c.nonmanifold_edges += i.nonmanifold_edges;
    }
    Some(c)
}

/// Closed UV sphere with outward-facing triangles.
pub fn sphere_triangles(radius: f64, center: [f64; 3], n_lat: usize, n_lon: usize) -> Vec<Tri> {
    let v = |i: usize, j: usize| -> [f64; 3] {
        if i == 0 {
            return [center[0], center[1], center[2] + radius];
        }
        if i == n_lat {
            return [center[0], center[1], center[2] - radius];
        }
        let theta = std::f64::consts::PI * i as f64 / n_lat as f64;
        let phi = 2.0 * std::f64::consts::PI * (j % n_lon) as f64 / n_lon as f64;
        [
            center[0] + radius * theta.sin() * phi.cos(),
            center[1] + radius * theta.sin() * phi.sin(),
            center[2] + radius * theta.cos(),
        ]
    };
    let mut tris = Vec::new();
    for i in 0..n_lat {
        for j in 0..n_lon {
            let (a, b, c, d) = (v(i, j), v(i, j + 1), v(i + 1, j), v(i + 1, j + 1));
            if a != b {
                tris.push([a, c, b]);
            }
            if c != d {
                tris.push([b, c, d]);
            }
        }
    }
    tris
}

pub fn write_ascii_stl(path: &Path, name: &str, tris: &[Tri]) -> io::Result<()> {
    let mut s = format!("solid {name}\n");
    for t in tris {
        let a = [t[1][0] - t[0][0], t[1][1] - t[0][1], t[1][2] - t[0][2]];
        let b = [t[2][0] - t[0][0], t[2][1] - t[0][1], t[2][2] - t[0][2]];
        let mut n = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-300);
        n.iter_mut().for_each(|x| *x /= len);
        s += &format!("  facet normal {:e} {:e} {:e}\n    outer loop\n", n[0], n[1], n[2]);
        for v in t {
            s += &format!("      vertex {:e} {:e} {:e}\n", v[0], v[1], v[2]);
        }
        s += "    endloop\n  endfacet\n";
    }
    s += &format!("endsolid {name}\n");
    fs::write(path, s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn sphere_is_closed_and_has_right_size() {
        let tris = sphere_triangles(0.5, [0.0, 0.0, 0.0], 24, 48);
        // closed surface: every edge is shared by exactly two triangles
        let key = |p: [f64; 3]| [(p[0] + 0.0).to_bits(), (p[1] + 0.0).to_bits(), (p[2] + 0.0).to_bits()];
        let mut edges: HashMap<([u64; 3], [u64; 3]), u32> = HashMap::new();
        for t in &tris {
            for k in 0..3 {
                let (a, b) = (key(t[k]), key(t[(k + 1) % 3]));
                *edges.entry(if a < b { (a, b) } else { (b, a) }).or_default() += 1;
            }
        }
        assert!(edges.values().all(|&c| c == 2), "sphere has open or non-manifold edges");

        let info = info_from_triangles(&tris).unwrap();
        assert!((info.max_extent() - 1.0).abs() < 1e-9);
        let exact = 4.0 * std::f64::consts::PI * 0.25;
        assert!((info.area - exact).abs() / exact < 0.02);
        assert_eq!(info.open_edges, 0);
        assert_eq!(info.nonmanifold_edges, 0);
        // frontal area of a sphere is pi r^2, whichever way you look
        let disc = std::f64::consts::PI * 0.25;
        for k in 0..3 {
            assert!((info.proj_area[k] - disc).abs() / disc < 0.03, "axis {k}: {}", info.proj_area[k]);
        }
    }

    #[test]
    fn ascii_round_trip() {
        let dir = std::env::temp_dir().join("yourcfd_stl_test");
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("s.stl");
        let tris = sphere_triangles(2.0, [1.0, 0.0, 0.0], 12, 24);
        write_ascii_stl(&p, "body", &tris).unwrap();
        let info = read_info(&p).unwrap();
        assert_eq!(info.triangles, tris.len());
        assert!((info.min[0] - (-1.0)).abs() < 1e-6 && (info.max[0] - 3.0).abs() < 1e-6);
    }

    #[test]
    fn binary_stl_is_detected() {
        let mut b = vec![0u8; 80];
        b.extend_from_slice(&1u32.to_le_bytes());
        b.extend_from_slice(&[0u8; 12]); // normal
        for v in [[0.0f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 2.0, 0.0]] {
            for c in v {
                b.extend_from_slice(&c.to_le_bytes());
            }
        }
        b.extend_from_slice(&[0u8; 2]);
        let dir = std::env::temp_dir().join("yourcfd_stl_test");
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("bin.stl");
        std::fs::write(&p, b).unwrap();
        let info = read_info(&p).unwrap();
        assert_eq!(info.triangles, 1);
        assert!((info.area - 1.0).abs() < 1e-9);
    }

    #[test]
    fn scaling_converts_millimetres_to_metres() {
        let dir = std::env::temp_dir().join("yourcfd_stl_test");
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("mm.stl");
        write_ascii_stl(&p, "body", &sphere_triangles(500.0, [0.0; 3], 12, 24)).unwrap(); // 1000 mm wide
        assert!((read_info(&p).unwrap().max_extent() - 1000.0).abs() < 1e-6);
        let m = read_info_scaled(&p, 0.001).unwrap();
        assert!((m.max_extent() - 1.0).abs() < 1e-9);
        assert!((m.area - read_info(&p).unwrap().area * 1e-6).abs() < 1e-9);
    }

    #[test]
    fn combining_bodies_takes_the_union() {
        let a = info_from_triangles(&sphere_triangles(0.5, [0.0; 3], 12, 24)).unwrap();
        let b = info_from_triangles(&sphere_triangles(0.5, [3.0, 0.0, 0.0], 12, 24)).unwrap();
        let c = combine(&[a.clone(), b.clone()]).unwrap();
        assert!((c.min[0] + 0.5).abs() < 1e-9 && (c.max[0] - 3.5).abs() < 1e-9);
        assert_eq!(c.triangles, a.triangles + b.triangles);
        assert!(combine(&[]).is_none());
    }

    #[test]
    fn detects_holes() {
        let mut tris = sphere_triangles(0.5, [0.0; 3], 12, 24);
        tris.truncate(tris.len() - 3); // cut a hole in the surface
        let info = info_from_triangles(&tris).unwrap();
        assert!(info.open_edges > 0);
    }

    #[test]
    fn garbage_is_rejected() {
        let dir = std::env::temp_dir().join("yourcfd_stl_test");
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("bad.stl");
        std::fs::write(&p, "hello world").unwrap();
        assert!(read_info(&p).is_err());
    }
}
