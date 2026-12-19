//! Elio: the engineering assistant. It runs entirely on this computer with explicit rules
//! (no cloud service, no guessing): it explains cases, diagnoses OpenFOAM errors, judges convergence,
//! reads mesh reports, and proposes setup changes that the user must approve (and can undo).
use crate::analysis::{forces, series_quality, Verdict};
use crate::external::{Coeffs, ExternalSettings, GroundMode, MeshReport, Turb};
use crate::physics::{Level, FLUIDS};
use crate::stl::StlInfo;
use std::collections::BTreeMap;

#[derive(Clone, Debug)]
pub struct Finding {
    pub level: Level,
    pub title: String,
    pub explanation: String,
    pub fix: String,
}

fn finding(level: Level, title: &str, explanation: &str, fix: &str) -> Finding {
    Finding { level, title: title.into(), explanation: explanation.into(), fix: fix.into() }
}

// ================================================================== error diagnosis

/// Word that follows `marker` in the line.
fn word_after(line: &str, marker: &str) -> Option<String> {
    let rest = line.split(marker).nth(1)?;
    Some(rest.split_whitespace().next()?.trim_matches(|c| c == '\'' || c == '"' || c == ',').to_string())
}

/// Looks for known problems in the log and explains each one in plain words.
pub fn diagnose_log(lines: &[String]) -> Vec<Finding> {
    let mut out: Vec<Finding> = Vec::new();
    let text_has = |needle: &str| lines.iter().any(|l| l.contains(needle));
    let mut push = |f: Finding| {
        if !out.iter().any(|o| o.title == f.title) {
            out.push(f);
        }
    };

    for (i, l) in lines.iter().enumerate() {
        if l.contains("is undefined") && l.contains("keyword") {
            let kw = word_after(l, "keyword ").unwrap_or_default();
            let file = lines[i.saturating_sub(6)..(i + 6).min(lines.len())]
                .iter()
                .find_map(|x| x.contains("file:").then(|| word_after(x, "file:").unwrap_or_default()))
                .unwrap_or_default();
            push(finding(
                Level::Error,
                &format!("Missing setting '{kw}'"),
                &format!("OpenFOAM needs the keyword '{kw}'{} but did not find it.", if file.is_empty() { String::new() } else { format!(" in {file}") }),
                "This usually means the generated case does not match your OpenFOAM version. Send the lines around this error to the developer, or add the keyword by hand in that file.",
            ));
        }
        if l.contains("Unknown") && (l.contains("patchField") || l.contains("function") || l.contains("model")) {
            push(finding(
                Level::Error,
                "Unknown model or boundary type",
                "OpenFOAM does not know one of the names in the setup (a boundary condition, function object or model).",
                "Check the name in the message against your OpenFOAM version. If it is the force coefficients or the temperature function object, untick them and run again.",
            ));
        }
    }

    if text_has("OpenFOAM not found") {
        push(finding(
            Level::Error,
            "OpenFOAM was not found",
            "OpenElio looks for OpenFOAM in /usr/lib/openfoam and could not find its environment file there.",
            "Install OpenFOAM (the ESI apt package), or check that /usr/lib/openfoam/<version>/etc/bashrc exists.",
        ));
    }
    if text_has("Floating point exception") || text_has("sigFpe") || text_has("floating point exception") {
        push(finding(
            Level::Error,
            "The solution diverged (floating point exception)",
            "Numbers became infinite or invalid. This is almost always a numerical blow-up, not a crash of the program.",
            "Lower the under-relaxation (try 0.7), use upwind for velocity, check the mesh quality (non-orthogonality above 65 degrees is a classic cause), and for transient runs lower the maximum Courant number.",
        ));
    }
    if text_has("Zero or negative cell volume") || text_has("negative volume") || text_has("Negative volume") {
        push(finding(
            Level::Error,
            "The mesh has broken cells",
            "Some cells have zero or negative volume, so no solver can work on this mesh.",
            "Regenerate the mesh with fewer refinement levels or a cleaner STL. Check the STL for self-intersections and tiny triangles.",
        ));
    }
    if text_has("std::bad_alloc") || text_has("Out of memory") || text_has("Killed") {
        push(finding(
            Level::Error,
            "The computer ran out of memory",
            "The job needed more RAM than is available, so the system stopped it.",
            "Lower the surface and shell refinement levels, increase the background cell size, close other programs, or use fewer cells per core.",
        ));
    }
    if lines.iter().any(|l| l.contains("command not found")) {
        let cmd = lines.iter().find(|l| l.contains("command not found")).and_then(|l| l.split(':').rev().nth(1)).map(|s| s.trim().to_string()).unwrap_or_default();
        let hint = if cmd.contains("mpirun") {
            "Install OpenMPI: sudo apt install openmpi-bin, or set CPU cores to 1."
        } else if cmd.contains("gmsh") {
            "Install Gmsh: sudo apt install gmsh."
        } else {
            "Make sure OpenFOAM is installed completely (apt packages for the full toolkit) and that its environment loads."
        };
        push(finding(Level::Error, &format!("Program not found: {cmd}"), "A program the workflow needs is not installed or is not on the path.", hint));
    }
    if text_has("There are not enough slots") {
        push(finding(Level::Error, "Not enough MPI slots", "You asked for more processes than the computer offers.", "Lower the number of CPU cores."));
    }
    if text_has("Did not find a cell containing") || text_has("is inside the surface") || text_has("not inside any mesh") || text_has("locationInMesh") {
        push(finding(
            Level::Error,
            "The 'inside the fluid' point is wrong",
            "snappyHexMesh could not start from the point it was given: it is inside the body or outside the box.",
            "Make sure the body is inside the box with room around it, and that the STL is closed.",
        ));
    }
    if text_has("cannot find file") && text_has("polyMesh") {
        push(finding(Level::Error, "No mesh found", "The solver started without a finished mesh.", "Generate the mesh first and wait for 'Mesh OK'."));
    }
    let bounding = lines.iter().filter(|l| l.trim_start().starts_with("bounding ")).count();
    if bounding > 20 {
        push(finding(
            Level::Warning,
            "The turbulence variables are being clipped many times",
            &format!("OpenFOAM printed 'bounding' {bounding} times: turbulence quantities went negative and were forced back."),
            "Use upwind for the turbulence variables, check the inlet turbulence settings and the mesh near the walls.",
        ));
    }
    let maxit = lines.iter().filter(|l| l.contains("No Iterations 1000")).count();
    if maxit > 10 {
        push(finding(
            Level::Warning,
            "The pressure solver hits its iteration limit",
            "The linear pressure solve often needs the maximum number of iterations, which points to a poor mesh or a stiff problem.",
            "Check non-orthogonality and skewness; a coarser or cleaner mesh usually helps.",
        ));
    }
    if lines.iter().any(|l| l.contains("Failed") && l.contains("mesh checks")) {
        push(finding(Level::Warning, "checkMesh found problems", "The mesh fails at least one quality check.", "Open the Mesh Advisor below for the details."));
    }
    if lines.iter().any(|l| l.contains("SIMPLE solution converged")) {
        push(finding(Level::Info, "The steady solution converged", "All residuals fell below the target and the solver stopped by itself.", "Check Cd/Cl for stability before using the result."));
    }
    out
}

