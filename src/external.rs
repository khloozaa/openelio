//! External-flow workflow: STL body in a wind-tunnel box -> snappyHexMesh -> simpleFoam (k-omega SST).
//! Flow direction is +x. STL units must be meters.
use crate::dicts::write;
use crate::geometry::{self, BodyXf};
use crate::stl::StlInfo;
use serde::{Deserialize, Serialize};
use std::{fs, io, path::{Path, PathBuf}};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum Turb {
    Laminar,
    KEpsilon,
    #[default]
    KOmegaSST,
    SpalartAllmaras,
}

impl Turb {
    pub const ALL: [Turb; 4] = [Turb::KOmegaSST, Turb::KEpsilon, Turb::SpalartAllmaras, Turb::Laminar];
    pub fn label(self) -> &'static str {
        match self {
            Turb::Laminar => "Laminar (no turbulence model)",
            Turb::KEpsilon => "k-epsilon",
            Turb::KOmegaSST => "k-omega SST",
            Turb::SpalartAllmaras => "Spalart-Allmaras",
        }
    }
    fn model(self) -> &'static str {
        match self {
            Turb::Laminar => "laminar",
            Turb::KEpsilon => "kEpsilon",
            Turb::KOmegaSST => "kOmegaSST",
            Turb::SpalartAllmaras => "SpalartAllmaras",
        }
    }
    /// Transported turbulence variables (their convection schemes and solvers).
    fn scalars(self) -> &'static [&'static str] {
        match self {
            Turb::Laminar => &[],
            Turb::KEpsilon => &["k", "epsilon"],
            Turb::KOmegaSST => &["k", "omega"],
            Turb::SpalartAllmaras => &["nuTilda"],
        }
    }
}

/// Convection scheme: first-order upwind is robust, linear-upwind is second order, limited-linear is in between.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum Conv {
    Upwind,
    #[default]
    LinearUpwind,
    LimitedLinear,
}

impl Conv {
    pub const ALL: [Conv; 3] = [Conv::Upwind, Conv::LinearUpwind, Conv::LimitedLinear];
    pub fn label(self) -> &'static str {
        match self {
            Conv::Upwind => "Upwind (1st order, most robust)",
            Conv::LinearUpwind => "Linear-upwind (2nd order)",
            Conv::LimitedLinear => "Limited linear (2nd order, bounded)",
        }
    }
    /// OpenFOAM scheme text for a vector (`U`) or scalar field.
    fn text(self, field: &str, vector: bool) -> String {
        match (self, vector) {
            (Conv::Upwind, _) => "Gauss upwind".to_string(),
            (Conv::LinearUpwind, _) => format!("Gauss linearUpwind grad({field})"),
            (Conv::LimitedLinear, true) => "Gauss limitedLinearV 1".to_string(),
            (Conv::LimitedLinear, false) => "Gauss limitedLinear 1".to_string(),
        }
    }
}

/// What the bottom face of the box is (only used when a ground plane is switched on).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum GroundMode {
    #[default]
    Slip,
    NoSlip,
    Moving,
}

