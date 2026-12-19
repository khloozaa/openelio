//! Writes an OpenFOAM case folder (text "dictionary" files) from Rust.
use std::{fs, io, path::Path};

pub fn header(class: &str, object: &str) -> String {
    format!("FoamFile\n{{\n    version 2.0;\n    format ascii;\n    class {class};\n    object {object};\n}}\n\n")
}

pub fn write(case: &Path, rel: &str, class: &str, body: &str) -> io::Result<()> {
    let path = case.join(rel);
    fs::create_dir_all(path.parent().unwrap())?;
    let object = path.file_name().unwrap().to_string_lossy().to_string();
    fs::write(&path, format!("{}{}", header(class, &object), body))
}

const BLOCKMESH: &str = r#"convertToMeters 0.1;
vertices ( (0 0 0) (1 0 0) (1 1 0) (0 1 0) (0 0 0.1) (1 0 0.1) (1 1 0.1) (0 1 0.1) );
blocks ( hex (0 1 2 3 4 5 6 7) (20 20 1) simpleGrading (1 1 1) );
edges ();
boundary
(
    movingWall   { type wall;  faces ( (3 7 6 2) ); }
    fixedWalls   { type wall;  faces ( (0 4 7 3) (2 6 5 1) (1 5 4 0) ); }
    frontAndBack { type empty; faces ( (0 3 2 1) (4 5 6 7) ); }
);
"#;

const FVSCHEMES: &str = r#"ddtSchemes { default Euler; }
gradSchemes { default Gauss linear; }
divSchemes { default none; div(phi,U) Gauss linear; }
laplacianSchemes { default Gauss linear orthogonal; }
interpolationSchemes { default linear; }
snGradSchemes { default orthogonal; }
"#;

const FVSOLUTION: &str = r#"solvers
{
    p      { solver PCG; preconditioner DIC; tolerance 1e-06; relTol 0.05; }
    pFinal { $p; relTol 0; }
    U      { solver smoothSolver; smoother symGaussSeidel; tolerance 1e-05; relTol 0; }
}
PISO { nCorrectors 2; nNonOrthogonalCorrectors 0; pRefCell 0; pRefValue 0; }
"#;

const U_FIELD: &str = r#"dimensions [0 1 -1 0 0 0 0];
internalField uniform (0 0 0);
boundaryField
{
    movingWall   { type fixedValue; value uniform (1 0 0); }
    fixedWalls   { type noSlip; }
    frontAndBack { type empty; }
}
"#;

const P_FIELD: &str = r#"dimensions [0 2 -2 0 0 0 0];
internalField uniform 0;
boundaryField
{
    movingWall   { type zeroGradient; }
    fixedWalls   { type zeroGradient; }
    frontAndBack { type empty; }
}
"#;

/// The settings the GUI lets the user change.
#[derive(Clone, Debug)]
pub struct CavitySettings {
    pub end_time: f64,
    pub delta_t: f64,
    pub viscosity: f64,
    pub lid_speed: f64,
    pub cells: u32, // cells per side
}

impl Default for CavitySettings {
    fn default() -> Self {
        Self { end_time: 0.5, delta_t: 0.005, viscosity: 0.01, lid_speed: 1.0, cells: 20 }
    }
}

pub fn write_cavity(case: &Path, s: &CavitySettings) -> io::Result<()> {
    let control = format!(
        "application icoFoam;\nstartFrom startTime;\nstartTime 0;\nstopAt endTime;\nendTime {};\n\
         deltaT {};\nwriteControl timeStep;\nwriteInterval {};\nwriteFormat ascii;\n\
         timeFormat general;\nrunTimeModifiable true;\n",
        s.end_time,
        s.delta_t,
        ((s.end_time / s.delta_t) / 10.0).round().max(1.0) // about 10 result folders per run
    );
    let mesh = BLOCKMESH.replace("(20 20 1)", &format!("({} {} 1)", s.cells, s.cells));
    let transport = format!("nu [0 2 -1 0 0 0 0] {};\n", s.viscosity);
    let u = U_FIELD.replace("uniform (1 0 0)", &format!("uniform ({} 0 0)", s.lid_speed));

    write(case, "system/controlDict", "dictionary", &control)?;
    write(case, "system/blockMeshDict", "dictionary", &mesh)?;
    write(case, "system/fvSchemes", "dictionary", FVSCHEMES)?;
    write(case, "system/fvSolution", "dictionary", FVSOLUTION)?;
    write(case, "constant/transportProperties", "dictionary", &transport)?;
    write(case, "0/U", "volVectorField", &u)?;
    write(case, "0/p", "volScalarField", P_FIELD)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reach_the_files() {
        let dir = std::env::temp_dir().join("yourcfd_dict_test");
        let s = CavitySettings { cells: 40, viscosity: 0.005, ..Default::default() };
        write_cavity(&dir, &s).unwrap();
        let mesh = std::fs::read_to_string(dir.join("system/blockMeshDict")).unwrap();
        let nu = std::fs::read_to_string(dir.join("constant/transportProperties")).unwrap();
        assert!(mesh.contains("(40 40 1)"));
        assert!(nu.contains("0.005"));
    }
}