// ================================================================== residual trends

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Trend {
    Converged,
    Converging,
    Stalled,
    Oscillating,
    Diverging,
    TooShort,
}

#[derive(Debug, Clone)]
pub struct FieldTrend {
    pub field: String,
    pub last_log10: f64,
    pub drop_orders: f64,
    pub trend: Trend,
    pub note: String,
}

/// Reads residual histories (log10 of the initial residual) and says what each one is doing.
pub fn analyze_residuals(series: &BTreeMap<String, Vec<[f64; 2]>>, target_log10: f64) -> Vec<FieldTrend> {
    series
        .iter()
        .map(|(name, pts)| {
            let v: Vec<f64> = pts.iter().map(|p| p[1]).collect();
            if v.len() < 15 {
                return FieldTrend { field: name.clone(), last_log10: v.last().copied().unwrap_or(0.0), drop_orders: 0.0, trend: Trend::TooShort, note: "too few iterations to judge".into() };
            }
            let last = *v.last().unwrap();
            let first_max = v[..5].iter().cloned().fold(f64::MIN, f64::max);
            let drop = first_max - last;
            let min_so_far = v.iter().cloned().fold(f64::MAX, f64::min);
            let tail = &v[v.len() - (v.len() / 5).max(8)..];
            let mean = tail.iter().sum::<f64>() / tail.len() as f64;
            let sd = (tail.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / tail.len() as f64).sqrt();
            let slope = (tail[tail.len() - 1] - tail[0]) / tail.len() as f64 * 100.0; // orders per 100 iterations
            let (trend, note) = if last > min_so_far + 1.5 && last > -2.0 {
                (Trend::Diverging, "rising by more than 1.5 orders: the run is probably diverging".to_string())
            } else if last <= target_log10 {
                (Trend::Converged, format!("below the target of 1e{target_log10:.0}"))
            } else if sd > 0.3 {
                (Trend::Oscillating, "swings by more than 0.3 orders: oscillating, often a sign of an unsteady flow or too little relaxation".to_string())
            } else if slope.abs() < 0.05 {
                (Trend::Stalled, "flat: it has stopped improving above the target".to_string())
            } else if slope < 0.0 {
                (Trend::Converging, format!("falling by {:.2} orders per 100 iterations", -slope))
            } else {
                (Trend::Diverging, "slowly rising".to_string())
            };
            FieldTrend { field: name.clone(), last_log10: last, drop_orders: drop, trend, note }
        })
        .collect()
}

