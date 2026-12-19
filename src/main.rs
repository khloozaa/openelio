//! OpenElio: an engineering workbench for OpenFOAM.
//!   Geometry · Mesh · Physics · Solver · Visualization · Analysis · Studies · Elio AI
//! plus a small cavity demo with a benchmark comparison.
mod slice_view;
mod theme;
mod ui_analysis;
mod ui_cavity;
mod ui_elio;
mod ui_geometry;
mod ui_mesh;
mod ui_physics;
mod ui_solver;
mod ui_studies;
mod ui_viz;
mod viewer3d;

use eframe::egui::{self, Color32, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use egui_plot::{Legend, Line, Plot, PlotPoints, Points};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use openelio::analysis;
use openelio::dicts::{self, CavitySettings};
use openelio::elio::{self, Proposal};
use openelio::external::{self, Coeffs, Conv, ExternalSettings, GroundMode, MeshReport, Project, Turb};
use openelio::geometry::{self, BodyXf};
use openelio::history::{self, RunRecord};
use openelio::monitor::Sampler;
use openelio::physics::{self, Issue, Level};
use openelio::residuals::ResidualParser;
use openelio::results::{self, ResultData};
use openelio::runner::{self, Control, Outcome};
use openelio::stl::{self, StlInfo, Tri};
use openelio::study::{self, Objective, Param, RunPlan, StudyRow};
use openelio::validation;
use openelio::vtk::{self, CellData};
use slice_view::SliceView;
use theme::{colormap, Step, ACCENT, BAD, GOOD, WARN};
use viewer3d::Viewer3D;

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Messages the worker thread sends to the window.
enum Msg {
    Line(String),
    Residual { time: f64, field: String, value: f64 },
    Done(Outcome),
    Error(String),
}

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    Geometry,
    Mesh,
    Physics,
    Solver,
    Viz,
    Analysis,
    Studies,
    Elio,
    Cavity,
    CavityResults,
}

#[derive(PartialEq, Clone, Copy)]
enum JobKind {
    Cavity,
    Mesh,
    Solve,
}

type Prepare = Box<dyn FnOnce(&Path) -> Result<(), String> + Send>;

#[derive(PartialEq, Clone, Copy)]
enum Field {
    Speed,
    Ux,
    Uy,
    Pressure,
}

impl Field {
    fn label(self) -> &'static str {
        match self {
            Field::Speed => "Velocity magnitude (m/s)",
            Field::Ux => "Velocity Ux (m/s)",
            Field::Uy => "Velocity Uy (m/s)",
            Field::Pressure => "Kinematic pressure p (m²/s²)",
        }
    }
    fn values(self, d: &ResultData) -> Vec<f64> {
        match self {
            Field::Speed => d.u.iter().map(|v| (v[0] * v[0] + v[1] * v[1]).sqrt()).collect(),
            Field::Ux => d.u.iter().map(|v| v[0]).collect(),
            Field::Uy => d.u.iter().map(|v| v[1]).collect(),
            Field::Pressure => d.p.clone(),
        }
    }
}

fn fmt_dur(d: Duration) -> String {
    let s = d.as_secs();
    format!("{}:{:02}", s / 60, s % 60)
}

fn residual_plot(ui: &mut egui::Ui, id: &str, series: &BTreeMap<String, Vec<[f64; 2]>>) {
    if series.is_empty() {
        ui.add_space(8.0);
        ui.weak("The residuals appear here while a solver runs.");
        return;
    }
    Plot::new(id).legend(Legend::default()).show(ui, |plot_ui| {
        for (name, pts) in series {
            plot_ui.line(Line::new(PlotPoints::new(pts.clone())).name(name));
        }
    });
}

#[derive(Clone, Copy, PartialEq)]
enum StudyStage {
    Mesh,
    Solve,
}

/// A running or finished batch of simulations (parametric sweep or mesh independence study).
struct StudyState {
    param: Param,
    plans: Vec<RunPlan>,
    rows: Vec<StudyRow>,
    cur: usize,
    stage: StudyStage,
    active: bool,
}

