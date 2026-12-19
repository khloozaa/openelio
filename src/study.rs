//! Study Manager: parametric sweeps, mesh-independence studies, results table, simple design search.
use crate::external::ExternalSettings;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Param {
    Speed,
    Aoa,
    Intensity,
    /// Shifts every refinement level by the given whole number (mesh independence study).
    MeshLevel,
}

impl Param {
    pub const ALL: [Param; 4] = [Param::Speed, Param::Aoa, Param::Intensity, Param::MeshLevel];
    pub fn label(self) -> &'static str {
        match self {
            Param::Speed => "Inlet speed (m/s)",
            Param::Aoa => "Angle of attack (deg)",
            Param::Intensity => "Turbulence intensity",
            Param::MeshLevel => "Mesh level shift (-1 coarser, +1 finer)",
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            Param::Speed => "speed",
            Param::Aoa => "aoa",
            Param::Intensity => "intensity",
            Param::MeshLevel => "mesh",
        }
    }
    /// A new mesh is needed only when the mesh settings change.
    pub fn remesh(self) -> bool {
        self == Param::MeshLevel
    }
    pub fn apply(self, s: &mut ExternalSettings, v: f64) {
        let shift = |l: u32| (l as i64 + v.round() as i64).clamp(0, 9) as u32;
        match self {
            Param::Speed => s.speed = v,
            Param::Aoa => s.aoa_deg = v,
            Param::Intensity => s.intensity = v,
            Param::MeshLevel => {
                s.surf_min = shift(s.surf_min);
                s.surf_max = shift(s.surf_max);
                s.region_level = shift(s.region_level);
                if s.edge_level > 0 {
                    s.edge_level = shift(s.edge_level);
                }
            }
        }
    }
}

/// "5, 10 20;30" -> [5, 10, 20, 30]
pub fn parse_values(text: &str) -> Vec<f64> {
    text.split(|c: char| c == ',' || c == ';' || c.is_whitespace()).filter_map(|t| t.trim().parse::<f64>().ok()).collect()
}

#[derive(Clone, Debug)]
pub struct RunPlan {
    pub index: usize,
    pub value: f64,
    pub settings: ExternalSettings,
    pub case: PathBuf,
    /// false: copy the mesh of run 0 instead of meshing again
    pub needs_mesh: bool,
}

/// One case folder per value under <root>/study_<param>/run_<i>.
pub fn plan(base: &ExternalSettings, param: Param, values: &[f64], root: &Path) -> Vec<RunPlan> {
    plan_from(base, param, values, root, 0)
}

/// Same, but numbering the runs from `offset` (to add runs to a study that already has some).
pub fn plan_from(base: &ExternalSettings, param: Param, values: &[f64], root: &Path, offset: usize) -> Vec<RunPlan> {
    values
        .iter()
        .enumerate()
        .map(|(k, &v)| {
            let i = offset + k;
            let mut s = base.clone();
            param.apply(&mut s, v);
            RunPlan {
                index: i,
                value: v,
                settings: s,
                case: root.join(format!("study_{}", param.key())).join(format!("run_{i}")),
                needs_mesh: param.remesh() || i == 0,
            }
        })
        .collect()
}

fn copy_dir(src: &Path, dst: &Path) -> io::Result<()> {
    fs::create_dir_all(dst)?;
    for e in fs::read_dir(src)? {
        let e = e?;
        let to = dst.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_dir(&e.path(), &to)?;
        } else {
            fs::copy(e.path(), to)?;
        }
    }
    Ok(())
}

/// Reuses the finished mesh of another run (same geometry and mesh settings).
pub fn copy_mesh(from_case: &Path, to_case: &Path) -> io::Result<()> {
    copy_dir(&from_case.join("constant/polyMesh"), &to_case.join("constant/polyMesh"))
}

#[derive(Clone, Debug, Default)]
pub struct StudyRow {
    pub value: f64,
    pub cells: Option<u64>,
    pub cd: Option<f64>,
    pub cl: Option<f64>,
    pub seconds: f64,
    pub status: String,
}

pub fn rows_csv(param: Param, rows: &[StudyRow]) -> String {
    let mut t = format!("{},cells,Cd,Cl,seconds,status\n", param.key());
    for r in rows {
        t += &format!(
            "{},{},{},{},{:.1},{}\n",
            r.value,
            r.cells.map_or(String::new(), |c| c.to_string()),
            r.cd.map_or(String::new(), |c| c.to_string()),
            r.cl.map_or(String::new(), |c| c.to_string()),
            r.seconds,
            r.status
        );
    }
    t
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Objective {
    MinDrag,
    MaxLift,
    MaxLiftToDrag,
}

impl Objective {
    pub const ALL: [Objective; 3] = [Objective::MinDrag, Objective::MaxLift, Objective::MaxLiftToDrag];
    pub fn label(self) -> &'static str {
        match self {
            Objective::MinDrag => "Minimum drag (Cd)",
            Objective::MaxLift => "Maximum lift (Cl)",
            Objective::MaxLiftToDrag => "Maximum lift-to-drag (Cl/Cd)",
        }
    }
    fn score(self, r: &StudyRow) -> Option<f64> {
        let (cd, cl) = (r.cd?, r.cl?);
        Some(match self {
            Objective::MinDrag => -cd,
            Objective::MaxLift => cl,
            Objective::MaxLiftToDrag => {
                if cd.abs() < 1e-12 {
                    return None;
                }
                cl / cd
            }
        })
    }
}