pub fn overall_advice(trends: &[FieldTrend]) -> Finding {
    let worst = trends.iter().map(|t| t.trend).filter(|t| *t != Trend::TooShort).max();
    match worst {
        None => finding(Level::Info, "Not enough data yet", "Fewer than 15 iterations were recorded.", "Wait a little longer."),
        Some(Trend::Diverging) => finding(Level::Error, "Diverging", "At least one residual keeps rising.", "Stop the run, lower the under-relaxation to 0.7, use upwind schemes, and check the mesh quality."),
        Some(Trend::Oscillating) => finding(Level::Warning, "Oscillating", "A residual swings up and down instead of settling.", "Try lower relaxation or a transient run: the flow may be naturally unsteady."),
        Some(Trend::Stalled) => finding(Level::Warning, "Stalled", "A residual stopped falling above the target.", "Refine the mesh in the wake, use a more robust scheme, or accept the level if forces are steady."),
        Some(Trend::Converging) => finding(Level::Info, "Converging", "All residuals are falling.", "Keep running."),
        Some(Trend::Converged) | Some(Trend::TooShort) => finding(Level::Info, "Converged", "All residuals are below the target.", "Check that Cd and Cl are steady before trusting the result."),
    }
}

// ================================================================== mesh advisor

pub fn mesh_advice(r: &MeshReport) -> Vec<Finding> {
    let mut v = Vec::new();
    match r.max_non_orth {
        Some(n) if n > 70.0 => v.push(finding(Level::Error, &format!("Non-orthogonality {n:.0}° is too high"), "Cells that are badly skewed relative to their neighbours make the pressure equation inaccurate and can crash the solver.", "Reduce refinement jumps, avoid very thin gaps, or add a smoother refinement shell.")),
        Some(n) if n > 65.0 => v.push(finding(Level::Warning, &format!("Non-orthogonality {n:.0}° is high"), "Above 65° OpenFOAM's own limit is reached. The run may need extra correctors.", "Consider a slightly coarser or smoother mesh.")),
        Some(n) if n > 50.0 => v.push(finding(Level::Info, &format!("Non-orthogonality {n:.0}° is acceptable"), "Below 65° is workable, below 50° is comfortable.", "No action needed unless the run struggles.")),
        Some(n) => v.push(finding(Level::Info, &format!("Non-orthogonality {n:.0}° is good"), "Well below the usual limits.", "")),
        None => {}
    }
    match r.max_skew {
        Some(s) if s > 4.0 => v.push(finding(Level::Error, &format!("Skewness {s:.1} is too high"), "Highly skewed faces create large numerical errors.", "Check the STL for sharp slivers and reduce the refinement level near them.")),
        Some(s) if s > 2.0 => v.push(finding(Level::Warning, &format!("Skewness {s:.1} is elevated"), "Values above about 2 begin to degrade accuracy.", "Watch the results near the body surface.")),
        Some(s) => v.push(finding(Level::Info, &format!("Skewness {s:.2} is good"), "", "")),
        None => {}
    }
    if let Some(c) = r.cells {
        if c < 50_000 {
            v.push(finding(Level::Warning, &format!("Only {c} cells"), "A mesh this small rarely resolves a 3D wake or boundary layer.", "Increase the refinement and run a mesh independence study."));
        } else if c > 20_000_000 {
            v.push(finding(Level::Warning, &format!("{c} cells is very large"), "Memory and run time will be high on a desktop computer.", "Check that you really need this resolution."));
        }
    }
    if r.ok == Some(false) {
        v.push(finding(Level::Error, "checkMesh failed", "At least one mandatory check failed.", "Read the checkMesh section of the log, fix the cause, and mesh again."));
    }
    v
}

// ================================================================== explain, interpret, methodology