struct App {
    tab: Tab,
    // ---- jobs
    running: bool,
    job: JobKind,
    failed: Option<JobKind>,
    ctl: Arc<Control>,
    rx: Option<Receiver<Msg>>,
    series: BTreeMap<String, Vec<[f64; 2]>>, // field name -> (time, log10 residual)
    log: Vec<String>,
    status: String,
    status_color: Color32,
    job_start: Option<Instant>,
    elapsed: Option<Duration>,
    job_case: PathBuf,
    job_cmds: String,
    job_settings: Option<ExternalSettings>,
    job_unix: u64,
    sampler: Sampler,
    last_sample: Instant,
    history: Vec<RunRecord>,
    // ---- case
    ext_case_dir: String,
    ext: ExternalSettings,
    // ---- geometry
    stl_paths: Vec<String>,
    stl_infos: Vec<Result<StlInfo, String>>,
    stl_removed: Vec<usize>,
    body_tris: Vec<Vec<Tri>>,
    new_stl: String,
    selected_body: usize,
    viewer: Viewer3D,
    step_size: f64,
    // ---- results
    mesh_report: Option<MeshReport>,
    solved: bool,
    coeffs: Option<Coeffs>,
    flux: BTreeMap<String, Vec<(f64, f64)>>,
    last_poll: Instant,
    avail_ram: Option<f64>,
    slice: Option<SliceView>,
    slice_rx: Option<Receiver<Result<CellData, String>>>,
    slice_msg: String,
    view_rect: Option<Rect>,
    want_screenshot: bool,
    // ---- analysis
    plane_axis: usize,
    plane_a: f32,
    plane_b: f32,
    // ---- studies
    study_param: Param,
    study_values: String,
    study: Option<StudyState>,
    objective: Objective,
    surr_degree: usize,
    surr_x: f64,
    surr_on_cl: bool,
    // ---- elio
    elio_request: String,
    proposal: Option<Proposal>,
    undo: Vec<ExternalSettings>,
    // ---- cavity demo
    case_dir: String,
    settings: CavitySettings,
    data: Option<ResultData>,
    results_msg: String,
    field: Field,
    show_arrows: bool,
    show_validation: bool,
}

impl Default for App {
    fn default() -> Self {
        Self {
            tab: Tab::Geometry,
            running: false,
            job: JobKind::Mesh,
            failed: None,
            ctl: Arc::new(Control::new()),
            rx: None,
            series: BTreeMap::new(),
            log: Vec::new(),
            status: "Ready. Add an STL body to begin".into(),
            status_color: Color32::from_rgb(150, 158, 170),
            job_start: None,
            elapsed: None,
            job_case: PathBuf::new(),
            job_cmds: String::new(),
            job_settings: None,
            job_unix: 0,
            sampler: Sampler::default(),
            last_sample: Instant::now(),
            history: Vec::new(),
            ext_case_dir: "external_case".into(),
            ext: ExternalSettings::default(),
            stl_paths: Vec::new(),
            stl_infos: Vec::new(),
            stl_removed: Vec::new(),
            body_tris: Vec::new(),
            new_stl: String::new(),
            selected_body: 0,
            viewer: Viewer3D::default(),
            step_size: 0.05,
            mesh_report: None,
            solved: false,
            coeffs: None,
            flux: BTreeMap::new(),
            last_poll: Instant::now(),
            avail_ram: external::available_ram_gb(),
            slice: None,
            slice_rx: None,
            slice_msg: "The flow field appears here after the solver finishes.".into(),
            view_rect: None,
            want_screenshot: false,
            plane_axis: 0,
            plane_a: 0.0,
            plane_b: 0.0,
            study_param: Param::Speed,
            study_values: "5, 10, 20".into(),
            study: None,
            objective: Objective::MinDrag,
            surr_degree: 2,
            surr_x: 0.0,
            surr_on_cl: false,
            elio_request: String::new(),
            proposal: None,
            undo: Vec::new(),
            case_dir: "cavity_case".into(),
            settings: CavitySettings::default(),
            data: None,
            results_msg: "No results loaded yet.".into(),
            field: Field::Speed,
            show_arrows: true,
            show_validation: true,
        }
    }
}

// ====================================================================== jobs
impl StudyState {
    /// Rows that never ran are marked, so the table does not claim they are still queued.
    fn skip_remaining(&mut self) {
        self.active = false;
        for r in self.rows.iter_mut().filter(|r| r.status == "queued") {
            r.status = "skipped".into();
        }
    }
}

impl App {
    fn set_status(&mut self, text: impl Into<String>, color: Color32) {
        self.status = text.into();
        self.status_color = color;
    }

    /// Starts a background job: prepare the case files, then run OpenFOAM commands.
    fn spawn_job(&mut self, ctx: &egui::Context, kind: JobKind, case: PathBuf, prepare: Prepare, cmds: String, settings: Option<ExternalSettings>) {
        self.series.clear();
        self.log.clear();
        self.ctl.reset();
        self.sampler.clear();
        self.running = true;
        self.job = kind;
        self.failed = None;
        self.job_start = Some(Instant::now());
        self.job_unix = history::now_unix();
        self.job_case = case.clone();
        self.job_cmds = cmds.clone();
        self.job_settings = settings;
        self.elapsed = None;
        self.set_status("Running...", ACCENT);

        let (tx, rx) = channel();
        self.rx = Some(rx);
        let ctl = self.ctl.clone();
        let ctx = ctx.clone();

        thread::spawn(move || {
            let send = |m: Msg| {
                let _ = tx.send(m);
                ctx.request_repaint(); // wake the GUI so it draws the new data
            };

            // Remove old time folders so results from a previous run are never mixed in.
            if let Ok(entries) = std::fs::read_dir(&case) {
                for e in entries.flatten() {
                    let is_time = e.file_name().to_string_lossy().parse::<f64>().map_or(false, |t| t > 0.0);
                    if is_time && e.path().is_dir() {
                        let _ = std::fs::remove_dir_all(e.path());
                    }
                }
            }

            if let Err(e) = prepare(&case) {
                return send(Msg::Error(e));
            }
            let Some(bashrc) = runner::find_bashrc() else {
                return send(Msg::Error("OpenFOAM not found in /usr/lib/openfoam".into()));
            };

            let mut parser = ResidualParser::new();
            let result = runner::run(&case, &bashrc, &cmds, &ctl, |line| {
                send(Msg::Line(line.to_string()));
                if let Some(r) = parser.parse(line) {
                    send(Msg::Residual { time: r.time, field: r.field, value: r.initial });
                }
            });
            match result {
                Ok(outcome) => send(Msg::Done(outcome)),
                Err(e) => send(Msg::Error(format!("Could not start OpenFOAM: {e}"))),
            }
        });
    }

