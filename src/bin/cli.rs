//! Command-line version: `cargo run --bin cli [case_folder]`
use std::path::PathBuf;
use openelio::{dicts, residuals::ResidualParser, runner::{self, Control}};

fn main() {
    let case = PathBuf::from(std::env::args().nth(1).unwrap_or("cavity_case".into()));
    dicts::write_cavity(&case, &dicts::CavitySettings::default()).expect("could not write case files");
    println!("Case written to {}", case.display());

    let bashrc = runner::find_bashrc().expect("OpenFOAM bashrc not found in /usr/lib/openfoam");
    let mut parser = ResidualParser::new();
    let ctl = Control::new();

    let outcome = runner::run(&case, &bashrc, "blockMesh && icoFoam", &ctl, |line| {
        if let Some(r) = parser.parse(line) {
            println!("t={:<8} {:<3} initial residual = {:e}", r.time, r.field, r.initial);
        }
    })
    .expect("failed to start OpenFOAM");
    println!("{outcome:?}");
}
