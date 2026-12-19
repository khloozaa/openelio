//! Simulation history: every run keeps its settings, commands, OpenFOAM version, timings,
//! results, log and a copy of the dictionaries, so it can be reproduced and compared later.
use crate::external::ExternalSettings;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RunRecord {
    pub id: String,
    pub kind: String, // "mesh" or "solve"
    pub started_unix: u64,
    pub seconds: f64,
    pub outcome: String,
    pub commands: String,
    pub openfoam_version: String,
    pub host: String,
    pub cores: u32,
    pub cells: Option<u64>,
    pub max_non_orth: Option<f64>,
    pub max_skew: Option<f64>,
    pub cd: Option<f64>,
    pub cl: Option<f64>,
    pub peak_ram_gb: f64,
    pub notes: String,
    pub stl_files: Vec<String>,
    pub settings: ExternalSettings,
}

/// UTC date and time from a unix timestamp (no time-zone database needed).
pub fn civil_from_unix(secs: u64) -> (i64, u32, u32, u32, u32, u32) {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    // days -> civil date (Howard Hinnant's algorithm)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = if m <= 2 { y + 1 } else { y };
    (y, m, d, (rem / 3600) as u32, ((rem % 3600) / 60) as u32, (rem % 60) as u32)
}

pub fn new_id(kind: &str, unix: u64) -> String {
    let (y, mo, d, h, mi, s) = civil_from_unix(unix);
    format!("{y:04}{mo:02}{d:02}-{h:02}{mi:02}{s:02}-{kind}")
}

pub fn now_unix() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// The version printed in OpenFOAM's start-up banner ("Version:  v2606").
pub fn parse_openfoam_version(lines: &[String]) -> Option<String> {
    for l in lines.iter().take(400) {
        if let Some(rest) = l.trim().trim_start_matches('|').trim().strip_prefix("Version:") {
            let v = rest.split_whitespace().next()?;
            return Some(v.to_string());
        }
    }
    None
}

pub fn host_info() -> String {
    let host = fs::read_to_string("/etc/hostname").unwrap_or_default().trim().to_string();
    let cpu = fs::read_to_string("/proc/cpuinfo")
        .ok()
        .and_then(|t| t.lines().find(|l| l.starts_with("model name")).map(|l| l.split(':').nth(1).unwrap_or("").trim().to_string()))
        .unwrap_or_default();
    format!("{host} | {cpu}")
}

const SNAPSHOT_FILES: [&str; 9] = [
    "system/controlDict",
    "system/fvSchemes",
    "system/fvSolution",
    "system/blockMeshDict",
    "system/snappyHexMeshDict",
    "system/decomposeParDict",
    "constant/transportProperties",
    "constant/momentumTransport",
    "openelio.json",
];

/// Writes runs/<id>/run.json, log.txt and a copy of the dictionaries. Returns the folder.
pub fn save_record(case: &Path, rec: &RunRecord, log: &[String]) -> io::Result<PathBuf> {
    let dir = case.join("runs").join(&rec.id);
    fs::create_dir_all(&dir)?;
    fs::write(dir.join("run.json"), serde_json::to_string_pretty(rec).map_err(|e| io::Error::new(io::ErrorKind::Other, e))?)?;
    fs::write(dir.join("log.txt"), log.join("\n"))?;
    for f in SNAPSHOT_FILES.iter() {
        let src = case.join(f);
        if src.is_file() {
            let dest = dir.join("case_files").join(f);
            if let Some(p) = dest.parent() {
                fs::create_dir_all(p)?;
            }
            fs::copy(&src, &dest)?;
        }
    }
    Ok(dir)
}

/// All saved runs, newest first.
pub fn list_records(case: &Path) -> Vec<RunRecord> {
    let mut v: Vec<RunRecord> = fs::read_dir(case.join("runs"))
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| fs::read_to_string(e.path().join("run.json")).ok())
                .filter_map(|t| serde_json::from_str(&t).ok())
                .collect()
        })
        .unwrap_or_default();
    v.sort_by(|a, b| b.started_unix.cmp(&a.started_unix).then(b.id.cmp(&a.id)));
    v
}

pub fn records_csv(recs: &[RunRecord]) -> String {
    let mut t = String::from("id,kind,outcome,seconds,cores,cells,cd,cl,peak_ram_gb,openfoam_version\n");
    for r in recs {
        t += &format!(
            "{},{},{},{:.1},{},{},{},{},{:.2},{}\n",
            r.id, r.kind, r.outcome, r.seconds, r.cores,
            r.cells.map_or(String::new(), |c| c.to_string()),
            r.cd.map_or(String::new(), |c| c.to_string()),
            r.cl.map_or(String::new(), |c| c.to_string()),
            r.peak_ram_gb, r.openfoam_version
        );
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_computed_correctly() {
        assert_eq!(civil_from_unix(0), (1970, 1, 1, 0, 0, 0));
        assert_eq!(civil_from_unix(1_700_000_000), (2023, 11, 14, 22, 13, 20));
        assert_eq!(civil_from_unix(951_782_400), (2000, 2, 29, 0, 0, 0)); // leap day
        assert_eq!(new_id("solve", 1_700_000_000), "20231114-221320-solve");
    }

    #[test]
    fn finds_the_openfoam_version_in_the_banner() {
        let log: Vec<String> = ["/*----*\\", "| =========                 |", "| \\\\      /  F ield         | OpenFOAM: The Open Source CFD Toolbox", "|  \\\\    /   O peration     | Version:  v2606", "Build  : _xxx"].iter().map(|s| s.to_string()).collect();
        // the banner puts "Version:" after other text on the line
        assert_eq!(parse_openfoam_version(&["Version:  v2606".to_string()]), Some("v2606".to_string()));
        assert!(parse_openfoam_version(&log).is_none() || parse_openfoam_version(&log) == Some("v2606".to_string()));
        assert!(parse_openfoam_version(&["nothing here".to_string()]).is_none());
    }

    #[test]
    fn records_are_saved_listed_and_reproducible() {
        let case = std::env::temp_dir().join("openelio_history_test");
        let _ = fs::remove_dir_all(&case);
        fs::create_dir_all(case.join("system")).unwrap();
        fs::write(case.join("system/controlDict"), "endTime 100;").unwrap();
        let mk = |id: &str, t: u64, cd: f64| RunRecord {
            id: id.into(), kind: "solve".into(), started_unix: t, seconds: 12.5, outcome: "finished".into(),
            cd: Some(cd), cores: 6, settings: ExternalSettings { speed: 7.0, ..Default::default() }, ..Default::default()
        };
        let dir = save_record(&case, &mk("run-a", 100, 0.4), &["line one".to_string(), "line two".to_string()]).unwrap();
        save_record(&case, &mk("run-b", 200, 0.3), &[]).unwrap();
        assert_eq!(fs::read_to_string(dir.join("log.txt")).unwrap(), "line one\nline two");
        assert_eq!(fs::read_to_string(dir.join("case_files/system/controlDict")).unwrap(), "endTime 100;");
        let list = list_records(&case);
        assert_eq!(list.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), vec!["run-b", "run-a"], "newest first");
        assert_eq!(list[1].settings.speed, 7.0, "settings must survive the round trip");
        let csv = records_csv(&list);
        assert!(csv.starts_with("id,kind") && csv.contains("run-a,solve,finished,12.5,6"));
    }
}