    fn start_cavity(&mut self, ctx: &egui::Context) {
        let case = PathBuf::from(&self.case_dir);
        let settings = self.settings.clone();
        let prepare: Prepare = Box::new(move |c| dicts::write_cavity(c, &settings).map_err(|e| format!("Could not write case files: {e}")));
        self.spawn_job(ctx, JobKind::Cavity, case, prepare, "blockMesh && icoFoam".into(), None);
    }

    fn stl_files(&self) -> Vec<PathBuf> {
        self.stl_paths.iter().map(|p| PathBuf::from(p.trim())).collect()
    }

    fn project_for(&self, case: &Path, s: &ExternalSettings) -> Project {
        Project { stl_path: String::new(), stl_paths: self.stl_paths.clone(), case_dir: case.display().to_string(), settings: s.clone() }
    }

    fn launch_mesh(&mut self, ctx: &egui::Context, case: PathBuf, s: ExternalSettings) {
        let Some(info) = self.combined() else { return };
        let stls = self.stl_files();
        let _ = external::save_project(&case, &self.project_for(&case, &s));
        let cmds = external::mesh_cmds(&s);
        self.mesh_report = None;
        self.solved = false;
        self.coeffs = None;
        self.slice = None;
        let s2 = s.clone();
        let prepare: Prepare = Box::new(move |c| external::write_case_files(c, &stls, &info, &s2).map_err(|e| format!("Could not write case files: {e}")));
        self.spawn_job(ctx, JobKind::Mesh, case, prepare, cmds, Some(s));
    }

    fn launch_solve(&mut self, ctx: &egui::Context, case: PathBuf, s: ExternalSettings) {
        let Some(info) = self.combined() else { return };
        let stls = self.stl_files();
        let _ = external::save_project(&case, &self.project_for(&case, &s));
        let cmds = external::solve_cmds(&s);
        self.solved = false;
        self.coeffs = None;
        self.flux.clear();
        self.slice = None;
        let s2 = s.clone();
        let prepare: Prepare = Box::new(move |c| {
            external::write_case_files(c, &stls, &info, &s2).map_err(|e| format!("Could not write case files: {e}"))?;
            external::clean_results(c);
            let patches = external::read_patches(c)?;
            external::write_fields(c, &info, &s2, &patches).map_err(|e| format!("Could not write fields: {e}"))?;
            // controlDict gets the function objects (they need the patch names)
            let setup = if s2.force_coeffs { Some(external::coeff_setup(&info, &patches)) } else { None };
            external::write_control(c, &s2, setup.as_ref()).map_err(|e| format!("Could not write controlDict: {e}"))
        });
        self.spawn_job(ctx, JobKind::Solve, case, prepare, cmds, Some(s));
    }

    fn start_mesh(&mut self, ctx: &egui::Context) {
        let (case, s) = (PathBuf::from(&self.ext_case_dir), self.ext.clone());
        self.launch_mesh(ctx, case, s);
    }

    fn start_solve(&mut self, ctx: &egui::Context) {
        let (case, s) = (PathBuf::from(&self.ext_case_dir), self.ext.clone());
        self.launch_solve(ctx, case, s);
    }

    fn refresh_coeffs(&mut self) {
        let case = if self.job_case.as_os_str().is_empty() { PathBuf::from(&self.ext_case_dir) } else { self.job_case.clone() };
        if let Ok(c) = external::load_coefficients(&case) {
            self.coeffs = Some(c);
        }
        // monitor files exist only when the monitors were switched on for that run
        for (name, ..) in external::FLUX_MONITORS {
            if let Ok(v) = external::load_monitor(&case, name) {
                self.flux.insert(name.to_string(), v);
            }
        }
    }