impl GroundMode {
    pub const ALL: [GroundMode; 3] = [GroundMode::Slip, GroundMode::NoSlip, GroundMode::Moving];
    pub fn label(self) -> &'static str {
        match self {
            GroundMode::Slip => "Free slip",
            GroundMode::NoSlip => "Stationary wall",
            GroundMode::Moving => "Moving road (same speed as the air)",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ExternalSettings {
    pub speed: f64,      // inlet speed, m/s
    pub nu: f64,         // kinematic viscosity, m^2/s
    pub intensity: f64,  // inlet turbulence intensity (0.05 = 5 %)
    pub up: f64,         // domain length upstream of the body, in body lengths
    pub down: f64,       // downstream
    pub side: f64,       // half-width / half-height, in body lengths
    pub base_div: f64,   // background cells per body length
    pub surf_min: u32,   // refinement level on the surface
    pub surf_max: u32,   // refinement level on curved parts
    pub region_level: u32, // refinement level in the shell around the body
    pub region_dist: f64,  // thickness of that shell, in body lengths
    pub cores: u32,
    pub iterations: u32,
    pub aoa_deg: f64,        // angle of attack in the x-z plane, degrees
    pub layers: u32,         // boundary layers on the body (0 = off, experimental)
    pub force_coeffs: bool,  // write Cd / Cl during the run
    pub stl_scale: f64,      // multiply STL coordinates by this to get metres (0.001 for mm)
    pub turbulence: Turb,
    pub transient: bool,     // pimpleFoam instead of simpleFoam
    pub end_time: f64,       // transient: simulated seconds
    pub dt0: f64,            // transient: first time step
    pub max_co: f64,         // transient: maximum Courant number
    pub ground_plane: bool,  // put a ground plane under the body
    pub ground_gap: f64,     // gap between body and ground, in body lengths
    pub ground: GroundMode,
    pub edge_level: u32,     // 0 = off, otherwise sharp edges are refined to this level
    pub heat: bool,          // passive temperature field (forced convection)
    pub t_inlet_c: f64,      // air temperature, degrees C
    pub t_wall_c: f64,       // body wall temperature, degrees C
    pub rho: f64,            // fluid density, kg/m3 (for forces, pressure drop and pumping power)
    pub conv_u: Conv,        // convection scheme for velocity
    pub conv_turb: Conv,     // convection scheme for turbulence variables and temperature
    pub relax: f64,          // under-relaxation of the equations (steady runs)
    pub residual_target: f64, // steady runs stop when all residuals fall below this
    pub body_xf: Vec<BodyXf>, // placement of each body (same order as the STL list)
    pub cleanup: bool,       // remove degenerate triangles when writing the STL files
    pub flux_monitors: bool, // write inlet/outlet mass flow and pressure during the run
}

impl ExternalSettings {
    /// A car-like setup: moving road, fine surface, sharp edges.
    pub fn preset_car() -> Self {
        Self {
            speed: 30.0,
            down: 8.0,
            surf_min: 3,
            surf_max: 5,
            ground_plane: true,
            ground: GroundMode::Moving,
            ground_gap: 0.02,
            edge_level: 4,
            ..Default::default()
        }
    }
    /// A wing or airfoil-like setup: small angle of attack, edge capture.
    pub fn preset_wing() -> Self {
        Self { speed: 40.0, aoa_deg: 4.0, edge_level: 4, surf_max: 5, ..Default::default() }
    }
}

pub fn default_cores() -> u32 {
    let n = std::thread::available_parallelism().map(|n| n.get() as u32).unwrap_or(2);
    (n / 2).max(1)
}

impl Default for ExternalSettings {
    fn default() -> Self {
        Self {
            speed: 10.0,
            nu: 1.5e-5,
            intensity: 0.05,
            up: 3.0,
            down: 6.0,
            side: 3.0,
            base_div: 8.0,
            surf_min: 3,
            surf_max: 4,
            region_level: 3,
            region_dist: 0.5,
            cores: default_cores(),
            iterations: 500,
            aoa_deg: 0.0,
            layers: 0,
            force_coeffs: true,
            stl_scale: 1.0,
            turbulence: Turb::KOmegaSST,
            transient: false,
            end_time: 2.0,
            dt0: 0.001,
            max_co: 0.9,
            ground_plane: false,
            ground_gap: 0.02,
            ground: GroundMode::Slip,
            edge_level: 0,
            heat: false,
            t_inlet_c: 20.0,
            t_wall_c: 60.0,
            rho: 1.204,
            conv_u: Conv::LinearUpwind,
            conv_turb: Conv::Upwind,
            relax: 0.9,
            residual_target: 1e-4,
            body_xf: Vec::new(),
            cleanup: true,
            flux_monitors: false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Domain {
    pub min: [f64; 3],
    pub max: [f64; 3],
    pub cells: [u32; 3],
    pub dx: f64,
}

pub fn domain(info: &StlInfo, s: &ExternalSettings) -> Domain {
    let l = info.max_extent();
    let c = info.center();
    let dx = l / s.base_div.max(1.0);
    let (zlo, zhi) = if s.ground_plane {
        (info.min[2] - s.ground_gap * l, info.max[2] + s.side * l)
    } else {
        (c[2] - s.side * l, c[2] + s.side * l)
    };
    let lo = [info.min[0] - s.up * l, c[1] - s.side * l, zlo];
    let hi = [info.max[0] + s.down * l, c[1] + s.side * l, zhi];
    let mut cells = [0u32; 3];
    let mut max = [0.0; 3];
    for k in 0..3 {
        cells[k] = (((hi[k] - lo[k]) / dx).ceil() as u32).max(1);
        max[k] = lo[k] + cells[k] as f64 * dx; // cubic background cells
    }
    Domain { min: lo, max, cells, dx }
}

/// Rough cell-count estimate (good to about +-50 %). The real number comes from checkMesh.
pub fn estimate_cells(info: &StlInfo, s: &ExternalSettings) -> f64 {
    let d = domain(info, s);
    let base = d.cells[0] as f64 * d.cells[1] as f64 * d.cells[2] as f64;
    let fine = d.dx / 2f64.powi(s.surf_max as i32);
    let surface = info.area * 2.0 / (fine * fine);
    let shell_cell = d.dx / 2f64.powi(s.region_level as i32);
    let shell = info.area * s.region_dist * info.max_extent() / shell_cell.powi(3);
    base + surface + shell
}

/// Peak memory while meshing is roughly 2.5 GB per million cells.
pub fn estimate_mesh_ram_gb(cells: f64) -> f64 {
    cells / 1.0e6 * 2.5
}

pub fn available_ram_gb() -> Option<f64> {
    let t = fs::read_to_string("/proc/meminfo").ok()?;
    let line = t.lines().find(|l| l.starts_with("MemAvailable:"))?;
    let kb: f64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kb / 1.0e6)
}

// ---------------------------------------------------------------- dictionaries

/// Flow direction (unit vector) from the angle of attack.
pub fn flow_dir(s: &ExternalSettings) -> [f64; 3] {
    let a = s.aoa_deg.to_radians();
    // snap rounding noise (6e-17, -0) to clean zeros so the dictionaries stay readable
    let clean = |x: f64| if x.abs() < 1e-12 { 0.0 } else { x };
    [clean(a.cos()), 0.0, clean(a.sin())]
}

/// What the force-coefficient function object needs to know about the body.
#[derive(Clone, Debug)]
pub struct CoeffSetup {
    pub patches: Vec<String>,
    pub aref: f64,
    pub lref: f64,
    pub cofr: [f64; 3],
}

/// Wall patches (everything snappyHexMesh made from the STL) plus reference values from the STL.
pub fn coeff_setup(info: &StlInfo, patches: &[String]) -> CoeffSetup {
    CoeffSetup {
        patches: patches.iter().filter(|p| classify(p) == Kind::Wall).cloned().collect(),
        aref: info.proj_area[0].max(1e-12),
        lref: info.max_extent(),
        cofr: info.center(),
    }
}

pub fn control_dict(s: &ExternalSettings, coeffs: Option<&CoeffSetup>) -> String {
    let mut t = if s.transient {
        format!(
            "application pimpleFoam;\nstartFrom startTime;\nstartTime 0;\nstopAt endTime;\nendTime {};\n\
             deltaT {};\nadjustTimeStep yes;\nmaxCo {};\nwriteControl adjustableRunTime;\nwriteInterval {};\n\
             purgeWrite 3;\nwriteFormat binary;\nwritePrecision 8;\nwriteCompression off;\ntimeFormat general;\n\
             timePrecision 6;\nrunTimeModifiable true;\n",
            s.end_time,
            s.dt0,
            s.max_co,
            s.end_time / 10.0
        )
    } else {
        format!(
            "application simpleFoam;\nstartFrom startTime;\nstartTime 0;\nstopAt endTime;\nendTime {};\n\
             deltaT 1;\nwriteControl timeStep;\nwriteInterval {};\npurgeWrite 2;\nwriteFormat binary;\n\
             writePrecision 8;\nwriteCompression off;\ntimeFormat general;\ntimePrecision 6;\nrunTimeModifiable true;\n",
            s.iterations,
            (s.iterations / 5).max(1)
        )
    };

    let mut funcs = String::new();
    if let Some(c) = coeffs {
        let d = flow_dir(s);
        let lift = [0.0 - d[2], 0.0, d[0]]; // 0.0 - x avoids printing -0
        funcs += &format!(
            "    forceCoeffs1\n    {{\n        type forceCoeffs;\n        libs (\"libforces.so\");\n\
             \x20       writeControl timeStep;\n        writeInterval 1;\n        patches ({});\n\
             \x20       rho rhoInf;\n        rhoInf 1;\n        liftDir ({} {} {});\n        dragDir ({} {} {});\n\
             \x20       CofR ({} {} {});\n        pitchAxis (0 1 0);\n        magUInf {};\n        lRef {};\n        Aref {};\n    }}\n",
            c.patches.join(" "), lift[0], lift[1], lift[2], d[0], d[1], d[2],
            c.cofr[0], c.cofr[1], c.cofr[2], s.speed, c.lref, c.aref
        );
    }
    if s.heat {
        // Prandtl number 0.71 (air), turbulent Prandtl number 0.9
        let diff = if s.turbulence == Turb::Laminar {
            format!("diffusivity constant;\n        D {};", s.nu / 0.71)
        } else {
            "diffusivity viscosity;\n        alphaD 1.4084507;\n        alphaDt 1.1111111;".to_string()
        };
        funcs += &format!(
            "    scalarTransport1\n    {{\n        type scalarTransport;\n        libs (\"libsolverFunctionObjects.so\");\n\
             \x20       field T;\n        schemesField T;\n        {diff}\n        resetOnStartUp no;\n    }}\n"
        );
    }
    if s.flux_monitors {
        for (name, field, op, patch) in FLUX_MONITORS {
            funcs += &format!(
                "    {name}\n    {{\n        type surfaceFieldValue;\n        libs (\"libfieldFunctionObjects.so\");\n\
                 \x20       fields ({field});\n        operation {op};\n        regionType patch;\n        name {patch};\n\
                 \x20       writeFields no;\n        writeControl timeStep;\n        writeInterval 1;\n    }}\n"
            );
        }
    }
    if !funcs.is_empty() {
        t += &format!("\nfunctions\n{{\n{funcs}}}\n");
    }
    t
}

/// (function object name, field, operation, patch) written when flux monitors are on.
pub const FLUX_MONITORS: [(&str, &str, &str, &str); 4] = [
    ("inletFlux", "phi", "sum", "inlet"),
    ("outletFlux", "phi", "sum", "outlet"),
    ("inletP", "p", "areaAverage", "inlet"),
    ("outletP", "p", "areaAverage", "outlet"),
];

/// Reads the last column of postProcessing/<name>/<time>/surfaceFieldValue.dat as (time, value) pairs.
pub fn load_monitor(case: &Path, name: &str) -> Result<Vec<(f64, f64)>, String> {
    let base = case.join("postProcessing").join(name);
    let mut dirs: Vec<(f64, PathBuf)> = fs::read_dir(&base)
        .map_err(|_| format!("no data for monitor {name} yet"))?
        .flatten()
        .filter_map(|e| Some((e.file_name().to_string_lossy().parse::<f64>().ok()?, e.path())))
        .collect();
    dirs.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());
    let dir = dirs.first().ok_or("monitor folder is empty")?.1.clone();
    let file = fs::read_dir(&dir).map_err(|e| e.to_string())?.flatten().map(|e| e.path()).find(|p| p.extension().map_or(false, |x| x == "dat")).ok_or("no .dat file")?;
    parse_monitor(&fs::read_to_string(file).map_err(|e| e.to_string())?)
}

pub fn parse_monitor(text: &str) -> Result<Vec<(f64, f64)>, String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let l = line.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        let v: Vec<f64> = l.split_whitespace().filter_map(|x| x.parse().ok()).collect();
        if v.len() >= 2 {
            out.push((v[0], v[v.len() - 1]));
        }
    }
    if out.is_empty() { Err("monitor file has no data".into()) } else { Ok(out) }
}

/// Rewrites system/controlDict with the force-coefficient function object (needs the finished mesh).
pub fn write_control(case: &Path, s: &ExternalSettings, coeffs: Option<&CoeffSetup>) -> io::Result<()> {
    write(case, "system/controlDict", "dictionary", &control_dict(s, coeffs))
}

/// Removes results of an earlier solver run so old data is never shown by mistake.
pub fn clean_results(case: &Path) {
    let _ = fs::remove_dir_all(case.join("postProcessing"));
    let _ = fs::remove_dir_all(case.join("VTK"));
}

pub fn block_mesh_dict(d: &Domain, ground_is_wall: bool) -> String {
    let (a, b) = (d.min, d.max);
    let ground = if ground_is_wall { "wall" } else { "patch" };
    format!(
        "convertToMeters 1;\n\
         vertices\n(\n    ({} {} {})\n    ({} {} {})\n    ({} {} {})\n    ({} {} {})\n\
         \x20   ({} {} {})\n    ({} {} {})\n    ({} {} {})\n    ({} {} {})\n);\n\
         blocks ( hex (0 1 2 3 4 5 6 7) ({} {} {}) simpleGrading (1 1 1) );\n\
         edges ();\n\
         boundary\n(\n\
         \x20   inlet  {{ type patch; faces ( (0 4 7 3) ); }}\n\
         \x20   outlet {{ type patch; faces ( (2 6 5 1) ); }}\n\
         \x20   ground {{ type {ground}; faces ( (0 3 2 1) ); }}\n\
         \x20   sides  {{ type patch; faces ( (1 5 4 0) (3 7 6 2) (4 5 6 7) ); }}\n);\n",
        a[0], a[1], a[2], b[0], a[1], a[2], b[0], b[1], a[2], a[0], b[1], a[2],
        a[0], a[1], b[2], b[0], a[1], b[2], b[0], b[1], b[2], a[0], b[1], b[2],
        d.cells[0], d.cells[1], d.cells[2]
    )
}

const SNAPPY: &str = r#"castellatedMesh true;
snap            true;
addLayers       @ADDL@;

geometry
{
@GEOMETRY@}

castellatedMeshControls
{
    maxLocalCells       100000000;
    maxGlobalCells      50000000;
    minRefinementCells  10;
    maxLoadUnbalance    0.10;
    nCellsBetweenLevels 3;
    features
    (
@FEATURES@    );
    refinementSurfaces
    {
@SURFACES@    }
    resolveFeatureAngle 30;
    refinementRegions
    {
@REGIONS@    }
    locationInMesh (@LOC@);
    allowFreeStandingZoneFaces true;
}

snapControls
{
    nSmoothPatch    3;
    tolerance       2.0;
    nSolveIter      30;
    nRelaxIter      5;
    nFeatureSnapIter 10;
    implicitFeatureSnap false;
    explicitFeatureSnap false;
    multiRegionFeatureSnap false;
}

addLayersControls
{
    relativeSizes       true;
    layers @LAYERS@
    expansionRatio      1.2;
    finalLayerThickness 0.5;
    minThickness        0.1;
    nGrow               0;
    featureAngle        130;
    nRelaxIter          5;
    nSmoothSurfaceNormals 1;
    nSmoothNormals      3;
    nSmoothThickness    10;
    maxFaceThicknessRatio 0.5;
    maxThicknessToMedialRatio 0.3;
    minMedialAxisAngle  90;
    nBufferCellsNoExtrude 0;
    nLayerIter          50;
    nRelaxedIter        20;
}

meshQualityControls
{
    maxNonOrtho         65;
    maxBoundarySkewness 20;
    maxInternalSkewness 4;
    maxConcave          80;
    minVol              1e-13;
    minTetQuality       1e-15;
    minArea             -1;
    minTwist            0.02;
    minDeterminant      0.001;
    minFaceWeight       0.05;
    minVolRatio         0.01;
    minTriangleTwist    -1;
    nSmoothScale        4;
    errorReduction      0.75;
    relaxed
    {
        maxNonOrtho 75;
    }
}

mergeTolerance 1e-6;
"#;

/// Point that is certainly in the fluid: halfway between the inlet and the first body, on the centre line.
pub fn location_in_mesh(info: &StlInfo, d: &Domain) -> [f64; 3] {
    let c = info.center();
    [0.5 * (d.min[0] + info.min[0]), c[1], c[2]]
}

/// snappyHexMeshDict for `n_bodies` STL files named body0.stl, body1.stl, ...
pub fn snappy_dict(info: &StlInfo, d: &Domain, s: &ExternalSettings, n_bodies: usize) -> String {
    let n = n_bodies.max(1);
    let loc = location_in_mesh(info, d);
    let (addl, layers) = if s.layers > 0 {
        ("true", format!("{{ \"body.*\" {{ nSurfaceLayers {}; }} }}", s.layers))
    } else {
        ("false", "{}".to_string())
    };
    let geometry: String = (0..n)
        .map(|i| format!("    body{i}.stl\n    {{\n        type triSurfaceMesh;\n        name body{i};\n    }}\n"))
        .collect();
    let surfaces: String = (0..n)
        .map(|i| {
            format!(
                "        body{i}\n        {{\n            level ({} {});\n            patchInfo {{ type wall; }}\n        }}\n",
                s.surf_min,
                s.surf_max.max(s.surf_min)
            )
        })
        .collect();
    let dist = s.region_dist * info.max_extent();
    let regions: String = (0..n)
        .map(|i| format!("        body{i}\n        {{\n            mode distance;\n            levels (({dist} {}));\n        }}\n", s.region_level))
        .collect();
    let features: String = if s.edge_level > 0 {
        (0..n).map(|i| format!("        {{ file \"body{i}.eMesh\"; level {}; }}\n", s.edge_level)).collect()
    } else {
        String::new()
    };
    SNAPPY
        .replace("@ADDL@", addl)
        .replace("@LAYERS@", &layers)
        .replace("@GEOMETRY@", &geometry)
        .replace("@SURFACES@", &surfaces)
        .replace("@REGIONS@", &regions)
        .replace("@FEATURES@", &features)
        .replace("@LOC@", &format!("{} {} {}", loc[0], loc[1], loc[2]))
}

/// Input for the `surfaceFeatures` utility (sharp edge extraction).
pub fn surface_features_dict(n_bodies: usize) -> String {
    let files: Vec<String> = (0..n_bodies.max(1)).map(|i| format!("\"body{i}.stl\"")).collect();
    format!(
        "surfaces ({});\nincludedAngle 150;\nsubsetFeatures\n{{\n    nonManifoldEdges no;\n    openEdges no;\n}}\nwriteObj no;\n",
        files.join(" ")
    )
}

pub fn decompose_dict(s: &ExternalSettings) -> String {
    format!("numberOfSubdomains {};\nmethod scotch;\n", s.cores.max(1))
}

/// Convection schemes for the chosen turbulence model (and temperature).
pub fn fv_schemes(s: &ExternalSettings) -> String {
    let ddt = if s.transient { "Euler" } else { "steadyState" };
    let b = if s.transient { "" } else { "bounded " };
    let mut t = format!(
        "ddtSchemes {{ default {ddt}; }}\ngradSchemes {{ default Gauss linear; }}\ndivSchemes\n{{\n    default none;\n    div(phi,U) {b}{};\n",
        s.conv_u.text("U", true)
    );
    let mut scalars: Vec<&str> = s.turbulence.scalars().to_vec();
    if s.heat {
        scalars.push("T");
    }
    for f in scalars {
        t += &format!("    div(phi,{f}) {b}{};\n", s.conv_turb.text(f, false));
    }
    t += "    div((nuEff*dev2(T(grad(U))))) Gauss linear;\n}\n\
          laplacianSchemes { default Gauss linear corrected; }\n\
          interpolationSchemes { default linear; }\n\
          snGradSchemes { default corrected; }\n\
          wallDist { method meshWave; }\n";
    t
}

pub fn fv_solution(s: &ExternalSettings) -> String {
    const VARS: &str = "\"(U|k|omega|epsilon|nuTilda|T)\"";
    if s.transient {
        format!(
            "solvers\n{{\n    p {{ solver GAMG; smoother GaussSeidel; tolerance 1e-06; relTol 0.01; }}\n\
             \x20   pFinal {{ solver GAMG; smoother GaussSeidel; tolerance 1e-06; relTol 0; }}\n\
             \x20   {VARS} {{ solver smoothSolver; smoother symGaussSeidel; tolerance 1e-08; relTol 0; }}\n\
             \x20   \"(U|k|omega|epsilon|nuTilda|T)Final\" {{ solver smoothSolver; smoother symGaussSeidel; tolerance 1e-08; relTol 0; }}\n}}\n\
             PIMPLE\n{{\n    nOuterCorrectors 1;\n    nCorrectors 2;\n    nNonOrthogonalCorrectors 1;\n}}\n"
        )
    } else {
        format!(
            "solvers\n{{\n    p {{ solver GAMG; smoother GaussSeidel; tolerance 1e-06; relTol 0.1; }}\n\
             \x20   {VARS} {{ solver smoothSolver; smoother symGaussSeidel; tolerance 1e-08; relTol 0.1; }}\n}}\n\
             SIMPLE\n{{\n    nNonOrthogonalCorrectors 1;\n    consistent yes;\n    residualControl\n    {{\n\
             \x20       p {tol};\n        U {tol};\n        \"(k|omega|epsilon|nuTilda)\" {tol};\n    }}\n}}\n\
             relaxationFactors\n{{\n    equations {{ U {rx}; \".*\" {rx}; }}\n}}\n",
            tol = s.residual_target,
            rx = s.relax
        )
    }
}

fn turbulence_body(s: &ExternalSettings) -> String {
    if s.turbulence == Turb::Laminar {
        "simulationType laminar;\n".to_string()
    } else {
        format!("simulationType RAS;\nRAS\n{{\n    model {};\n    turbulence on;\n    printCoeffs on;\n}}\n", s.turbulence.model())
    }
}

/// Writes every file except the 0/ fields (those need the patch names from the finished mesh).
/// `stls` are the user's STL files; they are copied (and scaled to metres) to body0.stl, body1.stl, ...
pub fn write_case_files(case: &Path, stls: &[PathBuf], info: &StlInfo, s: &ExternalSettings) -> io::Result<()> {
    let d = domain(info, s);
    fs::create_dir_all(case.join("constant/triSurface"))?;
    fs::create_dir_all(case.join("0"))?;
    for (i, src) in stls.iter().enumerate() {
        let dest = case.join(format!("constant/triSurface/body{i}.stl"));
        let xf = s.body_xf.get(i).cloned().unwrap_or_default();
        if (s.stl_scale - 1.0).abs() < 1e-12 && xf.is_identity() && !s.cleanup {
            fs::copy(src, &dest)?;
        } else {
            let (tris, _) = geometry::load_prepared(src, s.stl_scale, &xf, s.cleanup)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
            crate::stl::write_ascii_stl(&dest, &format!("body{i}"), &tris)?;
        }
    }
    let ground_wall = ground_is_wall(s);
    write(case, "system/controlDict", "dictionary", &control_dict(s, None))?;
    write(case, "system/blockMeshDict", "dictionary", &block_mesh_dict(&d, ground_wall))?;
    write(case, "system/snappyHexMeshDict", "dictionary", &snappy_dict(info, &d, s, stls.len()))?;
    write(case, "system/surfaceFeaturesDict", "dictionary", &surface_features_dict(stls.len()))?;
    write(case, "system/decomposeParDict", "dictionary", &decompose_dict(s))?;
    write(case, "system/fvSchemes", "dictionary", &fv_schemes(s))?;
    write(case, "system/fvSolution", "dictionary", &fv_solution(s))?;
    write(case, "constant/transportProperties", "dictionary", &format!("transportModel Newtonian;\nnu {};\n", s.nu))?;
    // the file was renamed between OpenFOAM versions; writing both is harmless
    write(case, "constant/momentumTransport", "dictionary", &turbulence_body(s))?;
    write(case, "constant/turbulenceProperties", "dictionary", &turbulence_body(s))?;
    Ok(())
}

// ---------------------------------------------------------------- boundary conditions

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Inlet,
    Outlet,
    Sides,
    Ground,
    Wall,
}

