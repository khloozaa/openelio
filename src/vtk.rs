//! Reads the flow field that `foamToVTK -ascii` writes (legacy VTK, unstructured grid),
//! so the GUI can draw slices without ParaView.
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Per-cell data: bounding box and the cell values of U and p.
pub struct CellData {
    /// [xmin, ymin, zmin, xmax, ymax, zmax] for every cell
    pub bbox: Vec<[f32; 6]>,
    pub u: Vec<[f32; 3]>,
    pub p: Vec<f32>,
    /// Passive temperature field, when the run had one.
    pub t: Option<Vec<f32>>,
    pub min: [f32; 3],
    pub max: [f32; 3],
}

/// The two axes that span a slice plane perpendicular to `axis`.
pub fn plane_axes(axis: usize) -> (usize, usize) {
    match axis {
        0 => (1, 2),
        1 => (0, 2),
        _ => (0, 1),
    }
}

impl CellData {
    pub fn len(&self) -> usize {
        self.bbox.len()
    }
    pub fn is_empty(&self) -> bool {
        self.bbox.is_empty()
    }

    /// Indices of the cells that the plane `coordinate[axis] = pos` cuts through.
    pub fn cells_on_plane(&self, axis: usize, pos: f32) -> Vec<usize> {
        (0..self.bbox.len())
            .filter(|&i| {
                let b = &self.bbox[i];
                b[axis] <= pos && pos <= b[3 + axis]
            })
            .collect()
    }
}

fn num<'a, T: std::str::FromStr>(it: &mut impl Iterator<Item = &'a str>) -> Result<T, String> {
    it.next().and_then(|t| t.parse::<T>().ok()).ok_or_else(|| "unexpected end or bad number in VTK file".to_string())
}

fn read_floats<'a>(it: &mut impl Iterator<Item = &'a str>, n: usize) -> Result<Vec<f32>, String> {
    let mut v = Vec::with_capacity(n);
    for _ in 0..n {
        v.push(num::<f32>(it)?);
    }
    Ok(v)
}