    fn start_slice_load(&mut self, ctx: &egui::Context) {
        let case = if self.job_case.as_os_str().is_empty() { PathBuf::from(&self.ext_case_dir) } else { self.job_case.clone() };
        let (tx, rx) = channel();
        self.slice_rx = Some(rx);
        self.slice_msg = "Loading the flow field...".into();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let r = match vtk::find_latest_vtk(&case) {
                Some(p) => vtk::load_vtk(&p),
                None => Err("No VTK export found (foamToVTK may have failed, see the log). ParaView still works.".into()),
            };
            let _ = tx.send(r);
            ctx.request_repaint();
        });
    }

    fn load_results(&mut self) {
        match results::load(&PathBuf::from(&self.case_dir)) {
            Ok(d) => {
                self.results_msg = format!("Loaded t = {} s, {}×{} cells", d.time, d.n, d.n);
                self.data = Some(d);
            }
            Err(e) => {
                self.data = None;
                self.results_msg = format!("Could not load results: {e}");
            }
        }
    }

    fn open_paraview(&mut self) {
        let foam = PathBuf::from(&self.ext_case_dir).join("case.foam");
        let _ = std::fs::write(&foam, "");
        if std::process::Command::new("paraview").arg(&foam).spawn().is_err() {
            self.set_status("Could not start ParaView (is it installed?)", WARN);
        }
    }

    /// Picks up where the last session ended: settings, bodies, mesh result, history and force coefficients.
    fn restore_previous(&mut self) {
        let case = PathBuf::from(&self.ext_case_dir);
        let Ok(p) = external::load_project(&case) else { return };
        self.stl_paths = p.paths();
        self.ext = p.settings;
        self.reload_stls();
        self.history = history::list_records(&case);
        if let Some(r) = self.history.iter().find(|r| r.kind == "mesh" && r.outcome == "finished" && r.cells.is_some()) {
            self.mesh_report = Some(MeshReport { cells: r.cells, max_non_orth: r.max_non_orth, max_skew: r.max_skew, ok: Some(true) });
        }
        self.job_case = case;
        self.refresh_coeffs();
        self.solved = self.coeffs.is_some();
        self.set_status("Previous project restored. Open Visualization > Load flow field to see the last result", GOOD);
    }

    fn study_active(&self) -> bool {
        self.study.as_ref().map_or(false, |s| s.active)
    }

    /// Saves what happened in the finished job so the run can be reproduced and compared later.
    fn record_run(&mut self, outcome: &str) {
        let Some(settings) = self.job_settings.clone() else { return };
        let kind = match self.job {
            JobKind::Mesh => "mesh",
            JobKind::Solve => "solve",
            JobKind::Cavity => return,
        };
        let (cd, cl) = if self.job == JobKind::Solve { self.coeffs.as_ref().and_then(|c| c.mean_last(50)).map_or((None, None), |(a, b)| (Some(a), Some(b))) } else { (None, None) };
        let rep = if self.job == JobKind::Mesh { self.mesh_report.clone() } else { None };
        let rec = RunRecord {
            id: history::new_id(kind, self.job_unix),
            kind: kind.into(),
            started_unix: self.job_unix,
            seconds: self.elapsed.map_or(0.0, |d| d.as_secs_f64()),
            outcome: outcome.into(),
            commands: self.job_cmds.clone(),
            openfoam_version: history::parse_openfoam_version(&self.log).unwrap_or_default(),
            host: history::host_info(),
            cores: settings.cores,
            cells: rep.as_ref().and_then(|r| r.cells),
            max_non_orth: rep.as_ref().and_then(|r| r.max_non_orth),
            max_skew: rep.as_ref().and_then(|r| r.max_skew),
            cd,
            cl,
            peak_ram_gb: self.sampler.peak_ram_gb(),
            notes: String::new(),
            stl_files: self.stl_paths.clone(),
            settings,
        };
        let _ = history::save_record(&self.job_case, &rec, &self.log);
        self.history = history::list_records(&self.job_case);
    }

    /// Everything that happens when the worker thread reports that the job ended.
    fn finish_job(&mut self, ctx: &egui::Context, outcome: Option<Outcome>) {
        self.running = false;
        self.elapsed = self.job_start.take().map(|t| t.elapsed());
        let studying = self.study_active();
        match outcome {
            Some(Outcome::Finished) => {
                match self.job {
                    JobKind::Cavity => {
                        self.set_status("Cavity run finished", GOOD);
                        self.load_results();
                        self.tab = Tab::CavityResults;
                    }
                    JobKind::Mesh => {
                        self.mesh_report = external::parse_mesh_report(&self.log);
                        match &self.mesh_report {
                            Some(r) if r.ok == Some(false) => self.set_status("Mesh finished, but checkMesh reports problems", WARN),
                            Some(_) => self.set_status("Mesh ready. You can run the solver now", GOOD),
                            None => self.set_status("Mesh finished (no checkMesh report found in the log)", WARN),
                        }
                    }
                    JobKind::Solve => {
                        self.solved = true;
                        self.set_status("Solver finished", GOOD);
                        self.refresh_coeffs();
                        if !studying {
                            self.start_slice_load(ctx);
                            self.tab = Tab::Viz;
                        }
                    }
                }
                self.record_run("finished");
                if studying {
                    self.study_after_job(ctx, true);
                }
            }
            Some(Outcome::Failed) => {
                self.failed = Some(self.job);
                let hint = if self.job == JobKind::Solve && self.log.iter().rev().take(80).any(|l| l.contains("forceCoeffs") || l.contains("scalarTransport") || l.contains("surfaceFieldValue")) {
                    " The log mentions a function object: untick 'Force coefficients', the temperature field or the flux monitors and run again."
                } else {
                    " Open Elio AI > Diagnose for an explanation."
                };
                self.set_status(format!("FAILED.{hint}"), BAD);
                self.record_run("failed");
                if studying {
                    self.study_after_job(ctx, false);
                }
            }
            Some(Outcome::Cancelled) => {
                self.set_status("Stopped", WARN);
                self.record_run("cancelled");
                if let Some(st) = self.study.as_mut() {
                    st.skip_remaining();
                }
            }
            None => {
                self.failed = Some(self.job);
                self.record_run("error");
                if studying {
                    self.study_after_job(ctx, false);
                }
            }
        }
    }

    /// Pull everything the worker has sent since the last frame.
    fn drain(&mut self, ctx: &egui::Context) {
        // collect first, so handling a message can change `self` freely
        let msgs: Vec<Msg> = match &self.rx {
            Some(rx) => std::iter::from_fn(|| rx.try_recv().ok()).collect(),
            None => Vec::new(),
        };
        for msg in msgs {
            match msg {
                Msg::Line(l) => self.log.push(l),
                Msg::Residual { time, field, value } => {
                    // log10 so residuals spanning many orders of magnitude are readable
                    self.series.entry(field).or_default().push([time, value.max(1e-20).log10()]);
                }
                Msg::Done(o) => self.finish_job(ctx, Some(o)),
                Msg::Error(e) => {
                    self.log.push(format!("ERROR: {e}")); // so Elio can explain it and the history keeps it
                    self.set_status(format!("Error: {e}"), BAD);
                    self.finish_job(ctx, None);
                }
            }
        }

        let res = self.slice_rx.as_ref().and_then(|rx| rx.try_recv().ok());
        if let Some(r) = res {
            self.slice_rx = None;
            match r {
                Ok(d) => {
                    self.slice_msg = format!("{} cells loaded", d.len());
                    if self.plane_a == 0.0 && self.plane_b == 0.0 {
                        self.plane_a = d.min[0] + 0.25 * (d.max[0] - d.min[0]);
                        self.plane_b = d.min[0] + 0.75 * (d.max[0] - d.min[0]);
                    }
                    self.slice = Some(SliceView::new(d));
                }
                Err(e) => {
                    self.slice = None;
                    self.slice_msg = e;
                }
            }
        }
    }

    // ------------------------------------------------------------------ studies

    fn start_study(&mut self, ctx: &egui::Context, append: bool) {
        if self.combined().is_none() {
            self.set_status("Add a valid STL body first", WARN);
            return;
        }
        let values = study::parse_values(&self.study_values);
        if values.is_empty() {
            self.set_status("Type at least one number in the values box", WARN);
            return;
        }
        let root = PathBuf::from(&self.ext_case_dir);
        let mut base = self.ext.clone();
        base.force_coeffs = true; // a study needs Cd and Cl
        let param = self.study_param;
        let keep = append && self.study.as_ref().map_or(false, |s| s.param == param && !s.rows.is_empty());
        let mut st = if keep {
            self.study.take().unwrap()
        } else {
            StudyState { param, plans: Vec::new(), rows: Vec::new(), cur: 0, stage: StudyStage::Mesh, active: false }
        };
        let first_new = st.plans.len();
        for p in study::plan_from(&base, param, &values, &root, first_new) {
            st.rows.push(StudyRow { value: p.value, status: "queued".into(), ..Default::default() });
            st.plans.push(p);
        }
        st.cur = first_new;
        st.stage = StudyStage::Mesh;
        st.active = true;
        self.study = Some(st);
        self.advance_study(ctx);
    }

    /// Starts the next step of the study: mesh (or reuse a mesh), then solve.
    fn advance_study(&mut self, ctx: &egui::Context) {
        let Some(st) = self.study.as_mut() else { return };
        if !st.active {
            return;
        }
        if st.cur >= st.plans.len() {
            st.active = false;
            self.set_status("Study finished", GOOD);
            return;
        }
        let i = st.cur;
        let plan = st.plans[i].clone();
        match st.stage {
            StudyStage::Mesh if plan.needs_mesh => {
                st.rows[i].status = "meshing".into();
                self.launch_mesh(ctx, plan.case, plan.settings);
            }
            StudyStage::Mesh => {
                // same mesh as run 0: copy it instead of meshing again
                let src = st.plans[0].case.clone();
                let cells = st.rows[0].cells;
                match study::copy_mesh(&src, &plan.case) {
                    Ok(()) => {
                        st.rows[i].cells = cells;
                        st.stage = StudyStage::Solve;
                        self.advance_study(ctx);
                    }
                    Err(e) => {
                        st.rows[i].status = "failed".into();
                        st.skip_remaining();
                        self.set_status(format!("Could not reuse the mesh: {e}"), BAD);
                    }
                }
            }
            StudyStage::Solve => {
                st.rows[i].status = "solving".into();
                self.launch_solve(ctx, plan.case, plan.settings);
            }
        }
    }

    fn study_after_job(&mut self, ctx: &egui::Context, ok: bool) {
        let cells = self.mesh_report.as_ref().and_then(|r| r.cells);
        let secs = self.elapsed.map_or(0.0, |d| d.as_secs_f64());
        let Some(st) = self.study.as_mut() else { return };
        if !st.active {
            return;
        }
        let i = st.cur;
        if !ok {
            st.rows[i].status = "failed".into();
            // without the first mesh, the other runs of a speed/angle sweep have nothing to reuse
            if st.stage == StudyStage::Mesh && st.plans[i].needs_mesh && !st.param.remesh() {
                st.skip_remaining();
                self.set_status("The mesh failed, so the study was stopped", BAD);
                return;
            }
            st.cur += 1;
            st.stage = StudyStage::Mesh;
            self.advance_study(ctx);
            return;
        }
        match st.stage {
            StudyStage::Mesh => {
                st.rows[i].cells = cells;
                st.stage = StudyStage::Solve;
            }
            StudyStage::Solve => {
                let c = external::load_coefficients(&st.plans[i].case).ok().and_then(|c| c.mean_last(50));
                st.rows[i].cd = c.map(|v| v.0);
                st.rows[i].cl = c.map(|v| v.1);
                st.rows[i].seconds += secs;
                st.rows[i].status = if c.is_some() { "done".into() } else { "no Cd/Cl".into() };
                st.cur += 1;
                st.stage = StudyStage::Mesh;
            }
        }
        self.advance_study(ctx);
    }

    // ------------------------------------------------------------------ geometry state

    /// All loaded bodies as one set of numbers (None while a file is missing or broken).
    fn combined(&self) -> Option<StlInfo> {
        if self.stl_infos.is_empty() || self.stl_infos.iter().any(|r| r.is_err()) {
            return None;
        }
        let infos: Vec<StlInfo> = self.stl_infos.iter().filter_map(|r| r.as_ref().ok().cloned()).collect();
        stl::combine(&infos)
    }

    /// Reads every STL again with the current units, placement and clean-up settings.
    fn reload_stls(&mut self) {
        let n = self.stl_paths.len();
        self.ext.body_xf.resize(n, BodyXf::default());
        let (mut infos, mut removed, mut tris_all) = (Vec::new(), Vec::new(), Vec::new());
        for (i, p) in self.stl_paths.iter().enumerate() {
            let loaded = geometry::load_prepared(Path::new(p.trim()), self.ext.stl_scale, &self.ext.body_xf[i], self.ext.cleanup)
                .and_then(|(tris, rm)| stl::info_from_triangles(&tris).map(|info| (info, tris, rm)));
            match loaded {
                Ok((info, tris, rm)) => {
                    infos.push(Ok(info));
                    tris_all.push(tris);
                    removed.push(rm);
                }
                Err(e) => {
                    infos.push(Err(e));
                    tris_all.push(Vec::new());
                    removed.push(0);
                }
            }
        }
        self.stl_infos = infos;
        self.stl_removed = removed;
        self.body_tris = tris_all;
        if self.selected_body >= n {
            self.selected_body = n.saturating_sub(1);
        }
        self.avail_ram = external::available_ram_gb();
    }

    fn add_stl(&mut self, path: String) {
        let mut p = path.trim().to_string();
        if p.is_empty() {
            return;
        }
        if geometry::is_cad_file(&p) {
            // STEP / IGES: let Gmsh turn the surfaces into an STL first
            let stem = Path::new(&p).file_stem().map_or("part".to_string(), |s| s.to_string_lossy().to_string());
            let out = PathBuf::from(&self.ext_case_dir).join("imported").join(format!("{stem}.stl"));
            let _ = std::fs::create_dir_all(out.parent().unwrap());
            match geometry::step_to_stl(Path::new(&p), &out, self.step_size) {
                Ok(()) => {
                    p = out.display().to_string();
                    if (self.ext.stl_scale - 1.0).abs() < 1e-12 {
                        self.ext.stl_scale = 0.001; // CAD files are almost always in millimetres
                    }
                    self.set_status("STEP converted to STL (units set to mm: change them if your CAD is in metres)", GOOD);
                }
                Err(e) => {
                    self.set_status(e, BAD);
                    return;
                }
            }
        }
        if !self.stl_paths.contains(&p) {
            self.stl_paths.push(p);
            self.selected_body = self.stl_paths.len() - 1;
        }
        self.reload_stls();
        match self.combined() {
            Some(i) if i.open_edges == 0 => self.set_status("Geometry loaded. Next: set the physics and generate the mesh", GOOD),
            Some(_) => self.set_status("The geometry has open edges: repair the STL before meshing", BAD),
            None => self.set_status("Could not read the geometry: see the Geometry tab", BAD),
        }
    }

    fn remove_stl(&mut self, i: usize) {
        if i < self.stl_paths.len() {
            self.stl_paths.remove(i);
            if i < self.ext.body_xf.len() {
                self.ext.body_xf.remove(i);
            }
            self.reload_stls();
        }
    }

    // ------------------------------------------------------------------ checks and report

    /// Everything the validator has to say about the current setup.
    fn issues(&self, for_solve: bool) -> Vec<Issue> {
        let info = self.combined();
        let ctx = physics::Ctx {
            info: info.as_ref(),
            bodies: self.stl_paths.len(),
            mesh_ok: self.mesh_report.as_ref().map_or(false, |r| r.cells.is_some()),
            for_solve,
            avail_ram_gb: self.avail_ram,
        };
        physics::validate(&self.ext, &ctx)
    }

    fn export_report(&mut self) {
        let Some(info) = self.combined() else {
            self.set_status("Add a valid STL first", WARN);
            return;
        };
        let version = self.history.iter().find_map(|r| (!r.openfoam_version.is_empty()).then(|| r.openfoam_version.clone()));
        let mut text = external::build_report(&info, self.stl_paths.len(), &self.ext, self.mesh_report.as_ref(), self.coeffs.as_ref());
        text += "\n## Methodology (draft paragraph)\n\n";
        text += &elio::methodology(&info, self.stl_paths.len(), &self.ext, self.mesh_report.as_ref(), version.as_deref());
        text += "\n\n## Interpretation\n\n";
        for l in elio::interpret_results(&info, &self.ext, self.coeffs.as_ref()) {
            text += &format!("- {l}\n");
        }
        if let Some(st) = &self.study {
            text += &format!("\n## Study: {}\n\n```\n{}```\n", st.param.label(), study::rows_csv(st.param, &st.rows));
        }
        if !self.history.is_empty() {
            text += &format!("\n## Run history\n\n```\n{}```\n", history::records_csv(&self.history));
        }
        let path = PathBuf::from(&self.ext_case_dir).join("report.md");
        match std::fs::create_dir_all(&self.ext_case_dir).and_then(|_| std::fs::write(&path, text)) {
            Ok(()) => self.set_status(format!("Report saved: {}", path.display()), GOOD),
            Err(e) => self.set_status(format!("Could not save report: {e}"), BAD),
        }
    }

    fn save_screenshot(&mut self, ctx: &egui::Context, img: &egui::ColorImage) {
        let [w, h] = img.size;
        let rgba: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
        let ppp = ctx.pixels_per_point();
        let (data, cw, ch) = match self.view_rect {
            Some(r) => openelio::image_export::crop_rgba(&rgba, w, h, (r.left() * ppp) as usize, (r.top() * ppp) as usize, (r.width() * ppp) as usize, (r.height() * ppp) as usize),
            None => (rgba, w, h),
        };
        let dir = PathBuf::from(&self.ext_case_dir);
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join(format!("screenshot_{}.png", history::now_unix()));
        match openelio::image_export::save_png(&path, &data, cw, ch) {
            Ok(()) => self.set_status(format!("Screenshot saved: {} ({cw}x{ch} px)", path.display()), GOOD),
            Err(e) => self.set_status(format!("Could not save the screenshot: {e}"), BAD),
        }
    }

    // ------------------------------------------------------------------ shared widgets

    fn steps(&self) -> [(&'static str, Step); 4] {
        let geo = if self.stl_infos.is_empty() {
            Step::Todo
        } else if self.combined().map_or(false, |i| i.open_edges == 0) {
            Step::Done
        } else {
            Step::Failed
        };
        let mesh = if self.running && self.job == JobKind::Mesh {
            Step::Active
        } else if self.failed == Some(JobKind::Mesh) {
            Step::Failed
        } else {
            match &self.mesh_report {
                Some(r) if r.ok == Some(false) => Step::Failed,
                Some(r) if r.cells.is_some() => Step::Done,
                _ => Step::Todo,
            }
        };
        let solve = if self.running && self.job == JobKind::Solve {
            Step::Active
        } else if self.failed == Some(JobKind::Solve) {
            Step::Failed
        } else if self.solved {
            Step::Done
        } else {
            Step::Todo
        };
        let results = if self.slice.is_some() {
            Step::Done
        } else if self.slice_rx.is_some() {
            Step::Active
        } else {
            Step::Todo
        };
        [("Geometry", geo), ("Mesh", mesh), ("Solve", solve), ("Results", results)]
    }

    fn status_row(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if self.running {
                ui.spinner();
            }
            let paused = self.ctl.paused.load(Ordering::Relaxed);
            if paused {
                theme::pill(ui, "Paused", WARN);
            } else {
                let s = self.status.clone();
                theme::pill(ui, &s, self.status_color);
            }
            let time = match (self.job_start, self.elapsed) {
                (Some(t), _) => Some(format!("elapsed {}", fmt_dur(t.elapsed()))),
                (None, Some(e)) => Some(format!("took {}", fmt_dur(e))),
                _ => None,
            };
            if let Some(t) = time {
                ui.weak(t);
            }
            if self.running {
                if paused {
                    if ui.button("Resume").clicked() {
                        self.ctl.resume();
                    }
                } else if ui.button("Pause").on_hover_text("Freezes the solver; Resume continues exactly where it stopped").clicked() {
                    self.ctl.pause();
                }
                if ui.button("Stop").clicked() {
                    self.ctl.stop();
                    if let Some(st) = self.study.as_mut() {
                        st.skip_remaining();
                    }
                }
            }
        });
    }

    fn log_panel(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("log").resizable(true).min_height(90.0).default_height(150.0).show(ctx, |ui| {
            ui.label(RichText::new("Log").strong());
            // show_rows draws only the visible lines, so very long logs stay fast
            let row_h = ui.text_style_height(&egui::TextStyle::Monospace);
            egui::ScrollArea::vertical().stick_to_bottom(true).auto_shrink([false, false]).show_rows(ui, row_h, self.log.len(), |ui, range| {
                for i in range {
                    ui.add(egui::Label::new(RichText::new(&self.log[i]).monospace()).truncate(true));
                }
            });
        });
    }
}

