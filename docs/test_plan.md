# Test plan

Work through this in order. Stop at the first failure, copy the last 30 lines of the Log panel,
and fix that before moving on. Tick the boxes and keep this file in the repo as evidence.

Every feature below ran only through unit tests that check the generated files, **not through OpenFOAM**,
until you tick it here.

## A. Basic flow (sphere)
- [ ] A1. Setup: *Create example sphere*, defaults, **Generate mesh**: "Mesh OK" and a cell count appears.
- [ ] A2. **Run solver** (steady, k-omega SST): residuals fall, run finishes.
- [ ] A3. Results tab opens by itself. Cd and Cl are shown and the plot moves during the run.
- [ ] A4. Slice viewer shows the flow. Change plane (x/y/z), colour field, zoom, hover values.
- [ ] A5. Export report, slice CSV, Cd/Cl CSV: files appear in the case folder.
- [ ] A6. Save project, restart the app, Load project: all settings come back.

## B. Geometry
- [ ] B1. Add a second STL (a copy of the sphere moved sideways). Two bodies mesh and run.
- [ ] B2. An STL with a hole is blocked with a red message.
- [ ] B3. An STL in millimetres: pick "mm" and the size shown becomes correct.

## C. Mesh options (each on the sphere)
- [ ] C1. Sharp-edge refinement = 3 (needs `surfaceFeatures`): mesh finishes. *Better test: a box STL.*
- [ ] C2. Ground plane + each ground mode (slip / stationary / moving): mesh and solver run.
- [ ] C3. Boundary layers = 3: mesh finishes (if not, report the log: it is experimental).
- [ ] C4. Refinement up one level: the real cell count is about 3 to 4 times the previous one.

## D. Solver options
- [ ] D1. k-epsilon runs. D2. Spalart-Allmaras runs. D3. Laminar runs (use a low speed, e.g. 0.1 m/s).
- [ ] D4. Transient (end time 0.5 s): residuals, time steps adapt, results load.
- [ ] D5. Angle of attack 5 deg: lift (Cl) becomes non-zero.
- [ ] D6. Force coefficients switched off: solver still runs, no Cd card.
- [ ] D7. Temperature on: T appears as a colour option in the slice viewer, hot near the body.

## E. Validation (see docs/validation.md)
- [ ] E1. Ghia cavity Re = 100 at 32, 64, 128 cells; fill the table.
- [ ] E2. Sphere Cd at two or three Reynolds numbers; fill the table with a cited reference.
- [ ] E3. Same case, three mesh levels: Cd changes by less than a few percent between the finest two.

## Where failures are most likely (check these first)
1. `foamToVTK` options, so no slice appears (the ParaView button still works).
2. The `forceCoeffs` and `scalarTransport` function objects: untick the matching checkbox to isolate them.
3. `surfaceFeatures` (sharp edges) and boundary layers.
4. Transient settings on a very coarse mesh (lower the Courant number).

## F. New in 0.6 (each needs a real run)
- [ ] F1. Geometry: drop two STLs, move one with the placement fields, the 3D view and checks update.
- [ ] F2. Geometry: STEP file with Gmsh installed converts and shows up (check the units: mm).
- [ ] F3. Physics: choose Water 20 °C, speed 1 m/s; the validator shows no errors; run mesh and solver.
- [ ] F4. Solver: Pause freezes the output and CPU use; Resume continues; Stop ends the run.
- [ ] F5. Solver: after a run, the History table shows it; "Use settings" restores its settings.
- [ ] F6. Solver: the CPU/RAM plots move during the run.
- [ ] F7. Visualization: arrows, streamlines, mesh edges, line probe (click two points), screenshot PNG appears in the case folder.
- [ ] F8. Analysis: planes A and B give flow rate, pressure difference, uniformity; Cd/Cl in newtons.
- [ ] F9. Analysis: with the flux monitors ticked, the mass imbalance is small (below 1 %).
- [ ] F10. Studies: sweep inlet speed (5, 10, 20): the table fills, the plot shows Cd against speed.
- [ ] F11. Studies: mesh independence (-1, 0, 1): a grid convergence index appears (needs RAM for the finest level).
- [ ] F12. Studies: surrogate predicts, "Verify with CFD" adds a run.
- [ ] F13. Elio: "Create a simulation using water with an inlet velocity of 1 m/s" gives a proposal; Apply, then Undo.
- [ ] F14. Elio: break something on purpose (cores above what MPI allows, or a wrong keyword) and read the diagnosis.