pub fn classify(patch: &str) -> Kind {
    match patch {
        "inlet" => Kind::Inlet,
        "outlet" => Kind::Outlet,
        "sides" => Kind::Sides,
        "ground" => Kind::Ground,
        _ => Kind::Wall, // everything snappyHexMesh made from the STL files
    }
}

/// True when the bottom face is a real wall (not a free-slip box face).
pub fn ground_is_wall(s: &ExternalSettings) -> bool {
    s.ground_plane && s.ground != GroundMode::Slip
}

/// Reads the patch names out of constant/polyMesh/boundary.
pub fn parse_patches(text: &str) -> Vec<String> {
    let lines: Vec<&str> = text.lines().map(|l| l.trim()).collect();
    let mut out = Vec::new();
    for i in 0..lines.len() {
        let name = lines[i];
        if name.is_empty() || name == "FoamFile" || name.starts_with("//") {
            continue;
        }
        let next = lines[i + 1..].iter().find(|l| !l.is_empty());
        if next == Some(&"{") && !name.contains(' ') && name != "{" {
            out.push(name.to_string());
        }
    }
    out
}

pub fn read_patches(case: &Path) -> Result<Vec<String>, String> {
    let p = case.join("constant/polyMesh/boundary");
    let text = fs::read_to_string(&p).map_err(|_| "No mesh found. Generate the mesh first.".to_string())?;
    let v = parse_patches(&text);
    if v.is_empty() {
        return Err("The mesh boundary file has no patches".into());
    }
    Ok(v)
}