// ====================================================================== window
impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain(ctx);

        // live Cd / Cl and CPU / RAM while a job runs
        if self.running && self.job == JobKind::Solve && self.last_poll.elapsed() > Duration::from_secs(2) {
            self.refresh_coeffs();
            self.last_poll = Instant::now();
        }
        if self.running && self.last_sample.elapsed() > Duration::from_secs(1) {
            let t = self.job_start.map_or(0.0, |s| s.elapsed().as_secs_f64());
            self.sampler.sample(t);
            self.last_sample = Instant::now();
        }
        if self.running || self.slice_rx.is_some() {
            ctx.request_repaint_after(Duration::from_millis(500)); // keeps the timer ticking
        }

        // screenshots: ask for one, then save it when the image arrives
        if self.want_screenshot {
            self.want_screenshot = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot);
        }
        let shots: Vec<Arc<egui::ColorImage>> = ctx.input(|i| {
            i.raw.events.iter().filter_map(|e| if let egui::Event::Screenshot { image, .. } = e { Some(image.clone()) } else { None }).collect()
        });
        for img in shots {
            self.save_screenshot(ctx, &img);
        }

        // drag & drop STL / STEP files onto the window
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if !dropped.is_empty() {
            for f in dropped {
                if let Some(path) = f.path {
                    self.add_stl(path.display().to_string());
                }
            }
            self.tab = Tab::Geometry;
        }

        egui::TopBottomPanel::top("tabs").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("OpenElio").heading().color(ACCENT).strong());
                ui.add_space(10.0);
                for (t, name) in [
                    (Tab::Geometry, "Geometry"),
                    (Tab::Mesh, "Mesh"),
                    (Tab::Physics, "Physics"),
                    (Tab::Solver, "Solver"),
                    (Tab::Viz, "Visualization"),
                    (Tab::Analysis, "Analysis"),
                    (Tab::Studies, "Studies"),
                    (Tab::Elio, "Elio AI"),
                ] {
                    ui.selectable_value(&mut self.tab, t, name);
                }
                ui.separator();
                ui.selectable_value(&mut self.tab, Tab::Cavity, "Cavity demo");
                ui.selectable_value(&mut self.tab, Tab::CavityResults, "Cavity results");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.weak(format!("v{VERSION}"));
                });
            });
        });

        match self.tab {
            Tab::Geometry => self.geometry_tab(ctx),
            Tab::Mesh => self.mesh_tab(ctx),
            Tab::Physics => self.physics_tab(ctx),
            Tab::Solver => self.solver_tab(ctx),
            Tab::Viz => self.viz_tab(ctx),
            Tab::Analysis => self.analysis_tab(ctx),
            Tab::Studies => self.studies_tab(ctx),
            Tab::Elio => self.elio_tab(ctx),
            Tab::Cavity => self.cavity_tab(ctx),
            Tab::CavityResults => self.cavity_results_tab(ctx),
        }
    }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1360.0, 840.0]).with_min_inner_size([1080.0, 640.0]),
        ..Default::default()
    };
    eframe::run_native(
        "OpenElio",
        options,
        Box::new(|cc| {
            theme::apply(&cc.egui_ctx);
            let mut app = App::default();
            app.restore_previous();
            Box::new(app)
        }),
    )
}
