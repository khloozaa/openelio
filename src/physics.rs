//! Physics Studio: fluid presets and a validator that refuses broken or doubtful configurations
//! before any time is wasted on a run.
use crate::external::{domain, estimate_cells, estimate_mesh_ram_gb, Conv, ExternalSettings, GroundMode, Turb};
use crate::stl::StlInfo;

/// Typical properties at 1 atm (check them for your temperature before relying on results).
pub struct Fluid {
    pub name: &'static str,
    pub rho: f64, // kg/m3
    pub nu: f64,  // m2/s
}

pub const FLUIDS: [Fluid; 4] = [
    Fluid { name: "Air 20 °C", rho: 1.204, nu: 1.516e-5 },
    Fluid { name: "Air 40 °C", rho: 1.127, nu: 1.697e-5 },
    Fluid { name: "Water 20 °C", rho: 998.2, nu: 1.004e-6 },
    Fluid { name: "Water 60 °C", rho: 983.2, nu: 4.75e-7 },
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level {
    Error,
    Warning,
    Info,
}

#[derive(Clone, Debug)]
pub struct Issue {
    pub level: Level,
    pub msg: String,
}

pub struct Ctx<'a> {
    pub info: Option<&'a StlInfo>,
    pub bodies: usize,
    pub mesh_ok: bool,
    pub for_solve: bool,
    pub avail_ram_gb: Option<f64>,
}

pub fn has_errors(issues: &[Issue]) -> bool {
    issues.iter().any(|i| i.level == Level::Error)
}

fn add(v: &mut Vec<Issue>, level: Level, msg: impl Into<String>) {
    v.push(Issue { level, msg: msg.into() });
}

