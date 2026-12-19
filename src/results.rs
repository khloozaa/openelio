//! Reads OpenFOAM result files (ASCII) so the GUI can draw them itself.
use std::path::{Path, PathBuf};

pub enum Values {
    Scalar(Vec<f64>),
    Vector(Vec<[f64; 3]>),
}

/// Pulls the per-cell data out of the `internalField` block of a field file.
pub fn parse_internal_field(text: &str) -> Result<Values, String> {
    let kw = text.find("internalField").ok_or("no internalField in file")?;
    let rest = text[kw + "internalField".len()..].trim_start();
    if rest.starts_with("uniform") {
        return Err("field is uniform (no per-cell data yet)".into());
    }
    let lt = rest.find("List<").ok_or("unsupported field format (is writeFormat ascii?)")?;
    let gt = rest[lt..].find('>').ok_or("bad List<...> type")? + lt;
    let kind = &rest[lt + 5..gt];
    let after = &rest[gt + 1..];
    let open = after.find('(').ok_or("missing '('")?;
    let n: usize = after[..open].trim().parse().map_err(|_| "bad cell count")?;
    let body = &after[open + 1..];

    match kind {
        "scalar" => {
            let end = body.find(')').ok_or("missing ')'")?;
            let v: Vec<f64> = body[..end]
                .split_whitespace()
                .map(|t| t.parse::<f64>().map_err(|_| "bad number"))
                .collect::<Result<_, _>>()?;
            if v.len() != n {
                return Err(format!("expected {n} values, found {}", v.len()));
            }
            Ok(Values::Scalar(v))
        }
        "vector" => {
            let mut out = Vec::with_capacity(n);
            let mut s = body;
            for _ in 0..n {
                let a = s.find('(').ok_or("missing vector '('")?;
                let b = s[a..].find(')').ok_or("missing vector ')'")? + a;
                let nums: Vec<f64> = s[a + 1..b]
                    .split_whitespace()
                    .map(|t| t.parse::<f64>().map_err(|_| "bad number"))
                    .collect::<Result<_, _>>()?;
                if nums.len() != 3 {
                    return Err("vector must have 3 components".into());
                }
                out.push([nums[0], nums[1], nums[2]]);
                s = &s[b + 1..];
            }
            Ok(Values::Vector(out))
        }
        other => Err(format!("unsupported field type: {other}")),
    }
}

/// Latest written time folder (ignores 0, which only holds the initial state).
pub fn latest_time(case: &Path) -> Option<(f64, PathBuf)> {
    let mut best: Option<(f64, PathBuf)> = None;
    for e in std::fs::read_dir(case).ok()?.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if let Ok(t) = name.parse::<f64>() {
            if t > 0.0 && e.path().is_dir() && best.as_ref().map_or(true, |b| t > b.0) {
                best = Some((t, e.path()));
            }
        }
    }
    best
}

/// Result of a structured square cavity: `n` x `n` cells, x index varies fastest.
pub struct ResultData {
    pub time: f64,
    pub n: usize,
    pub u: Vec<[f64; 3]>,
    pub p: Vec<f64>,
}

pub fn load(case: &Path) -> Result<ResultData, String> {
    let (time, dir) = latest_time(case).ok_or("no result time folders yet. Run a simulation first")?;
    let read = |name: &str| {
        std::fs::read_to_string(dir.join(name)).map_err(|e| format!("cannot read {name}: {e}"))
    };
    let u = match parse_internal_field(&read("U")?)? {
        Values::Vector(v) => v,
        _ => return Err("U is not a vector field".into()),
    };
    let p = match parse_internal_field(&read("p")?)? {
        Values::Scalar(v) => v,
        _ => return Err("p is not a scalar field".into()),
    };
    let n = (u.len() as f64).sqrt().round() as usize;
    if n * n != u.len() || p.len() != u.len() {
        return Err(format!("expected a square grid, got {} cells", u.len()));
    }
    Ok(ResultData { time, n, u, p })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_scalar_field() {
        let t = "FoamFile { object p; }\ndimensions [0 2 -2 0 0 0 0];\ninternalField   nonuniform List<scalar> \n4\n(\n0.1\n-0.2\n3e-3\n0\n)\n;\nboundaryField {}";
        match parse_internal_field(t).unwrap() {
            Values::Scalar(v) => assert_eq!(v, vec![0.1, -0.2, 0.003, 0.0]),
            _ => panic!("expected scalar"),
        }
    }

    #[test]
    fn parses_vector_field() {
        let t = "internalField   nonuniform List<vector> 2\n(\n(1 2 0)\n(-0.5 0.25 0)\n)\n;";
        match parse_internal_field(t).unwrap() {
            Values::Vector(v) => {
                assert_eq!(v.len(), 2);
                assert_eq!(v[1], [-0.5, 0.25, 0.0]);
            }
            _ => panic!("expected vector"),
        }
    }

    #[test]
    fn rejects_uniform_and_wrong_count() {
        assert!(parse_internal_field("internalField uniform 0;").is_err());
        assert!(parse_internal_field("internalField nonuniform List<scalar> 3 (1 2);").is_err());
    }

    #[test]
    fn loads_latest_time_folder() {
        let dir = std::env::temp_dir().join("yourcfd_results_test");
        let _ = std::fs::remove_dir_all(&dir);
        for t in ["0", "0.25", "0.5"] {
            std::fs::create_dir_all(dir.join(t)).unwrap();
        }
        std::fs::write(
            dir.join("0.5/U"),
            "internalField nonuniform List<vector> 4 ((1 0 0)(0 1 0)(0 0 0)(2 0 0));",
        )
        .unwrap();
        std::fs::write(dir.join("0.5/p"), "internalField nonuniform List<scalar> 4 (1 2 3 4);").unwrap();
        let r = load(&dir).unwrap();
        assert_eq!(r.time, 0.5);
        assert_eq!(r.n, 2);
        assert_eq!(r.u[3][0], 2.0);
    }
}