fn k0(s: &ExternalSettings) -> f64 {
    1.5 * (s.intensity * s.speed).powi(2)
}

fn omega0(s: &ExternalSettings, length: f64) -> f64 {
    // omega = sqrt(k) / (Cmu^0.25 * l), turbulent length scale l = 0.1 * body length
    k0(s).sqrt() / (0.5477 * 0.1 * length)
}

fn epsilon0(s: &ExternalSettings, length: f64) -> f64 {
    // epsilon = Cmu^0.75 * k^1.5 / l
    0.1643 * k0(s).powf(1.5) / (0.1 * length)
}

fn nutilda0(s: &ExternalSettings) -> f64 {
    4.0 * s.nu // usual free-stream value: 3 to 5 times the molecular viscosity
}

/// Builds one field file. The closure says what each kind of patch gets; the ground patch counts
/// as a wall or as a slip face depending on the settings.
fn field(dim: &str, internal: &str, patches: &[String], s: &ExternalSettings, f: impl Fn(Kind) -> String) -> String {
    let mut b = format!("dimensions [{dim}];\ninternalField uniform {internal};\nboundaryField\n{{\n");
    for p in patches {
        let kind = match classify(p) {
            Kind::Ground if ground_is_wall(s) => Kind::Wall,
            Kind::Ground => Kind::Sides,
            k => k,
        };
        b += &format!("    {p}\n    {{\n        {}\n    }}\n", f(kind));
    }
    b += "}\n";
    b
}

pub fn field_u(s: &ExternalSettings, patches: &[String]) -> String {
    let d = flow_dir(s);
    let v = format!("({} {} {})", s.speed * d[0], s.speed * d[1], s.speed * d[2]);
    let mut b = format!("dimensions [0 1 -1 0 0 0 0];\ninternalField uniform {v};\nboundaryField\n{{\n");
    for p in patches {
        let body = match classify(p) {
            Kind::Inlet => format!("type fixedValue; value uniform {v};"),
            Kind::Outlet => "type zeroGradient;".to_string(),
            Kind::Sides => "type slip;".to_string(),
            Kind::Ground if !s.ground_plane => "type slip;".to_string(),
            Kind::Ground => match s.ground {
                GroundMode::Slip => "type slip;".to_string(),
                GroundMode::NoSlip => "type noSlip;".to_string(),
                GroundMode::Moving => format!("type fixedValue; value uniform {v};"),
            },
            Kind::Wall => "type noSlip;".to_string(),
        };
        b += &format!("    {p}\n    {{\n        {body}\n    }}\n");
    }
    b += "}\n";
    b
}

pub fn field_p(s: &ExternalSettings, patches: &[String]) -> String {
    field("0 2 -2 0 0 0 0", "0", patches, s, |k| match k {
        Kind::Outlet => "type fixedValue; value uniform 0;".into(),
        _ => "type zeroGradient;".into(),
    })
}

pub fn field_k(s: &ExternalSettings, patches: &[String]) -> String {
    let k = k0(s);
    field("0 2 -2 0 0 0 0", &k.to_string(), patches, s, |kind| match kind {
        Kind::Inlet => format!("type fixedValue; value uniform {k};"),
        Kind::Outlet => format!("type inletOutlet; inletValue uniform {k}; value uniform {k};"),
        Kind::Wall => format!("type kqRWallFunction; value uniform {k};"),
        _ => "type zeroGradient;".into(),
    })
}

pub fn field_omega(s: &ExternalSettings, length: f64, patches: &[String]) -> String {
    let w = omega0(s, length);
    field("0 0 -1 0 0 0 0", &w.to_string(), patches, s, |kind| match kind {
        Kind::Inlet => format!("type fixedValue; value uniform {w};"),
        Kind::Outlet => format!("type inletOutlet; inletValue uniform {w}; value uniform {w};"),
        Kind::Wall => format!("type omegaWallFunction; value uniform {w};"),
        _ => "type zeroGradient;".into(),
    })
}

pub fn field_epsilon(s: &ExternalSettings, length: f64, patches: &[String]) -> String {
    let e = epsilon0(s, length);
    field("0 2 -3 0 0 0 0", &e.to_string(), patches, s, |kind| match kind {
        Kind::Inlet => format!("type fixedValue; value uniform {e};"),
        Kind::Outlet => format!("type inletOutlet; inletValue uniform {e}; value uniform {e};"),
        Kind::Wall => format!("type epsilonWallFunction; value uniform {e};"),
        _ => "type zeroGradient;".into(),
    })
}