pub fn explain_case(info: Option<&StlInfo>, bodies: usize, s: &ExternalSettings, mesh: Option<&MeshReport>) -> String {
    let mut t = String::new();
    let Some(info) = info else { return "No geometry is loaded yet. Add an STL body on the Geometry tab.".into() };
    let l = info.max_extent();
    let re = s.speed * l / s.nu;
    let fluid = FLUIDS.iter().find(|f| (f.nu - s.nu).abs() / f.nu < 0.05).map_or("a fluid with the given viscosity", |f| f.name);
    t += &format!("This case simulates {} {}, {:.2} m long, in {fluid} moving at {} m/s", bodies, if bodies == 1 { "body" } else { "bodies" }, l, s.speed);
    if s.aoa_deg != 0.0 {
        t += &format!(" at {}° angle of attack", s.aoa_deg);
    }
    t += &format!(". The Reynolds number is {re:.2e}, so the flow is {}.", if re < 2.0e3 { "laminar" } else if re < 1.0e5 { "transitional to turbulent" } else { "fully turbulent" });
    t += &format!(" It is solved as {} with the {} model", if s.transient { "a transient (time-dependent) run" } else { "a steady run" }, s.turbulence.label());
    t += &format!(", on {} CPU {}.", s.cores, if s.cores == 1 { "core" } else { "cores" });
    if s.ground_plane {
        t += &format!(" A ground plane ({}) sits under the body.", s.ground.label().to_lowercase());
    }
    if s.heat {
        t += &format!(" A passive temperature field is carried with the flow (air {} °C, body {} °C).", s.t_inlet_c, s.t_wall_c);
    }
    match mesh {
        Some(m) if m.cells.is_some() => {
            t += &format!(" The mesh has {} cells and {}.", m.cells.unwrap(), if m.ok == Some(true) { "passes checkMesh" } else { "has quality problems" });
        }
        _ => t += " No mesh has been generated yet.",
    }
    t
}

pub fn interpret_results(info: &StlInfo, s: &ExternalSettings, coeffs: Option<&Coeffs>) -> Vec<String> {
    let mut v = Vec::new();
    let Some(c) = coeffs else { return vec!["No force coefficients are available yet.".into()] };
    let q = series_quality(&c.cd);
    let (cd, cl) = c.mean_last(50).unwrap_or((0.0, 0.0));
    let f = forces(cd, cl, s.rho, s.speed, info.proj_area[0]);
    v.push(format!("Cd = {cd:.4}, Cl = {cl:.4} (mean of the last 50 samples). The dynamic pressure is {:.1} Pa.", f.dynamic_pressure));
    v.push(format!("With the reference area of {:.3} m², the drag force is {:.2} N and the lift force {:.2} N. Overcoming the drag at this speed takes about {:.1} W.", info.proj_area[0], f.drag_n, f.lift_n, f.drag_power_w));
    match q.verdict {
        Verdict::Converged => v.push("The drag coefficient is steady: its last 30 % varies by less than 0.5 %.".into()),
        Verdict::NotEnoughData => v.push("Too few samples to judge whether Cd is steady.".into()),
        other => v.push(format!("The drag coefficient is {}: noise {:.1} %, trend {:+.1} %. Do not report it yet.", other.label(), 100.0 * q.rel_std, 100.0 * q.rel_drift)),
    }
    if cd.abs() > 1e-9 && (cl / cd).abs() > 0.5 {
        v.push(format!("Lift-to-drag ratio is {:.2}: the body behaves like a lifting surface.", cl / cd));
    }
    if cl.abs() > 0.02 && s.aoa_deg == 0.0 && !s.ground_plane {
        v.push("Lift is not zero although the flow is symmetric. Check whether the body is symmetric or whether the mesh/solution is not yet converged.".into());
    }
    v.push("These are results of a single mesh. A mesh independence study (Studies tab) tells you how much to trust the digits.".into());
    v
}

/// A methods paragraph for a report or paper, written from the actual settings.
pub fn methodology(info: &StlInfo, bodies: usize, s: &ExternalSettings, mesh: Option<&MeshReport>, version: Option<&str>) -> String {
    let mut t = format!(
        "Simulations were run with OpenFOAM{} using the {} solver. ",
        version.map_or(String::new(), |v| format!(" {v}")),
        if s.transient { "pimpleFoam (transient)" } else { "simpleFoam (steady, SIMPLE-consistent)" }
    );
    t += &format!(
        "Turbulence was modelled with {}{}. ",
        s.turbulence.label(),
        if s.turbulence == Turb::Laminar { "" } else { " using wall functions at the body walls" }
    );
    t += &format!(
        "The geometry ({} {}, characteristic length {:.3} m) was placed in a rectangular domain extending {} body lengths upstream, {} downstream and {} to the sides. ",
        bodies, if bodies == 1 { "body" } else { "bodies" }, info.max_extent(), s.up, s.down, s.side
    );
    t += &format!(
        "The mesh was generated with snappyHexMesh from a {}-cells-per-length background grid with surface refinement levels {} to {}",
        s.base_div, s.surf_min, s.surf_max
    );
    if let Some(m) = mesh {
        if let Some(c) = m.cells {
            t += &format!(", giving {c} cells");
        }
        if let (Some(n), Some(k)) = (m.max_non_orth, m.max_skew) {
            t += &format!(" (maximum non-orthogonality {n:.1}°, maximum skewness {k:.2})");
        }
    }
    t += ". ";
    t += &format!(
        "Inlet velocity was {} m/s{} with {} % turbulence intensity; the kinematic viscosity was {} m²/s and the density {} kg/m³. ",
        s.speed,
        if s.aoa_deg != 0.0 { format!(" at {}° angle of attack", s.aoa_deg) } else { String::new() },
        100.0 * s.intensity, s.nu, s.rho
    );
    t += &format!(
        "Convection was discretised with {} for velocity and {} for turbulence quantities. ",
        s.conv_u.label().split(" (").next().unwrap_or("").to_lowercase(),
        s.conv_turb.label().split(" (").next().unwrap_or("").to_lowercase()
    );
    if !s.transient {
        t += &format!("Steady runs were considered converged when all residuals fell below {:e} (relaxation factor {}).", s.residual_target, s.relax);
    } else {
        t += &format!("The transient run covered {} s with an adjustable time step (maximum Courant number {}).", s.end_time, s.max_co);
    }
    t
}

