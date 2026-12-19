# Changelog

## 0.6.1
Found by running the app on a virtual display and clicking through every screen:
- Fixed missing glyphs (a remove button and arrows showed as empty boxes)
- Fixed a stale status message after loading a body, and a disabled "Run solver" button that still looked active
- Empty residual plots now show a message instead of meaningless axes
- Inlet/outlet monitors are now loaded whenever their files exist
- The previous session is restored on start (settings, bodies, mesh result, run history, force coefficients)
- "Load flow field" and the Analysis tab can reload results from the case folder
- Studies: runs that never ran are marked "skipped" instead of "queued"
- Elio recognises a missing OpenFOAM installation; error messages are now kept in the log and history
- Wording: "1 body", read-only copyable methodology text, lower-case scheme names

## 0.6.0 (OpenElio)
- New structure: Geometry, Mesh, Physics, Solver, Visualization, Analysis, Studies and Elio AI studios
- Geometry: 3D viewer, move/rotate bodies, degenerate-triangle cleanup, STEP import through Gmsh
- Physics: fluid presets, configuration validator that blocks broken setups
- Solver: pause/resume, CPU and RAM monitor, run history with reproducible run folders, scheme and relaxation controls
- Visualization: vector arrows, streamlines, line probe graphs, PNG screenshots
- Analysis: forces in newtons, plane flow rate, pressure drop, uniformity, pumping power, cost, grid convergence index
- Studies: parametric sweeps, mesh independence, best design, polynomial surrogate with CFD verification
- Elio AI: local rule-based assistant (explain, diagnose, convergence, mesh advice, methodology, reviewable setup proposals with undo)
- Project file renamed openelio.json (old yourcfd.json is still read)

## 0.5.0
- Several STL bodies in one case, unit conversion (m, mm, cm, inch)
- Turbulence models: k-omega SST, k-epsilon, Spalart-Allmaras, laminar
- Transient runs (pimpleFoam, adjustable time step)
- Ground plane with free-slip, stationary or moving road
- Sharp-edge refinement (surfaceFeatures), presets for car and wing
- Passive temperature field (forced convection) and temperature in the slice viewer
- Slice viewer: mesh cell edges, CSV export; Cd/Cl history CSV export

## 0.4.0
- STL checks: closed-surface test, units warning, frontal area
- Force coefficients (Cd, Cl) with live plot, angle of attack
- In-app 3D slice viewer (reads the foamToVTK export)
- Optional boundary layers (experimental)
- Project save/load (`yourcfd.json`) and Markdown report export
- Ghia et al. (1982) cavity comparison with RMS error
- New dark UI, step bar, run timers

## 0.3.0
- External flow workflow: STL, snappyHexMesh (parallel), checkMesh report, simpleFoam k-omega SST

## 0.2.0
- In-app cavity results viewer

## 0.1.0
- Cavity case writer, runner, live residual plot