/// Parses legacy ASCII VTK. Understands both the `FIELD attributes` and the `VECTORS` / `SCALARS` styles.
pub fn parse_legacy_vtk(text: &str) -> Result<CellData, String> {
    let mut it = text.split_ascii_whitespace().peekable();
    let mut points: Vec<[f32; 3]> = Vec::new();
    let mut bbox: Vec<[f32; 6]> = Vec::new();
    let mut arrays: HashMap<String, (usize, Vec<f32>)> = HashMap::new();
    let mut in_cell_data = false;
    let mut n_cell_data = 0usize;

    while let Some(tok) = it.next() {
        match tok {
            "POINTS" => {
                let n: usize = num(&mut it)?;
                it.next(); // data type
                let f = read_floats(&mut it, 3 * n)?;
                points = f.chunks(3).map(|c| [c[0], c[1], c[2]]).collect();
            }
            "CELLS" => {
                let n: usize = num(&mut it)?;
                let _size: usize = num(&mut it)?;
                if points.is_empty() {
                    return Err("CELLS found before POINTS".into());
                }
                bbox.reserve(n);
                for _ in 0..n {
                    let k: usize = num(&mut it)?;
                    let mut b = [f32::MAX, f32::MAX, f32::MAX, f32::MIN, f32::MIN, f32::MIN];
                    for _ in 0..k {
                        let idx: usize = num(&mut it)?;
                        let p = points.get(idx).ok_or("cell refers to a missing point")?;
                        for a in 0..3 {
                            b[a] = b[a].min(p[a]);
                            b[3 + a] = b[3 + a].max(p[a]);
                        }
                    }
                    bbox.push(b);
                }
            }
            "CELL_TYPES" => {
                let n: usize = num(&mut it)?;
                for _ in 0..n {
                    it.next();
                }
            }
            "CELL_DATA" => {
                in_cell_data = true;
                n_cell_data = num(&mut it)?;
            }
            "POINT_DATA" => {
                in_cell_data = false;
                it.next();
            }
            "FIELD" => {
                it.next(); // field name
                let count: usize = num(&mut it)?;
                for _ in 0..count {
                    let name = it.next().ok_or("truncated FIELD")?.to_string();
                    let ncomp: usize = num(&mut it)?;
                    let ntuples: usize = num(&mut it)?;
                    it.next(); // data type
                    let v = read_floats(&mut it, ncomp * ntuples)?;
                    if in_cell_data {
                        arrays.insert(name, (ncomp, v));
                    }
                }
            }
            "VECTORS" => {
                let name = it.next().ok_or("truncated VECTORS")?.to_string();
                it.next(); // data type
                let v = read_floats(&mut it, 3 * n_cell_data)?;
                if in_cell_data {
                    arrays.insert(name, (3, v));
                }
            }
            "SCALARS" => {
                let name = it.next().ok_or("truncated SCALARS")?.to_string();
                it.next(); // data type
                if it.peek().map_or(false, |t| t.parse::<usize>().is_ok()) {
                    it.next(); // optional component count
                }
                if it.next() != Some("LOOKUP_TABLE") {
                    return Err("SCALARS without LOOKUP_TABLE".into());
                }
                it.next(); // table name
                let v = read_floats(&mut it, n_cell_data)?;
                if in_cell_data {
                    arrays.insert(name, (1, v));
                }
            }
            _ => {}
        }
    }

    if points.is_empty() || bbox.is_empty() {
        return Err("VTK file has no points or cells".into());
    }
    let (nu, u) = arrays.remove("U").ok_or("no cell data named U in the VTK file")?;
    let (np, p) = arrays.remove("p").ok_or("no cell data named p in the VTK file")?;
    if nu != 3 || np != 1 || u.len() != 3 * bbox.len() || p.len() != bbox.len() {
        return Err(format!(
            "cell count mismatch: {} cells, {} U values, {} p values",
            bbox.len(),
            u.len() / 3,
            p.len()
        ));
    }

    let t = match arrays.remove("T") {
        Some((1, v)) if v.len() == bbox.len() => Some(v),
        _ => None,
    };

    let mut min = [f32::MAX; 3];
    let mut max = [f32::MIN; 3];
    for b in &bbox {
        for a in 0..3 {
            min[a] = min[a].min(b[a]);
            max[a] = max[a].max(b[3 + a]);
        }
    }
    Ok(CellData { bbox, u: u.chunks(3).map(|c| [c[0], c[1], c[2]]).collect(), p, t, min, max })
}

/// The newest `.vtk` file that foamToVTK wrote for the internal mesh (VTK/<case>_<n>.vtk).
pub fn find_latest_vtk(case: &Path) -> Option<PathBuf> {
    let dir = case.join("VTK");
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| e.path().extension().map_or(false, |x| x == "vtk") && e.path().is_file())
        .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok())
        .map(|e| e.path())
}

/// Files above this size would not fit comfortably in memory as text.
const MAX_BYTES: u64 = 2_000_000_000;