/// Experiments that would make the study more trustworthy or more informative.
pub fn suggest_experiments(s: &ExternalSettings, has_mesh_study: bool, has_results: bool) -> Vec<String> {
    let mut v = Vec::new();
    if has_results && !has_mesh_study {
        v.push("Run a mesh independence study (three refinement levels) before reporting any coefficient.".to_string());
    }
    if has_results {
        v.push(format!("Repeat the run with another turbulence model (for example {}) to see how sensitive the result is to the model.", if s.turbulence == Turb::KOmegaSST { "k-epsilon or Spalart-Allmaras" } else { "k-omega SST" }));
    }
    if s.aoa_deg == 0.0 {
        v.push("Sweep the angle of attack (for example 0, 2, 4, 6, 8°) to see how lift and drag change.".into());
    }
    if s.layers == 0 {
        v.push("Add boundary layers and check how much the drag changes: it shows how much your result depends on near-wall resolution.".into());
    }
    if !s.ground_plane && s.ground == GroundMode::Slip {
        v.push("If the body works near a surface, add the ground plane with a moving road.".into());
    }
    v.push("Vary the inlet speed over the range you care about to see how the coefficients change with Reynolds number.".into());
    v
}

// ================================================================== setup assistant (reviewable proposals)

#[derive(Clone, Debug)]
pub struct Change {
    pub what: String,
    pub from: String,
    pub to: String,
    /// true when the change alters the physics (fluid, speed, model, ...) and needs a careful look
    pub physical: bool,
}

#[derive(Clone, Debug)]
pub struct Proposal {
    pub request: String,
    pub changes: Vec<Change>,
    pub notes: Vec<String>,
    pub new_settings: ExternalSettings,
}

/// The number right before `unit` in `text` ("inlet velocity of 1 m/s" -> 1).
fn number_before(text: &str, unit: &str) -> Option<f64> {
    let i = text.find(unit)?;
    text[..i].split_whitespace().last()?.trim_matches(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).parse().ok()
}

fn number_after(text: &str, marker: &str) -> Option<f64> {
    let rest = &text[text.find(marker)? + marker.len()..];
    rest.split_whitespace().take(3).find_map(|t| t.trim_matches(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).parse().ok())
}