pub fn field_nutilda(s: &ExternalSettings, patches: &[String]) -> String {
    let n = nutilda0(s);
    field("0 2 -1 0 0 0 0", &n.to_string(), patches, s, |kind| match kind {
        Kind::Inlet => format!("type fixedValue; value uniform {n};"),
        Kind::Outlet => format!("type inletOutlet; inletValue uniform {n}; value uniform {n};"),
        Kind::Wall => "type fixedValue; value uniform 0;".into(),
        _ => "type zeroGradient;".into(),
    })
}

pub fn field_nut(s: &ExternalSettings, patches: &[String]) -> String {
    let wall = if s.turbulence == Turb::SpalartAllmaras { "nutUSpaldingWallFunction" } else { "nutkWallFunction" };
    field("0 2 -1 0 0 0 0", "0", patches, s, |kind| match kind {
        Kind::Wall => format!("type {wall}; value uniform 0;"),
        _ => "type calculated; value uniform 0;".into(),
    })
}

/// Passive temperature in kelvin: hot body walls, adiabatic box faces.
pub fn field_t(s: &ExternalSettings, patches: &[String]) -> String {
    let (ti, tw) = (s.t_inlet_c + 273.15, s.t_wall_c + 273.15);
    field("0 0 0 1 0 0 0", &ti.to_string(), patches, s, |kind| match kind {
        Kind::Inlet => format!("type fixedValue; value uniform {ti};"),
        Kind::Outlet => format!("type inletOutlet; inletValue uniform {ti}; value uniform {ti};"),
        Kind::Wall => format!("type fixedValue; value uniform {tw};"),
        _ => "type zeroGradient;".into(),
    })
}

pub fn write_fields(case: &Path, info: &StlInfo, s: &ExternalSettings, patches: &[String]) -> io::Result<()> {
    let l = info.max_extent();
    // drop fields left over from a run with another turbulence model
    for f in ["k", "omega", "epsilon", "nuTilda", "nut", "T"] {
        let _ = fs::remove_file(case.join("0").join(f));
    }
    write(case, "0/U", "volVectorField", &field_u(s, patches))?;
    write(case, "0/p", "volScalarField", &field_p(s, patches))?;
    match s.turbulence {
        Turb::Laminar => {}
        Turb::KOmegaSST => {
            write(case, "0/k", "volScalarField", &field_k(s, patches))?;
            write(case, "0/omega", "volScalarField", &field_omega(s, l, patches))?;
            write(case, "0/nut", "volScalarField", &field_nut(s, patches))?;
        }
        Turb::KEpsilon => {
            write(case, "0/k", "volScalarField", &field_k(s, patches))?;
            write(case, "0/epsilon", "volScalarField", &field_epsilon(s, l, patches))?;
            write(case, "0/nut", "volScalarField", &field_nut(s, patches))?;
        }
        Turb::SpalartAllmaras => {
            write(case, "0/nuTilda", "volScalarField", &field_nutilda(s, patches))?;
            write(case, "0/nut", "volScalarField", &field_nut(s, patches))?;
        }
    }
    if s.heat {
        write(case, "0/T", "volScalarField", &field_t(s, patches))?;
    }
    Ok(())
}

// ---------------------------------------------------------------- commands

pub fn mesh_cmds(s: &ExternalSettings) -> String {
    let feat = if s.edge_level > 0 { "surfaceFeatures && " } else { "" };
    if s.cores <= 1 {
        format!("blockMesh && {feat}snappyHexMesh -overwrite && checkMesh")
    } else {
        let n = s.cores;
        format!(
            "blockMesh && {feat}decomposePar -force && mpirun --oversubscribe -np {n} snappyHexMesh -parallel -overwrite \
             && reconstructParMesh -constant && rm -rf processor* && checkMesh"
        )
    }
}

pub fn solver_name(s: &ExternalSettings) -> &'static str {
    if s.transient { "pimpleFoam" } else { "simpleFoam" }
}

fn vtk_export(s: &ExternalSettings) -> String {
    let fields = if s.heat { "(U p T)" } else { "(U p)" };
    format!("{{ foamToVTK -latestTime -ascii -fields '{fields}' || true; }}")
}

pub fn solve_cmds(s: &ExternalSettings) -> String {
    let app = solver_name(s);
    let export = vtk_export(s);
    if s.cores <= 1 {
        format!("{app} && {export}")
    } else {
        let n = s.cores;
        format!(
            "decomposePar -force && mpirun --oversubscribe -np {n} {app} -parallel \
             && reconstructPar -latestTime && rm -rf processor* && {export}"
        )
    }
}

// ---------------------------------------------------------------- mesh report

#[derive(Debug, Default, Clone)]
pub struct MeshReport {
    pub cells: Option<u64>,
    pub max_non_orth: Option<f64>,
    pub max_skew: Option<f64>,
    pub ok: Option<bool>,
}

/// Reads the numbers out of the final `checkMesh` output in the log.
pub fn parse_mesh_report(lines: &[String]) -> Option<MeshReport> {
    let start = lines.iter().rposition(|l| l.trim() == "Mesh stats")?;
    let mut r = MeshReport::default();
    let first_num = |v: &str| v.split_whitespace().next().and_then(|x| x.parse::<f64>().ok());
    for l in &lines[start..] {
        let t = l.trim();
        if let Some(v) = t.strip_prefix("cells:") {
            r.cells = v.trim().parse().ok();
        } else if let Some(v) = t.strip_prefix("Mesh non-orthogonality Max:") {
            r.max_non_orth = first_num(v);
        } else if let Some(v) = t.strip_prefix("Max skewness =") {
            r.max_skew = first_num(v);
        } else if t == "Mesh OK." {
            r.ok = Some(true);
        } else if t.starts_with("Failed") && t.contains("mesh checks") {
            r.ok = Some(false);
        }
    }
    Some(r)
}

// ---------------------------------------------------------------- force coefficients

#[derive(Debug, Default, Clone)]
pub struct Coeffs {
    pub iter: Vec<f64>,
    pub cd: Vec<f64>,
    pub cl: Vec<f64>,
}

impl Coeffs {
    pub fn last(&self) -> Option<(f64, f64)> {
        Some((*self.cd.last()?, *self.cl.last()?))
    }
    /// Mean over the last `n` iterations (a steady run still wiggles a little).
    pub fn mean_last(&self, n: usize) -> Option<(f64, f64)> {
        let len = self.cd.len();
        if len == 0 {
            return None;
        }
        let from = len.saturating_sub(n);
        let k = (len - from) as f64;
        Some((self.cd[from..].iter().sum::<f64>() / k, self.cl[from..].iter().sum::<f64>() / k))
    }
}

/// Reads postProcessing/forceCoeffs1/<time>/coefficient.dat. Columns are found by their header names.
pub fn parse_coefficients(text: &str) -> Result<Coeffs, String> {
    let mut cols: Option<(usize, usize, usize)> = None;
    let mut out = Coeffs::default();
    for line in text.lines() {
        let l = line.trim();
        if let Some(h) = l.strip_prefix('#') {
            let names: Vec<&str> = h.split_whitespace().collect();
            let pos = |n: &str| names.iter().position(|x| *x == n);
            if let (Some(t), Some(d), Some(c)) = (pos("Time"), pos("Cd"), pos("Cl")) {
                cols = Some((t, d, c));
            }
            continue;
        }
        let Some((t, d, c)) = cols else { continue };
        let v: Vec<f64> = l.split_whitespace().filter_map(|x| x.parse().ok()).collect();
        if v.len() > t.max(d).max(c) {
            out.iter.push(v[t]);
            out.cd.push(v[d]);
            out.cl.push(v[c]);
        }
    }
    if cols.is_none() {
        return Err("no 'Time Cd Cl' header in coefficient file".into());
    }
    if out.iter.is_empty() {
        return Err("coefficient file has no data yet".into());
    }
    Ok(out)
}

pub fn find_coeff_file(case: &Path) -> Option<PathBuf> {
    let base = case.join("postProcessing/forceCoeffs1");
    let mut dirs: Vec<(f64, PathBuf)> = fs::read_dir(&base)
        .ok()?
        .flatten()
        .filter_map(|e| Some((e.file_name().to_string_lossy().parse::<f64>().ok()?, e.path())))
        .collect();
    dirs.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());
    for (_, d) in dirs {
        for name in ["coefficient.dat", "forceCoeffs.dat"] {
            if d.join(name).exists() {
                return Some(d.join(name));
            }
        }
    }
    None
}

pub fn load_coefficients(case: &Path) -> Result<Coeffs, String> {
    let p = find_coeff_file(case).ok_or("no force-coefficient file yet")?;
    let text = fs::read_to_string(&p).map_err(|e| e.to_string())?;
    parse_coefficients(&text)
}