pub fn validate(s: &ExternalSettings, ctx: &Ctx) -> Vec<Issue> {
    let mut v = Vec::new();
    use Level::*;

    if s.speed <= 0.0 || s.nu <= 0.0 || s.rho <= 0.0 {
        add(&mut v, Error, "Speed, viscosity and density must all be positive.");
    }
    if s.relax < 0.3 {
        add(&mut v, Info, "Under-relaxation below 0.3 makes convergence very slow.");
    }
    if s.relax > 0.95 {
        add(&mut v, Warning, "Under-relaxation above 0.95 often diverges. Use 0.7 to 0.9.");
    }
    if s.residual_target > 1e-2 {
        add(&mut v, Warning, "A residual target above 1e-2 stops the run long before it converges.");
    }
    if s.conv_u == Conv::Upwind {
        add(&mut v, Info, "First-order upwind for velocity is robust but smears the flow. Use linear-upwind for final results.");
    }
    if s.heat {
        add(&mut v, Info, "Temperature is a passive scalar: constant properties, no buoyancy, no effect on the flow. Gravity is not modelled.");
    }
    if s.transient && s.max_co > 1.0 {
        add(&mut v, Warning, "A maximum Courant number above 1 is unstable with this PISO-type setup.");
    }
    if s.ground_plane && s.ground_gap <= 0.0 {
        add(&mut v, Error, "The ground plane needs a gap above zero so the mesher can fill the space under the body.");
    } else if s.ground_plane && s.ground_gap < 0.005 {
        add(&mut v, Warning, "A very small ground gap needs very fine cells under the body.");
    }
    if s.ground_plane && s.ground == GroundMode::Moving && s.aoa_deg.abs() > 0.0 {
        add(&mut v, Info, "The moving road follows the inlet direction, including the angle of attack.");
    }
    if s.aoa_deg.abs() > 10.0 {
        add(&mut v, Warning, "Large angles of attack in a box aligned with x: enlarge the side and top distances.");
    }
    if s.layers > 0 {
        add(&mut v, Info, "With boundary layers, keep the first-cell y+ between 30 and 300 when using wall functions.");
    } else if s.turbulence != Turb::Laminar {
        add(&mut v, Info, "No boundary layers: the first cell height comes from the surface refinement. Check y+ before trusting wall quantities.");
    }

    let Some(info) = ctx.info else {
        add(&mut v, Error, "Add at least one STL body.");
        return v;
    };
    if info.open_edges > 0 {
        add(&mut v, Error, format!("The geometry is not watertight ({} open edges).", info.open_edges));
    }
    if info.nonmanifold_edges > 0 {
        add(&mut v, Warning, format!("{} edges are shared by more than two triangles; meshing may fail.", info.nonmanifold_edges));
    }
    let l = info.max_extent();
    if l > 200.0 {
        add(&mut v, Warning, format!("The geometry is {l:.0} m long. Is the STL in millimetres?"));
    } else if l < 0.005 {
        add(&mut v, Warning, format!("The geometry is only {l:.4} m long. Check the STL units."));
    }

    let re = s.speed * l / s.nu;
    if s.turbulence == Turb::Laminar && re > 5.0e3 {
        add(&mut v, Warning, format!("Laminar model at Re = {re:.1e}: real flow is turbulent here. Choose a turbulence model."));
    }
    if s.turbulence != Turb::Laminar && re < 2.0e3 {
        add(&mut v, Warning, format!("Turbulence model at Re = {re:.0}: the flow is probably laminar. Consider the laminar option."));
    }

    let d = domain(info, s);
    let blockage = info.proj_area[0] / ((d.max[1] - d.min[1]) * (d.max[2] - d.min[2])).max(1e-12);
    if blockage > 0.05 {
        add(&mut v, Warning, format!("Blockage is {:.1} %: the box walls will affect the flow. Enlarge the side and top distances (target below 5 %).", blockage * 100.0));
    }

    let est = estimate_cells(info, s);
    let ram = estimate_mesh_ram_gb(est);
    if let Some(a) = ctx.avail_ram_gb {
        if ram > a * 1.2 {
            add(&mut v, Error, format!("Meshing needs about {ram:.1} GB but only {a:.1} GB is free. Reduce the refinement."));
        } else if ram > a * 0.8 {
            add(&mut v, Warning, format!("Meshing needs about {ram:.1} GB and {a:.1} GB is free: the machine may start swapping."));
        }
    }
    if s.cores > 1 && est < 2.0e5 {
        add(&mut v, Info, "Small mesh: parallel overhead may make 1 core as fast as several.");
    }
    if s.transient {
        let flow_through = l / s.speed;
        if s.end_time < 5.0 * flow_through {
            add(&mut v, Warning, format!("Simulated time {} s is under 5 flow-through times ({:.3} s). The flow may not be developed.", s.end_time, 5.0 * flow_through));
        }
    }
    if ctx.for_solve && !ctx.mesh_ok {
        add(&mut v, Error, "No valid mesh yet. Generate the mesh first.");
    }
    let _ = ctx.bodies;
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stl::{info_from_triangles, sphere_triangles};

    fn info() -> StlInfo {
        info_from_triangles(&sphere_triangles(0.5, [0.0; 3], 24, 48)).unwrap()
    }
    fn ctx(i: Option<&StlInfo>) -> Ctx<'_> {
        Ctx { info: i, bodies: 1, mesh_ok: true, for_solve: false, avail_ram_gb: Some(16.0) }
    }
    fn has(v: &[Issue], level: Level, text: &str) -> bool {
        v.iter().any(|i| i.level == level && i.msg.contains(text))
    }

    #[test]
    fn default_sphere_setup_has_no_errors() {
        let i = info();
        let v = validate(&ExternalSettings::default(), &ctx(Some(&i)));
        assert!(!has_errors(&v), "{v:?}");
    }

    #[test]
    fn missing_or_broken_geometry_is_an_error() {
        assert!(has(&validate(&ExternalSettings::default(), &ctx(None)), Level::Error, "Add at least one STL"));
        let mut i = info();
        i.open_edges = 4;
        assert!(has(&validate(&ExternalSettings::default(), &ctx(Some(&i))), Level::Error, "watertight"));
    }

    #[test]
    fn flow_regime_is_checked_against_the_model() {
        let i = info();
        let lam = ExternalSettings { turbulence: Turb::Laminar, speed: 10.0, ..Default::default() };
        assert!(has(&validate(&lam, &ctx(Some(&i))), Level::Warning, "Laminar model"));
        let slow = ExternalSettings { speed: 0.001, ..Default::default() };
        assert!(has(&validate(&slow, &ctx(Some(&i))), Level::Warning, "probably laminar"));
    }

    #[test]
    fn blockage_and_ram_are_checked() {
        let i = info();
        let tight = ExternalSettings { side: 1.0, ..Default::default() };
        assert!(has(&validate(&tight, &ctx(Some(&i))), Level::Warning, "Blockage"));
        let huge = ExternalSettings { surf_max: 9, region_level: 9, ..Default::default() };
        assert!(has(&validate(&huge, &ctx(Some(&i))), Level::Error, "GB"));
        assert!(!has_errors(&validate(&ExternalSettings::default(), &ctx(Some(&i)))));
    }

    #[test]
    fn solving_needs_a_mesh() {
        let i = info();
        let mut c = ctx(Some(&i));
        c.for_solve = true;
        c.mesh_ok = false;
        assert!(has(&validate(&ExternalSettings::default(), &c), Level::Error, "Generate the mesh"));
        c.mesh_ok = true;
        assert!(!has_errors(&validate(&ExternalSettings::default(), &c)));
    }

    #[test]
    fn numerics_and_transient_sanity() {
        let i = info();
        let bad = ExternalSettings { relax: 0.99, residual_target: 0.1, transient: true, max_co: 2.0, end_time: 0.001, ..Default::default() };
        let v = validate(&bad, &ctx(Some(&i)));
        assert!(has(&v, Level::Warning, "0.95") && has(&v, Level::Warning, "residual target"));
        assert!(has(&v, Level::Warning, "Courant") && has(&v, Level::Warning, "flow-through"));
        let g = ExternalSettings { ground_plane: true, ground_gap: 0.0, ..Default::default() };
        assert!(has(&validate(&g, &ctx(Some(&i))), Level::Error, "ground plane"));
        let neg = ExternalSettings { nu: 0.0, ..Default::default() };
        assert!(has_errors(&validate(&neg, &ctx(Some(&i)))));
    }

    #[test]
    fn fluid_table_is_consistent() {
        for f in FLUIDS.iter() {
            assert!(f.rho > 0.5 && f.nu > 1e-7 && f.nu < 1e-4, "{}", f.name);
        }
        let water = &FLUIDS[2];
        assert!(water.rho > 900.0 && water.nu < 2e-6, "water is dense and thin");
    }
}