/// Turns a plain-English request into a list of proposed settings changes. Nothing is applied here.
pub fn propose(request: &str, current: &ExternalSettings) -> Proposal {
    let t = request.to_lowercase();
    let mut s = current.clone();
    let mut changes: Vec<Change> = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    let mut add = |what: &str, from: String, to: String, physical: bool| changes.push(Change { what: what.into(), from, to, physical });

    // fluid
    let fluid = if t.contains("water") && (t.contains("60") || t.contains("hot") || t.contains("warm")) {
        Some(&FLUIDS[3])
    } else if t.contains("water") {
        Some(&FLUIDS[2])
    } else if t.contains("air") && (t.contains("40") || t.contains("warm") || t.contains("hot")) {
        Some(&FLUIDS[1])
    } else if t.contains(" air") || t.starts_with("air") {
        Some(&FLUIDS[0])
    } else {
        None
    };
    if let Some(f) = fluid {
        add("Fluid", format!("rho {} kg/m³, nu {:e} m²/s", s.rho, s.nu), format!("{}: rho {} kg/m³, nu {:e} m²/s", f.name, f.rho, f.nu), true);
        s.rho = f.rho;
        s.nu = f.nu;
    }
    // speed
    let speed = number_before(&t, "km/h").map(|v| v / 3.6).or_else(|| number_before(&t, "m/s"));
    if let Some(v) = speed.filter(|v| *v > 0.0) {
        add("Inlet speed", format!("{} m/s", s.speed), format!("{v} m/s"), true);
        s.speed = v;
    }
    // angle of attack
    let aoa = number_before(&t, "deg").or_else(|| number_before(&t, "°")).or_else(|| number_after(&t, "angle of attack")).or_else(|| number_after(&t, "aoa"));
    if let Some(a) = aoa {
        add("Angle of attack", format!("{}°", s.aoa_deg), format!("{a}°"), true);
        s.aoa_deg = a.clamp(-20.0, 20.0);
    }
    // time mode
    if t.contains("transient") || t.contains("unsteady") {
        if !s.transient {
            add("Time mode", "steady".into(), "transient".into(), true);
            s.transient = true;
        }
    } else if t.contains("steady") && s.transient {
        add("Time mode", "transient".into(), "steady".into(), true);
        s.transient = false;
    }
    // turbulence model
    let model = if t.contains("laminar") {
        Some(Turb::Laminar)
    } else if t.contains("epsilon") {
        Some(Turb::KEpsilon)
    } else if t.contains("spalart") || t.contains("allmaras") {
        Some(Turb::SpalartAllmaras)
    } else if t.contains("sst") || t.contains("omega") {
        Some(Turb::KOmegaSST)
    } else {
        None
    };
    if let Some(m) = model.filter(|m| *m != s.turbulence) {
        add("Turbulence model", s.turbulence.label().into(), m.label().into(), true);
        s.turbulence = m;
    }
    if t.contains("temperature") || t.contains("heat") {
        if !s.heat {
            add("Temperature field", "off".into(), "on (passive scalar)".into(), true);
            s.heat = true;
        }
    }
    if t.contains("ground") || t.contains("road") {
        add("Ground plane", format!("{}", if s.ground_plane { "on" } else { "off" }), if t.contains("moving") || t.contains("road") { "on, moving road".into() } else { "on".into() }, true);
        s.ground_plane = true;
        if t.contains("moving") || t.contains("road") {
            s.ground = GroundMode::Moving;
        }
    }
    // numerics and mesh (not physical)
    if let Some(n) = number_before(&t, "core").or_else(|| number_before(&t, "cpu")).or_else(|| number_after(&t, "cores")) {
        let n = (n.round() as i64).clamp(1, 256) as u32;
        add("CPU cores", s.cores.to_string(), n.to_string(), false);
        s.cores = n;
    }
    if let Some(n) = number_after(&t, "iterations") .or_else(|| number_before(&t, "iterations")) {
        let n = (n.round() as i64).clamp(10, 100_000) as u32;
        add("Max iterations", s.iterations.to_string(), n.to_string(), false);
        s.iterations = n;
    }
    if t.contains("layer") {
        let n = number_before(&t, "layer").map(|v| v.round() as u32).unwrap_or(3).clamp(1, 10);
        add("Boundary layers", s.layers.to_string(), n.to_string(), false);
        s.layers = n;
    }
    if t.contains("finer") || t.contains("refine") {
        let (a, b) = (s.surf_max, (s.surf_max + 1).min(9));
        if a != b {
            add("Surface refinement (max)", a.to_string(), b.to_string(), false);
            s.surf_max = b;
            s.region_level = (s.region_level + 1).min(9);
        }
    } else if t.contains("coarser") {
        let (a, b) = (s.surf_max, s.surf_max.saturating_sub(1));
        if a != b {
            add("Surface refinement (max)", a.to_string(), b.to_string(), false);
            s.surf_max = b;
            s.surf_min = s.surf_min.min(b);
            s.region_level = s.region_level.saturating_sub(1);
        }
    }

    if changes.is_empty() {
        notes.push("I did not recognise anything to change. Try: \"water at 2 m/s\", \"transient k-epsilon with 4 cores\", \"angle of attack 5 degrees\", \"add a moving road\", \"finer mesh\".".into());
    } else if changes.iter().any(|c| c.physical) {
        notes.push("Some of these lines change physical assumptions (marked ⚠). Read each one before applying.".into());
    } else {
        notes.push("No physical assumption is changed by this proposal.".into());
    }
    notes.push("Nothing is applied until you press Apply, and you can undo it afterwards.".into());
    Proposal { request: request.to_string(), changes, notes, new_settings: s }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stl::{info_from_triangles, sphere_triangles};

    fn lines(s: &str) -> Vec<String> {
        s.lines().map(String::from).collect()
    }
    fn titles(f: &[Finding]) -> Vec<String> {
        f.iter().map(|x| x.title.clone()).collect()
    }
    fn info() -> StlInfo {
        info_from_triangles(&sphere_triangles(0.5, [0.0; 3], 24, 48)).unwrap()
    }

    #[test]
    fn diagnoses_a_missing_keyword_and_names_the_file() {
        let log = lines("--> FOAM FATAL IO ERROR:\nkeyword RASModel is undefined in dictionary \"/case/constant/momentumTransport.RAS\"\n\nfile: /case/constant/momentumTransport from line 17 to line 20.");
        let f = diagnose_log(&log);
        assert_eq!(f.len(), 1);
        assert!(f[0].title.contains("RASModel"));
        assert!(f[0].explanation.contains("momentumTransport") || f[0].explanation.contains("RASModel"));
        assert_eq!(f[0].level, Level::Error);
    }

    #[test]
    fn diagnoses_divergence_memory_mpi_and_mesh_problems() {
        assert!(titles(&diagnose_log(&lines("#0 Foam::sigFpe::sigHandler\nFloating point exception"))).iter().any(|t| t.contains("diverged")));
        assert!(titles(&diagnose_log(&lines("terminate called after throwing std::bad_alloc"))).iter().any(|t| t.contains("memory")));
        let f = diagnose_log(&lines("bash: line 1: mpirun: command not found"));
        assert!(f[0].title.contains("mpirun") && f[0].fix.contains("openmpi"));
        assert!(titles(&diagnose_log(&lines("Zero or negative cell volume detected"))).iter().any(|t| t.contains("broken cells")));
        assert!(titles(&diagnose_log(&lines("Did not find a cell containing (1 2 3)"))).iter().any(|t| t.contains("inside the fluid")));
        assert!(diagnose_log(&lines("Time = 1\nEnd")).is_empty(), "a clean log has no findings");
    }

    #[test]
    fn a_missing_openfoam_installation_is_explained() {
        let f = diagnose_log(&lines("ERROR: OpenFOAM not found in /usr/lib/openfoam"));
        assert_eq!(f.len(), 1);
        assert!(f[0].title.contains("not found") && f[0].fix.contains("Install OpenFOAM"));
    }

    #[test]
    fn singular_and_plural_wording() {
        let i = info();
        let one = methodology(&i, 1, &ExternalSettings::default(), None, None);
        assert!(one.contains("(1 body,") && one.contains("linear-upwind for velocity"));
        assert!(methodology(&i, 2, &ExternalSettings::default(), None, None).contains("(2 bodies,"));
        assert!(explain_case(Some(&i), 1, &ExternalSettings::default(), None).contains("1 body,"));
    }

    #[test]
    fn heavy_bounding_is_a_warning_only_when_frequent() {
        let few: Vec<String> = (0..5).map(|_| "bounding omega, min: -1 max: 5".to_string()).collect();
        assert!(diagnose_log(&few).is_empty());
        let many: Vec<String> = (0..30).map(|_| "bounding omega, min: -1 max: 5".to_string()).collect();
        assert_eq!(diagnose_log(&many)[0].level, Level::Warning);
    }

    fn series(f: impl Fn(usize) -> f64, n: usize) -> BTreeMap<String, Vec<[f64; 2]>> {
        let mut m = BTreeMap::new();
        m.insert("p".to_string(), (0..n).map(|i| [i as f64, f(i)]).collect());
        m
    }

    #[test]
    fn residual_trends_are_classified() {
        let target = -4.0;
        let conv = analyze_residuals(&series(|i| -0.03 * i as f64, 200), target);
        assert_eq!(conv[0].trend, Trend::Converged);
        let falling = analyze_residuals(&series(|i| -0.01 * i as f64, 200), target);
        assert_eq!(falling[0].trend, Trend::Converging);
        let flat = analyze_residuals(&series(|i| if i < 20 { -1.0 - 0.1 * i as f64 } else { -2.5 }, 200), target);
        assert_eq!(flat[0].trend, Trend::Stalled);
        let wobble = analyze_residuals(&series(|i| -2.0 + 0.8 * (i as f64).sin(), 200), target);
        assert_eq!(wobble[0].trend, Trend::Oscillating);
        let blow = analyze_residuals(&series(|i| if i < 50 { -3.0 } else { -3.0 + 0.1 * (i - 50) as f64 }, 200), target);
        assert_eq!(blow[0].trend, Trend::Diverging);
        assert_eq!(analyze_residuals(&series(|_| -1.0, 5), target)[0].trend, Trend::TooShort);
        assert_eq!(overall_advice(&blow).level, Level::Error);
        assert_eq!(overall_advice(&conv).title, "Converged");
    }

    #[test]
    fn mesh_advice_uses_sensible_thresholds() {
        let good = MeshReport { cells: Some(500_000), max_non_orth: Some(35.0), max_skew: Some(0.6), ok: Some(true) };
        assert!(mesh_advice(&good).iter().all(|f| f.level == Level::Info));
        let bad = MeshReport { cells: Some(10_000), max_non_orth: Some(72.0), max_skew: Some(5.0), ok: Some(false) };
        let f = mesh_advice(&bad);
        assert!(f.iter().filter(|x| x.level == Level::Error).count() >= 3);
        assert!(f.iter().any(|x| x.title.contains("10000 cells")));
        let mid = MeshReport { cells: Some(500_000), max_non_orth: Some(66.0), max_skew: Some(2.5), ok: Some(true) };
        assert_eq!(mesh_advice(&mid).iter().filter(|x| x.level == Level::Warning).count(), 2);
    }

    #[test]
    fn explains_the_case_in_words() {
        let i = info();
        let s = ExternalSettings { nu: 1.004e-6, speed: 2.0, ..Default::default() };
        let m = MeshReport { cells: Some(700_000), max_non_orth: Some(40.0), max_skew: Some(1.0), ok: Some(true) };
        let t = explain_case(Some(&i), 1, &s, Some(&m));
        assert!(t.contains("Water 20 °C") && t.contains("2 m/s") && t.contains("fully turbulent") && t.contains("700000 cells"));
        assert!(explain_case(None, 0, &s, None).contains("No geometry"));
        let lam = explain_case(Some(&i), 1, &ExternalSettings { speed: 0.001, ..Default::default() }, None);
        assert!(lam.contains("laminar") && lam.contains("No mesh"));
    }

    #[test]
    fn interprets_results_with_forces() {
        let i = info();
        let s = ExternalSettings { rho: 1.2, speed: 10.0, ..Default::default() };
        let c = Coeffs { iter: (0..100).map(|x| x as f64).collect(), cd: vec![0.4; 100], cl: vec![0.0; 100] };
        let v = interpret_results(&i, &s, Some(&c));
        assert!(v[0].contains("Cd = 0.4000") && v[1].contains("drag force") && v[2].contains("steady"));
        assert!(interpret_results(&i, &s, None)[0].contains("No force"));
        let drift = Coeffs { iter: (0..100).map(|x| x as f64).collect(), cd: (0..100).map(|x| 0.3 + 0.004 * x as f64).collect(), cl: vec![0.0; 100] };
        assert!(interpret_results(&i, &s, Some(&drift)).iter().any(|l| l.contains("Do not report it yet")));
    }

    #[test]
    fn methodology_text_contains_the_real_settings() {
        let i = info();
        let s = ExternalSettings { speed: 12.0, turbulence: Turb::KEpsilon, surf_max: 5, ..Default::default() };
        let m = MeshReport { cells: Some(1_234_567), max_non_orth: Some(48.0), max_skew: Some(0.9), ok: Some(true) };
        let t = methodology(&i, 1, &s, Some(&m), Some("v2606"));
        assert!(t.contains("OpenFOAM v2606") && t.contains("simpleFoam") && t.contains("k-epsilon") && t.contains("1234567 cells"));
        assert!(t.contains("12 m/s") && t.contains("levels 3 to 5"));
    }

    #[test]
    fn experiment_suggestions_depend_on_the_state() {
        let s = ExternalSettings::default();
        assert!(suggest_experiments(&s, false, true).iter().any(|x| x.contains("mesh independence")));
        assert!(!suggest_experiments(&s, true, true).iter().any(|x| x.contains("mesh independence")));
        assert!(suggest_experiments(&s, false, false).iter().any(|x| x.contains("angle of attack")));
    }

    #[test]
    fn the_assistant_turns_a_request_into_a_reviewable_proposal() {
        let base = ExternalSettings::default();
        let p = propose("Create a simulation using water with an inlet velocity of 1 m/s.", &base);
        assert_eq!(p.new_settings.speed, 1.0);
        assert!((p.new_settings.rho - 998.2).abs() < 1e-9 && (p.new_settings.nu - 1.004e-6).abs() < 1e-12);
        assert!(p.changes.iter().all(|c| c.physical), "fluid and speed are physical changes");
        assert!(p.notes.iter().any(|n| n.contains("physical assumptions")));
        assert_eq!(base.speed, ExternalSettings::default().speed, "proposing must not change the current settings");

        let q = propose("transient k-epsilon with 4 cores at 36 km/h", &base);
        assert!(q.new_settings.transient && q.new_settings.turbulence == Turb::KEpsilon);
        assert_eq!(q.new_settings.cores, 4);
        assert!((q.new_settings.speed - 10.0).abs() < 1e-9);

        let r = propose("angle of attack 5 degrees and a moving road", &base);
        assert_eq!(r.new_settings.aoa_deg, 5.0);
        assert!(r.new_settings.ground_plane && r.new_settings.ground == GroundMode::Moving);

        let m = propose("finer mesh with 3 layers", &base);
        assert_eq!(m.new_settings.surf_max, base.surf_max + 1);
        assert_eq!(m.new_settings.layers, 3);
        assert!(m.changes.iter().all(|c| !c.physical));
        assert!(m.notes.iter().any(|n| n.contains("No physical assumption")));

        let none = propose("hello there", &base);
        assert!(none.changes.is_empty() && none.notes[0].contains("did not recognise"));
    }
}