pub fn load_vtk(path: &Path) -> Result<CellData, String> {
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > MAX_BYTES {
        return Err(format!(
            "VTK file is {:.1} GB, too large for the in-app viewer. Use ParaView for this case",
            size as f64 / 1e9
        ));
    }
    let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    parse_legacy_vtk(&text)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two unit cubes side by side along x: x in 0..1 and 1..2.
    fn two_cubes(data_block: &str) -> String {
        let mut s = String::from("# vtk DataFile Version 2.0\ncase, Time = 500\nASCII\nDATASET UNSTRUCTURED_GRID\nPOINTS 12 float\n");
        for x in 0..3 {
            for y in 0..2 {
                for z in 0..2 {
                    s += &format!("{x} {y} {z}\n");
                }
            }
        }
        // point index = x*4 + y*2 + z
        let cube = |x0: usize| {
            let mut v = Vec::new();
            for dx in 0..2 {
                for y in 0..2 {
                    for z in 0..2 {
                        v.push((x0 + dx) * 4 + y * 2 + z);
                    }
                }
            }
            v
        };
        s += "CELLS 2 18\n";
        for x0 in 0..2 {
            s += &format!("8 {}\n", cube(x0).iter().map(|i| i.to_string()).collect::<Vec<_>>().join(" "));
        }
        s += "CELL_TYPES 2\n12\n12\n";
        s += data_block;
        s
    }

    #[test]
    fn parses_field_style() {
        let t = two_cubes("CELL_DATA 2\nFIELD attributes 2\np 1 2 float\n1.5\n2.5\nU 3 2 float\n1 0 0\n0 2 0\n");
        let d = parse_legacy_vtk(&t).unwrap();
        assert_eq!(d.len(), 2);
        assert_eq!(d.p, vec![1.5, 2.5]);
        assert_eq!(d.u[1], [0.0, 2.0, 0.0]);
        assert_eq!(d.min, [0.0, 0.0, 0.0]);
        assert_eq!(d.max, [2.0, 1.0, 1.0]);
    }

    #[test]
    fn parses_vectors_scalars_style() {
        let t = two_cubes("CELL_DATA 2\nVECTORS U float\n1 0 0\n0 2 0\nSCALARS p float 1\nLOOKUP_TABLE default\n1.5\n2.5\n");
        let d = parse_legacy_vtk(&t).unwrap();
        assert_eq!(d.p, vec![1.5, 2.5]);
        assert_eq!(d.u[0], [1.0, 0.0, 0.0]);
    }

    #[test]
    fn ignores_time_field_before_cell_data() {
        let t = two_cubes("FIELD attributes 1\nTimeValue 1 1 double\n500\nCELL_DATA 2\nFIELD attributes 2\np 1 2 float\n1\n2\nU 3 2 float\n1 0 0\n1 0 0\n");
        assert!(parse_legacy_vtk(&t).is_ok());
    }

    #[test]
    fn reads_optional_temperature() {
        let with_t = two_cubes("CELL_DATA 2\nFIELD attributes 3\np 1 2 float\n1\n2\nU 3 2 float\n1 0 0\n1 0 0\nT 1 2 float\n300\n310\n");
        assert_eq!(parse_legacy_vtk(&with_t).unwrap().t, Some(vec![300.0, 310.0]));
        let without = two_cubes("CELL_DATA 2\nFIELD attributes 2\np 1 2 float\n1\n2\nU 3 2 float\n1 0 0\n1 0 0\n");
        assert!(parse_legacy_vtk(&without).unwrap().t.is_none());
    }

    #[test]
    fn slices_pick_the_right_cells() {
        let t = two_cubes("CELL_DATA 2\nFIELD attributes 2\np 1 2 float\n1\n2\nU 3 2 float\n1 0 0\n1 0 0\n");
        let d = parse_legacy_vtk(&t).unwrap();
        assert_eq!(d.cells_on_plane(1, 0.5), vec![0, 1]); // plane y = 0.5 cuts both
        assert_eq!(d.cells_on_plane(0, 1.5), vec![1]); // plane x = 1.5 cuts only the second
        assert!(d.cells_on_plane(2, 5.0).is_empty());
        assert_eq!(plane_axes(1), (0, 2));
    }

    #[test]
    fn rejects_missing_or_inconsistent_data() {
        let no_u = two_cubes("CELL_DATA 2\nFIELD attributes 1\np 1 2 float\n1\n2\n");
        assert!(parse_legacy_vtk(&no_u).is_err());
        let short = two_cubes("CELL_DATA 2\nFIELD attributes 2\np 1 1 float\n1\nU 3 2 float\n1 0 0\n1 0 0\n");
        assert!(parse_legacy_vtk(&short).is_err());
        assert!(parse_legacy_vtk("hello").is_err());
    }
}