// ---------------------------------------------------------------- project file and report

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Project {
    /// Older project files stored one STL here.
    pub stl_path: String,
    pub stl_paths: Vec<String>,
    pub case_dir: String,
    pub settings: ExternalSettings,
}

impl Project {
    pub fn paths(&self) -> Vec<String> {
        if !self.stl_paths.is_empty() {
            self.stl_paths.clone()
        } else if !self.stl_path.is_empty() {
            vec![self.stl_path.clone()]
        } else {
            Vec::new()
        }
    }
}

pub fn save_project(case: &Path, p: &Project) -> io::Result<()> {
    fs::create_dir_all(case)?;
    let text = serde_json::to_string_pretty(p).map_err(|e| io::Error::new(io::ErrorKind::Other, e))?;
    fs::write(case.join("openelio.json"), text)
}

pub fn load_project(case: &Path) -> Result<Project, String> {
    // older versions called the file yourcfd.json
    let text = fs::read_to_string(case.join("openelio.json"))
        .or_else(|_| fs::read_to_string(case.join("yourcfd.json")))
        .map_err(|_| "no openelio.json in that case folder".to_string())?;
    serde_json::from_str(&text).map_err(|e| format!("project file is damaged: {e}"))
}

/// Cd and Cl history as CSV (for plotting in a spreadsheet or Python).
pub fn coeffs_csv(c: &Coeffs) -> String {
    let mut t = String::from("iteration_or_time,Cd,Cl\n");
    for i in 0..c.iter.len() {
        t += &format!("{},{},{}\n", c.iter[i], c.cd[i], c.cl[i]);
    }
    t
}

