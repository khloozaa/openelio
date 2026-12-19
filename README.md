# OpenElio

An engineering workbench for OpenFOAM, written in Rust. Load a geometry, mesh it in parallel,
configure the physics, run and monitor the solver, look at the flow, calculate engineering numbers,
and keep every run reproducible: without a terminal.

> Early version (0.6). Read `docs/FEATURES.md` for the exact status of every feature
> and `docs/validation.md` before relying on any number.

## Screenshots

| Geometry | Visualization |
|---|---|
| ![Geometry studio with a 3D view](docs/screenshots/geometry.png) | ![Slice with arrows and streamlines](docs/screenshots/visualization.png) |

| Analysis                                          | Elio AI                                                    |
| ------------------------------------------------- | ---------------------------------------------------------- |
| ![Analysis studio](docs/screenshots/analysis.png) | ![Elio proposing setup changes](docs/screenshots/elio.png) |

*The flow field in the Visualization and Analysis pictures is a synthetic potential-flow field made to test
the viewer. It is not an OpenFOAM result.*

## The studios

| Studio | What it does |
|---|---|
| Geometry | Import STL / STEP, several bodies, units, move and rotate, cleanup, closed-surface checks, 3D viewer |
| Mesh | snappyHexMesh in parallel, refinement, sharp edges, ground plane, checkMesh report, mesh advisor, mesh comparison |
| Physics | Fluids, turbulence models, steady or transient, temperature, boundary summary, configuration validator |
| Solver | Schemes, relaxation, convergence target, pause / resume / stop, live residuals, CPU and RAM, run history |
| Visualization | Slices, contours, arrows, streamlines, line graphs, mesh edges, screenshots, CSV export |
| Analysis | Cd and Cl in newtons, plane flow rate, pressure drop, uniformity, pumping power, cost, mesh sensitivity (GCI) |
| Studies | Parameter sweeps, mesh independence, best design, polynomial surrogate with CFD verification |
| Elio AI | Local rule-based assistant: reviewable setup proposals, explanations, diagnosis, convergence and mesh advice, methodology text |

Plus a small cavity demo with a Ghia et al. (1982) benchmark comparison.

## Requirements (Ubuntu)

- OpenFOAM ESI (tested layout: `/usr/lib/openfoam/openfoam2606`), including `mpirun` and `foamToVTK`
- Rust: `sudo apt install rustup && rustup default stable`
- `sudo apt install build-essential pkg-config libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev libvulkan-dev mesa-utils`
- Optional: `gmsh` (STEP import), `paraview` (3D, animation, isosurfaces)

## Run

```bash
cargo run --release              # the app
cargo run --release --bin cli    # cavity case in the terminal
cargo test                       # unit tests
```

Quick start: Geometry tab, **Create example sphere**, Mesh tab, **Generate mesh**, Solver tab, **Run solver**.
The Visualization tab opens when the solver finishes.

## Layout

```
src/main.rs            app core: jobs, run history, studies engine, navigation
src/ui_*.rs            one file per studio (geometry, mesh, physics, solver, viz, analysis, studies, elio, cavity)
src/viewer3d.rs        software 3D viewer      src/slice_view.rs   slice viewer      src/theme.rs   look and feel
src/external.rs        case generator: mesh, schemes, solvers, boundary conditions, function objects, project, report
src/geometry.rs        placement, cleanup, STEP via Gmsh, viewer maths
src/physics.rs         fluids and the configuration validator
src/analysis.rs        forces, plane statistics, GCI, convergence quality, surrogate
src/flowviz.rs         cell lookup, streamlines, line sampling
src/elio.rs            the assistant rules
src/study.rs           parameter studies         src/history.rs   run records       src/monitor.rs   CPU / RAM
src/stl.rs, vtk.rs, results.rs, residuals.rs, runner.rs, image_export.rs, dicts.rs, validation.rs
docs/                  FEATURES.md, test_plan.md, validation.md, decisions.md
```

## Known limits

- Generated dictionaries target OpenFOAM ESI v2606 and have not been run against it by the developer yet.
- STL bodies must be closed; flow is along +x (angle of attack in the x-z plane); steady or transient RANS only.
- Temperature is a passive scalar. No compressible, multiphase, rotating or buoyant flow.
- Elio is rule-based, not a language model.
- Validation is not finished: see `docs/validation.md`.

## License

MIT, see `LICENSE`. OpenFOAM is GPL and is only started as a separate program.