/// Index of the best finished run for the objective.
pub fn best(rows: &[StudyRow], obj: Objective) -> Option<usize> {
    rows.iter()
        .enumerate()
        .filter_map(|(i, r)| Some((i, obj.score(r)?)))
        .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap())
        .map(|(i, _)| i)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_parsed_from_free_text() {
        assert_eq!(parse_values("5, 10 20;30"), vec![5.0, 10.0, 20.0, 30.0]);
        assert_eq!(parse_values("-2, 0.5, abc"), vec![-2.0, 0.5]);
        assert!(parse_values("").is_empty());
    }

    #[test]
    fn parameters_change_the_right_settings() {
        let mut s = ExternalSettings::default();
        Param::Speed.apply(&mut s, 25.0);
        Param::Aoa.apply(&mut s, 6.0);
        Param::Intensity.apply(&mut s, 0.1);
        assert_eq!((s.speed, s.aoa_deg, s.intensity), (25.0, 6.0, 0.1));
        let base = ExternalSettings::default();
        let mut fine = base.clone();
        Param::MeshLevel.apply(&mut fine, 1.0);
        assert_eq!((fine.surf_min, fine.surf_max, fine.region_level), (base.surf_min + 1, base.surf_max + 1, base.region_level + 1));
        let mut coarse = base.clone();
        Param::MeshLevel.apply(&mut coarse, -9.0);
        assert_eq!((coarse.surf_min, coarse.surf_max), (0, 0), "levels never go below zero");
        assert!(Param::MeshLevel.remesh() && !Param::Speed.remesh());
    }

    #[test]
    fn plans_reuse_the_mesh_unless_the_mesh_changes() {
        let base = ExternalSettings::default();
        let root = Path::new("/tmp/case");
        let p = plan(&base, Param::Speed, &[5.0, 10.0, 20.0], root);
        assert_eq!(p.len(), 3);
        assert_eq!(p[1].settings.speed, 10.0);
        assert_eq!(p[2].case, Path::new("/tmp/case/study_speed/run_2"));
        assert_eq!(p.iter().map(|r| r.needs_mesh).collect::<Vec<_>>(), vec![true, false, false]);
        let m = plan(&base, Param::MeshLevel, &[-1.0, 0.0, 1.0], root);
        assert!(m.iter().all(|r| r.needs_mesh));
        assert_eq!(base.speed, ExternalSettings::default().speed, "the base settings are untouched");
    }

    #[test]
    fn extra_runs_continue_the_numbering_and_reuse_the_mesh() {
        let p = plan_from(&ExternalSettings::default(), Param::Aoa, &[3.0], Path::new("/c"), 4);
        assert_eq!(p[0].index, 4);
        assert_eq!(p[0].case, Path::new("/c/study_aoa/run_4"));
        assert!(!p[0].needs_mesh);
    }

    #[test]
    fn a_finished_mesh_can_be_copied_to_another_run() {
        let dir = std::env::temp_dir().join("openelio_study_test");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("a/constant/polyMesh")).unwrap();
        fs::write(dir.join("a/constant/polyMesh/points"), "pts").unwrap();
        fs::write(dir.join("a/constant/polyMesh/boundary"), "bnd").unwrap();
        copy_mesh(&dir.join("a"), &dir.join("b")).unwrap();
        assert_eq!(fs::read_to_string(dir.join("b/constant/polyMesh/boundary")).unwrap(), "bnd");
        assert!(copy_mesh(&dir.join("missing"), &dir.join("c")).is_err());
    }

    #[test]
    fn results_table_and_best_design() {
        let rows = vec![
            StudyRow { value: 0.0, cd: Some(0.30), cl: Some(0.00), status: "ok".into(), ..Default::default() },
            StudyRow { value: 4.0, cd: Some(0.32), cl: Some(0.60), status: "ok".into(), ..Default::default() },
            StudyRow { value: 8.0, cd: Some(0.55), cl: Some(0.90), status: "ok".into(), ..Default::default() },
            StudyRow { value: 12.0, status: "failed".into(), ..Default::default() },
        ];
        assert_eq!(best(&rows, Objective::MinDrag), Some(0));
        assert_eq!(best(&rows, Objective::MaxLift), Some(2));
        assert_eq!(best(&rows, Objective::MaxLiftToDrag), Some(1), "0.6/0.32 beats 0.9/0.55");
        assert_eq!(best(&rows[3..], Objective::MinDrag), None, "failed runs are ignored");
        let csv = rows_csv(Param::Aoa, &rows);
        assert!(csv.starts_with("aoa,cells,Cd,Cl") && csv.contains("4,,0.32,0.6,0.0,ok"));
    }
}