/// A Markdown summary of the run, for lab notes or a portfolio write-up.
pub fn build_report(info: &StlInfo, bodies: usize, s: &ExternalSettings, mesh: Option<&MeshReport>, coeffs: Option<&Coeffs>) -> String {
    let d = domain(info, s);
    let sz = info.size();
    let mut r = String::from("# yourcfd run report\n\n## Geometry\n");
    r += &format!("- {} body file(s), units scale factor {}\n", bodies, s.stl_scale);
    r += &format!("- Bounding box: {:.4} x {:.4} x {:.4} m, {} triangles\n", sz[0], sz[1], sz[2], info.triangles);
    r += &format!("- Surface area {:.4} m2, frontal area (along x) {:.4} m2\n", info.area, info.proj_area[0]);
    r += &format!("- Closed surface: {}\n", if info.open_edges == 0 { "yes" } else { "NO (open edges found)" });
    r += "\n## Setup\n";
    r += &format!("- Solver: {} ({}), turbulence model: {}\n", solver_name(s), if s.transient { "transient" } else { "steady" }, s.turbulence.label());
    if s.transient {
        r += &format!("- Transient: end time {} s, first step {} s, max Courant {}\n", s.end_time, s.dt0, s.max_co);
    } else {
        r += &format!("- Steady: {} iterations max\n", s.iterations);
    }
    r += &format!("- Inlet speed {} m/s, angle of attack {} deg, nu {} m2/s, turbulence intensity {}\n", s.speed, s.aoa_deg, s.nu, s.intensity);
    r += &format!("- Reynolds number {:.3e} (body length {:.4} m)\n", s.speed * info.max_extent() / s.nu, info.max_extent());
    if s.ground_plane {
        r += &format!("- Ground plane: {} (gap {} body lengths)\n", s.ground.label(), s.ground_gap);
    }
    if s.heat {
        r += &format!("- Passive temperature: inlet {} C, body wall {} C\n", s.t_inlet_c, s.t_wall_c);
    }
    r += &format!("- Domain {:.2} x {:.2} x {:.2} m, background {}x{}x{} cells\n",
        d.max[0] - d.min[0], d.max[1] - d.min[1], d.max[2] - d.min[2], d.cells[0], d.cells[1], d.cells[2]);
    r += &format!("- Refinement: surface {}-{}, shell level {} over {} body lengths, boundary layers {}, edge level {}\n",
        s.surf_min, s.surf_max, s.region_level, s.region_dist, s.layers, s.edge_level);
    r += &format!("- {} cores\n", s.cores);
    r += "\n## Mesh\n";
    match mesh {
        Some(m) => {
            if let Some(c) = m.cells { r += &format!("- Cells: {c}\n"); }
            if let Some(v) = m.max_non_orth { r += &format!("- Max non-orthogonality: {v:.1} deg\n"); }
            if let Some(v) = m.max_skew { r += &format!("- Max skewness: {v:.2}\n"); }
            r += &format!("- checkMesh: {}\n", match m.ok { Some(true) => "Mesh OK", Some(false) => "problems reported", None => "unknown" });
        }
        None => r += "- not generated yet\n",
    }
    r += "\n## Force coefficients\n";
    match coeffs.and_then(|c| c.mean_last(50).map(|m| (c, m))) {
        Some((c, (cd, cl))) => {
            r += &format!("- Cd = {cd:.4}, Cl = {cl:.4} (mean of the last 50 samples, {} written)\n", c.iter.len());
        }
        None => r += "- not available\n",
    }
    r += "\nGenerated by yourcfd. Check the numbers against a published reference before relying on them.\n";
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stl::{info_from_triangles, read_info, sphere_triangles, write_ascii_stl};

    fn sphere_info() -> StlInfo {
        info_from_triangles(&sphere_triangles(0.5, [0.0; 3], 24, 48)).unwrap()
    }

    fn patches() -> Vec<String> {
        ["inlet", "outlet", "sides", "ground", "body0"].iter().map(|s| s.to_string()).collect()
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("yourcfd_ext_{name}"));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn read(case: &Path, rel: &str) -> String {
        std::fs::read_to_string(case.join(rel)).unwrap_or_default()
    }

    #[test]
    fn domain_surrounds_body_with_cubic_cells() {
        let info = sphere_info();
        let d = domain(&info, &ExternalSettings::default());
        assert!(d.min[0] < info.min[0] - 2.9 && d.max[0] > info.max[0] + 5.9);
        for k in 0..3 {
            let cell = (d.max[k] - d.min[k]) / d.cells[k] as f64;
            assert!((cell - d.dx).abs() < 1e-9, "cells must be cubic");
        }
        let loc = location_in_mesh(&info, &d);
        assert!(loc[0] < info.min[0] && loc[0] > d.min[0], "locationInMesh must be in the fluid");
    }

    #[test]
    fn ground_plane_sits_just_under_the_body() {
        let info = sphere_info();
        let s = ExternalSettings { ground_plane: true, ground_gap: 0.05, ..Default::default() };
        let d = domain(&info, &s);
        assert!((d.min[2] - (info.min[2] - 0.05)).abs() < 1e-9);
        assert!(d.max[2] > info.max[2] + 2.0);
    }

    #[test]
    fn finer_settings_give_more_cells() {
        let info = sphere_info();
        let a = estimate_cells(&info, &ExternalSettings::default());
        let b = estimate_cells(&info, &ExternalSettings { surf_max: 6, ..Default::default() });
        let c = estimate_cells(&info, &ExternalSettings { base_div: 16.0, ..Default::default() });
        assert!(b > a && c > a);
    }

    #[test]
    fn snappy_dict_has_levels_location_and_no_leftover_placeholders() {
        let info = sphere_info();
        let s = ExternalSettings { surf_min: 2, surf_max: 5, ..Default::default() };
        let t = snappy_dict(&info, &domain(&info, &s), &s, 1);
        assert!(t.contains("level (2 5);") && t.contains("locationInMesh (") && t.contains("body0.stl"));
        assert!(!t.contains('@'));
    }

    #[test]
    fn two_bodies_get_two_geometry_entries() {
        let info = sphere_info();
        let s = ExternalSettings::default();
        let t = snappy_dict(&info, &domain(&info, &s), &s, 2);
        assert!(t.contains("body0.stl") && t.contains("body1.stl"));
        assert_eq!(t.matches("level (").count(), 2);
        assert_eq!(t.matches("mode distance;").count(), 2);
    }

    #[test]
    fn edge_capture_adds_features_and_surface_features_step() {
        let info = sphere_info();
        let s = ExternalSettings { edge_level: 4, ..Default::default() };
        let t = snappy_dict(&info, &domain(&info, &s), &s, 2);
        assert!(t.contains("file \"body0.eMesh\"; level 4;") && t.contains("body1.eMesh"));
        assert!(surface_features_dict(2).contains("\"body0.stl\" \"body1.stl\""));
        assert!(mesh_cmds(&s).contains("surfaceFeatures"));
        assert!(!mesh_cmds(&ExternalSettings::default()).contains("surfaceFeatures"));
    }

    #[test]
    fn layers_switch_on_in_snappy_dict() {
        let info = sphere_info();
        let off = ExternalSettings::default();
        let on = ExternalSettings { layers: 3, ..Default::default() };
        assert!(snappy_dict(&info, &domain(&info, &off), &off, 1).contains("addLayers       false;"));
        let t = snappy_dict(&info, &domain(&info, &on), &on, 1);
        assert!(t.contains("addLayers       true;") && t.contains("nSurfaceLayers 3;"));
    }

    #[test]
    fn block_mesh_has_four_patches_and_the_ground_type_follows_the_mode() {
        let d = domain(&sphere_info(), &ExternalSettings::default());
        let free = block_mesh_dict(&d, false);
        assert_eq!(free.matches("type patch;").count(), 4);
        assert!(!free.contains("type wall;"));
        assert_eq!(block_mesh_dict(&d, true).matches("type wall;").count(), 1);
        assert!(free.contains(&format!("({} {} {})", d.cells[0], d.cells[1], d.cells[2])));
    }

    #[test]
    fn reads_patch_names() {
        let t = "FoamFile\n{\n    version 2.0;\n}\n\n4\n(\n    inlet\n    {\n        type patch;\n        nFaces 100;\n    }\n    outlet\n    {\n        type patch;\n    }\n    sides\n    {\n        type patch;\n    }\n    body_solid\n    {\n        type wall;\n    }\n)\n";
        assert_eq!(parse_patches(t), vec!["inlet", "outlet", "sides", "body_solid"]);
    }

    #[test]
    fn wall_patches_get_wall_functions_whatever_they_are_called() {
        let p: Vec<String> = ["inlet", "outlet", "sides", "body_solid"].iter().map(|s| s.to_string()).collect();
        let s = ExternalSettings::default();
        assert!(field_k(&s, &p).contains("body_solid") && field_k(&s, &p).contains("kqRWallFunction"));
        assert!(field_u(&s, &p).contains("noSlip"));
        assert!(field_p(&s, &p).contains("fixedValue; value uniform 0;"));
        assert!(field_nut(&s, &p).contains("nutkWallFunction"));
        assert!(field_omega(&s, 1.0, &p).contains("omegaWallFunction"));
    }

    #[test]
    fn ground_modes_change_the_velocity_condition() {
        let block = |s: &ExternalSettings| {
            let u = field_u(s, &patches());
            let a = u.find("ground").unwrap();
            u[a..].split('}').next().unwrap().to_string()
        };
        let base = ExternalSettings { ground_plane: true, speed: 10.0, ..Default::default() };
        assert!(block(&ExternalSettings { ground: GroundMode::Slip, ..base.clone() }).contains("slip"));
        assert!(block(&ExternalSettings { ground: GroundMode::NoSlip, ..base.clone() }).contains("noSlip"));
        assert!(block(&ExternalSettings { ground: GroundMode::Moving, ..base.clone() }).contains("fixedValue; value uniform (10 0 0)"));
        // without a ground plane the bottom is just another free-slip face, whatever the mode says
        let no_plane = ExternalSettings { ground_plane: false, ground: GroundMode::Moving, ..Default::default() };
        assert!(block(&no_plane).contains("slip") && !block(&no_plane).contains("fixedValue"));
        // a wall-like ground gets wall functions
        let wall = ExternalSettings { ground_plane: true, ground: GroundMode::NoSlip, ..Default::default() };
        let k = field_k(&wall, &patches());
        let g = &k[k.find("ground").unwrap()..];
        assert!(g.split('}').next().unwrap().contains("kqRWallFunction"));
    }

    #[test]
    fn turbulence_models_write_their_own_fields() {
        let info = sphere_info();
        for (model, present, absent) in [
            (Turb::KOmegaSST, vec!["k", "omega", "nut"], vec!["epsilon", "nuTilda"]),
            (Turb::KEpsilon, vec!["k", "epsilon", "nut"], vec!["omega", "nuTilda"]),
            (Turb::SpalartAllmaras, vec!["nuTilda", "nut"], vec!["k", "omega", "epsilon"]),
            (Turb::Laminar, vec![], vec!["k", "omega", "epsilon", "nuTilda", "nut"]),
        ] {
            let case = tmp(model.model());
            let s = ExternalSettings { turbulence: model, ..Default::default() };
            std::fs::create_dir_all(case.join("0")).unwrap();
            std::fs::write(case.join("0/omega"), "stale").unwrap(); // left over from another run
            write_fields(&case, &info, &s, &patches()).unwrap();
            for f in present {
                assert!(case.join("0").join(f).exists(), "{} should write {f}", model.model());
            }
            for f in absent {
                assert!(!case.join("0").join(f).exists(), "{} must not leave {f}", model.model());
            }
            assert!(case.join("0/U").exists() && case.join("0/p").exists());
        }
        let s = ExternalSettings { turbulence: Turb::KEpsilon, ..Default::default() };
        assert!(field_epsilon(&s, 1.0, &patches()).contains("epsilonWallFunction"));
        let sa = ExternalSettings { turbulence: Turb::SpalartAllmaras, ..Default::default() };
        assert!(field_nut(&sa, &patches()).contains("nutUSpaldingWallFunction"));
        assert!(turbulence_body(&sa).contains("model SpalartAllmaras;"));
        assert_eq!(turbulence_body(&ExternalSettings { turbulence: Turb::Laminar, ..Default::default() }), "simulationType laminar;\n");
    }

    #[test]
    fn schemes_and_solvers_follow_the_model_and_time_mode() {
        let steady = ExternalSettings::default();
        let a = fv_schemes(&steady);
        assert!(a.contains("steadyState") && a.contains("bounded Gauss upwind") && a.contains("div(phi,omega)"));
        let b = fv_solution(&steady);
        assert!(b.contains("SIMPLE") && b.contains("consistent yes") && !b.contains("PIMPLE"));

        let tr = ExternalSettings { transient: true, turbulence: Turb::KEpsilon, heat: true, ..Default::default() };
        let c = fv_schemes(&tr);
        assert!(c.contains("default Euler;") && !c.contains("bounded"));
        assert!(c.contains("div(phi,epsilon)") && c.contains("div(phi,T)") && !c.contains("div(phi,omega)"));
        let d = fv_solution(&tr);
        assert!(d.contains("PIMPLE") && d.contains("pFinal") && d.contains("Final\""));
        assert!(!fv_schemes(&ExternalSettings { turbulence: Turb::Laminar, ..Default::default() }).contains("div(phi,k)"));
    }

    #[test]
    fn transient_control_dict_uses_pimple_with_adaptive_time_step() {
        let s = ExternalSettings { transient: true, end_time: 3.0, max_co: 0.8, ..Default::default() };
        let t = control_dict(&s, None);
        assert!(t.contains("application pimpleFoam;") && t.contains("adjustTimeStep yes;") && t.contains("maxCo 0.8;"));
        assert!(t.contains("endTime 3;"));
        assert!(control_dict(&ExternalSettings::default(), None).contains("application simpleFoam;"));
        assert!(solve_cmds(&s).contains("pimpleFoam"));
    }

    #[test]
    fn force_coeffs_block_uses_wall_patches_only_and_the_flow_direction() {
        let info = sphere_info();
        let s = ExternalSettings::default();
        let setup = coeff_setup(&info, &patches());
        assert_eq!(setup.patches, vec!["body0"], "the road must not count towards drag");
        let t = control_dict(&s, Some(&setup));
        assert!(t.contains("type forceCoeffs;") && t.contains("patches (body0);"));
        assert!(t.contains("dragDir (1 0 0);") && t.contains("liftDir (0 0 1);"));
        assert!(!control_dict(&s, None).contains("forceCoeffs"));
        let tilted = control_dict(&ExternalSettings { aoa_deg: 90.0, ..Default::default() }, Some(&setup));
        assert!(tilted.contains("liftDir (-1"));
    }

    #[test]
    fn heat_adds_a_temperature_field_and_a_scalar_transport_function() {
        let s = ExternalSettings { heat: true, t_inlet_c: 20.0, t_wall_c: 80.0, ..Default::default() };
        let t = field_t(&s, &patches());
        assert!(t.contains("dimensions [0 0 0 1 0 0 0]") && t.contains("293.15") && t.contains("353.15"));
        let c = control_dict(&s, None);
        assert!(c.contains("scalarTransport1") && c.contains("alphaDt") && c.contains("field T;"));
        let lam = control_dict(&ExternalSettings { heat: true, turbulence: Turb::Laminar, ..Default::default() }, None);
        assert!(lam.contains("diffusivity constant;"));
        assert!(!control_dict(&ExternalSettings::default(), None).contains("scalarTransport"));
        assert!(solve_cmds(&s).contains("(U p T)"));
        let case = tmp("heat");
        write_fields(&case, &sphere_info(), &s, &patches()).unwrap();
        assert!(case.join("0/T").exists());
    }

    #[test]
    fn angled_flow_changes_inlet_velocity() {
        let s = ExternalSettings { aoa_deg: 90.0, speed: 10.0, ..Default::default() };
        assert!(field_u(&s, &["inlet".to_string()]).contains("uniform (0 0 10)"));
    }

    #[test]
    fn stl_files_are_copied_and_scaled_to_metres() {
        let dir = tmp("scale");
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("mm.stl");
        write_ascii_stl(&src, "x", &sphere_triangles(500.0, [0.0; 3], 12, 24)).unwrap(); // 1000 mm
        let s = ExternalSettings { stl_scale: 0.001, ..Default::default() };
        let info = crate::stl::read_info_scaled(&src, 0.001).unwrap();
        let case = dir.join("case");
        write_case_files(&case, &[src.clone(), src.clone()], &info, &s).unwrap();
        let written = read_info(&case.join("constant/triSurface/body1.stl")).unwrap();
        assert!((written.max_extent() - 1.0).abs() < 1e-6);
        for f in ["system/snappyHexMeshDict", "system/blockMeshDict", "system/fvSchemes", "system/fvSolution",
                  "system/decomposeParDict", "system/surfaceFeaturesDict", "constant/momentumTransport"] {
            assert!(case.join(f).exists(), "missing {f}");
        }
        assert!(read(&case, "system/snappyHexMeshDict").contains("body1.stl"));
    }

    #[test]
    fn numerical_scheme_choices_reach_the_dictionaries() {
        let up = ExternalSettings { conv_u: Conv::Upwind, conv_turb: Conv::LimitedLinear, relax: 0.7, residual_target: 1e-5, ..Default::default() };
        let a = fv_schemes(&up);
        assert!(a.contains("div(phi,U) bounded Gauss upwind;") && a.contains("div(phi,omega) bounded Gauss limitedLinear 1;"));
        let lv = fv_schemes(&ExternalSettings { conv_u: Conv::LimitedLinear, ..Default::default() });
        assert!(lv.contains("limitedLinearV 1"));
        let b = fv_solution(&up);
        assert!(b.contains("U 0.7;") && b.contains("p 0.00001;"), "got {b}");
        assert!(fv_schemes(&ExternalSettings::default()).contains("linearUpwind grad(U)"));
    }

    #[test]
    fn flux_monitors_are_written_only_when_asked() {
        let on = control_dict(&ExternalSettings { flux_monitors: true, ..Default::default() }, None);
        assert!(on.contains("inletFlux") && on.contains("outletP") && on.contains("operation areaAverage;"));
        assert!(!control_dict(&ExternalSettings::default(), None).contains("surfaceFieldValue"));
        let t = "# Region type : patch inlet\n# Time sum(phi)\n1 -0.5\n2 -0.6\n";
        assert_eq!(parse_monitor(t).unwrap(), vec![(1.0, -0.5), (2.0, -0.6)]);
        assert!(parse_monitor("# only comments").is_err());
    }

    #[test]
    fn body_placement_is_written_into_the_stl_files() {
        let dir = tmp("placement");
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("a.stl");
        write_ascii_stl(&src, "x", &sphere_triangles(0.5, [0.0; 3], 12, 24)).unwrap();
        let s = ExternalSettings {
            body_xf: vec![BodyXf { translate: [5.0, 0.0, 0.0], rotate_deg: [0.0; 3] }],
            ..Default::default()
        };
        let info = sphere_info();
        write_case_files(&dir.join("case"), &[src], &info, &s).unwrap();
        let moved = read_info(&dir.join("case/constant/triSurface/body0.stl")).unwrap();
        assert!((moved.center()[0] - 5.0).abs() < 1e-6);
    }

    #[test]
    fn presets_are_sensible() {
        let car = ExternalSettings::preset_car();
        assert!(car.ground_plane && car.ground == GroundMode::Moving && car.edge_level > 0);
        assert!(ExternalSettings::preset_wing().aoa_deg > 0.0);
    }

    #[test]
    fn parses_checkmesh_output() {
        let log = "Mesh stats\n    points:           1000\n    cells:            12345678\nChecking geometry...\n    Mesh non-orthogonality Max: 52.3 average: 6.1\n    Max skewness = 0.84 OK.\nMesh OK.\nEnd\n";
        let lines: Vec<String> = log.lines().map(String::from).collect();
        let r = parse_mesh_report(&lines).unwrap();
        assert_eq!(r.cells, Some(12_345_678));
        assert_eq!(r.max_non_orth, Some(52.3));
        assert_eq!(r.max_skew, Some(0.84));
        assert_eq!(r.ok, Some(true));
        let bad: Vec<String> = "Mesh stats\n cells: 5\nFailed 2 mesh checks.".lines().map(String::from).collect();
        assert_eq!(parse_mesh_report(&bad).unwrap().ok, Some(false));
    }

    #[test]
    fn commands_switch_between_serial_and_parallel() {
        let serial = ExternalSettings { cores: 1, ..Default::default() };
        let par = ExternalSettings { cores: 6, ..Default::default() };
        assert!(!mesh_cmds(&serial).contains("mpirun") && mesh_cmds(&par).contains("-np 6"));
        assert!(solve_cmds(&serial).starts_with("simpleFoam &&") && solve_cmds(&serial).contains("foamToVTK"));
        assert!(solve_cmds(&par).contains("simpleFoam -parallel") && solve_cmds(&par).contains("foamToVTK"));
    }

    #[test]
    fn reads_coefficients_by_column_name() {
        let t = "# Force coefficients\n# Time        Cm      Cd      Cl      Cl(f)   Cl(r)\n1  0.1  0.50  0.02  0.01  0.01\n2  0.1  0.40  0.03  0.01  0.02\n";
        let c = parse_coefficients(t).unwrap();
        assert_eq!(c.iter, vec![1.0, 2.0]);
        assert_eq!(c.last(), Some((0.40, 0.03)));
        assert!((c.mean_last(10).unwrap().0 - 0.45).abs() < 1e-12);
        assert!(parse_coefficients("1 2 3").is_err());
        assert!(coeffs_csv(&c).starts_with("iteration_or_time,Cd,Cl\n1,0.5,0.02"));
    }

    #[test]
    fn project_round_trip_and_old_files_still_load() {
        let dir = tmp("project");
        let p = Project {
            stl_paths: vec!["/tmp/a.stl".into(), "/tmp/b.stl".into()],
            case_dir: "case".into(),
            settings: ExternalSettings { speed: 33.0, layers: 2, turbulence: Turb::KEpsilon, transient: true, ..Default::default() },
            ..Default::default()
        };
        save_project(&dir, &p).unwrap();
        let back = load_project(&dir).unwrap();
        assert_eq!(back.settings.speed, 33.0);
        assert_eq!(back.settings.turbulence, Turb::KEpsilon);
        assert!(back.settings.transient);
        assert_eq!(back.paths().len(), 2);
        // a project file from an older version (one STL, fewer settings) must still load
        std::fs::remove_file(dir.join("openelio.json")).unwrap(); // only the old file name remains
        std::fs::write(dir.join("yourcfd.json"), "{\"stl_path\":\"x.stl\",\"settings\":{\"speed\":5.0}}").unwrap();
        let old = load_project(&dir).unwrap();
        assert_eq!(old.settings.speed, 5.0);
        assert_eq!(old.settings.turbulence, Turb::KOmegaSST);
        assert_eq!(old.paths(), vec!["x.stl".to_string()]);
    }

    #[test]
    fn report_mentions_the_key_numbers() {
        let info = sphere_info();
        let m = MeshReport { cells: Some(123456), max_non_orth: Some(40.0), max_skew: Some(0.7), ok: Some(true) };
        let c = Coeffs { iter: vec![1.0, 2.0], cd: vec![0.3, 0.3], cl: vec![0.0, 0.0] };
        let s = ExternalSettings { turbulence: Turb::SpalartAllmaras, ground_plane: true, heat: true, ..Default::default() };
        let r = build_report(&info, 2, &s, Some(&m), Some(&c));
        assert!(r.contains("123456") && r.contains("Cd = 0.3000") && r.contains("Reynolds"));
        assert!(r.contains("Spalart-Allmaras") && r.contains("Ground plane") && r.contains("2 body file(s)"));
    }
}
