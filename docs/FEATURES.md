# OpenElio feature status

Status words, used strictly:
- **Done**: implemented, and its logic is covered by unit tests.
- **Partial**: works for a limited case, or depends on something you must install; limits are stated.
- **Not built**: does not exist yet.

**Nothing here has been validated against real OpenFOAM runs yet.** "Done" means the code exists and its
logic is tested (file generation, parsing, maths). See `docs/test_plan.md` and `docs/validation.md`.

## Geometry Studio
| Feature | Status | Notes |
|---|---|---|
| STL import | Done | ASCII and binary, several bodies, drag and drop |
| STEP import | Partial | Through Gmsh (`sudo apt install gmsh`), not tested with real CAD |
| Geometry viewer | Done | Software renderer: rotate, pan, zoom, wireframe; shows up to 60,000 triangles |
| Surface selection (faces, boundaries) | Not built | |
| Region management (fluid / solid) | Not built | |
| Geometry checks | Done | Closed surface, non-manifold edges, units, bounding box; no self-intersection test |
| Scale and transform | Done | Units, move, rotate, stand on ground |
| Geometry cleanup | Partial | Removes degenerate triangles; cannot fill holes |
| FreeCAD integration | Not built | |

## Mesh Studio
| Feature | Status | Notes |
|---|---|---|
| blockMesh configuration | Done | Box size, cubic cells |
| snappyHexMesh configuration | Done | Parallel, several bodies |
| Surface and region refinement | Done | Surface levels, distance shell, sharp edges |
| Boundary layers | Partial | Experimental |
| Mesh preview | Partial | Cell edges in the slice view after solving; no preview before the solver |
| Mesh statistics and checkMesh | Done | Cells, non-orthogonality, skewness, verdict |
| 3D mesh-quality inspector | Not built | |
| Mesh comparison | Done | Table of all meshes of the case |
| Mesh independence study | Done | Three levels, grid convergence index |

## Physics Studio
| Feature | Status | Notes |
|---|---|---|
| Fluid properties | Done | Presets, density, viscosity |
| Incompressible flow | Done | |
| Compressible flow | Not built | |
| Laminar and turbulence models | Done | Laminar, k-epsilon, k-omega SST, Spalart-Allmaras |
| Heat transfer | Partial | Passive temperature (forced convection); no buoyancy, no conjugate |
| Energy equation | Not built | |
| Boundary conditions | Partial | Fixed set; ground plane options; no per-surface picker |
| Initial conditions | Partial | Uniform free-stream only |
| Gravity, rotating frames, multiphase | Not built | |
| Validation of broken setups | Done | Rule-based; blocks runs on errors |

## Solver Studio
| Feature | Status | Notes |
|---|---|---|
| Solver selection | Partial | simpleFoam (steady) and pimpleFoam (transient) |
| Numerical schemes | Partial | Convection schemes for velocity and turbulence |
| Time-step controls | Done | Adjustable step, max Courant number |
| Convergence criteria, relaxation | Done | |
| Parallel execution | Done | MPI via mpirun |
| Live residuals and log | Done | |
| Pause, resume, stop | Done | Pause/resume freeze the whole process group; no restart-from-stopped |
| CPU and RAM monitoring | Done | |
| Simulation history | Done | Per run: settings, commands, log, dictionaries, OpenFOAM version, timings |
| Automatic error detection | Done | Rule-based list of known problems |
| Reproducible runs | Done | `runs/<id>/` folder; "Use settings" repeats a run |

## Visualization Studio
| Feature | Status | Notes |
|---|---|---|
| Velocity, pressure, temperature contours | Partial | Slices through the 3D field, not 3D volume rendering |
| Streamlines | Partial | In-plane, computed on the slice |
| Vector fields | Done | In the slice plane |
| Cutting planes and slices | Done | Any axis and position |
| Isosurfaces, particle tracing | Not built | Use ParaView |
| Time-dependent animation | Not built | Only the last time is loaded |
| Side-by-side comparison | Not built | |
| Graphs along a line | Done | Click two points on a slice |
| Screenshots | Done | PNG at screen resolution; not higher |
| Video export | Not built | |
| ParaView / VTK | Partial | OpenElio reads the VTK export itself and can open ParaView |

## Analysis Studio
| Feature | Status | Notes |
|---|---|---|
| Pressure drop | Done | Between two planes, in Pa |
| Mass / volume flow rate | Done | Through a plane; inlet/outlet monitors |
| Velocity distribution | Partial | Slice view; no histogram |
| Flow uniformity | Done | Index on any plane |
| Reynolds number | Done | |
| Friction factor, turbulence statistics | Not built | |
| Heat transfer rate, heat transfer coefficient, Nusselt number, thermal resistance, energy balance | Not built | Needs a real thermal solver |
| Temperature distribution | Partial | Slice view of the passive temperature |
| Pumping power | Done | Q times pressure drop |
| Pressure-loss comparison | Partial | Through studies |
| Computational cost | Done | Core-hours, throughput |
| Mesh sensitivity | Done | Grid convergence index |
| Convergence quality | Done | |

## Elio AI
Elio runs **locally with explicit rules**. It is not a language model.

| Feature | Status | Notes |
|---|---|---|
| Case assistant | Done | Plain-language case summary |
| Error diagnosis | Done | Pattern-based |
| Setup assistant | Partial | Understands a fixed set of phrases; changes are reviewed, applied and can be undone |
| Configuration generator | Partial | The case generator; no free-form drafting |
| Convergence analyzer | Done | |
| Mesh advisor | Done | |
| Result interpreter | Partial | Template-based |
| Research assistant | Partial | Methodology paragraph and report |
| Optimization assistant | Partial | Suggests experiments from rules |
| AI tool execution with a language model | Not built | The review / apply / undo flow is ready for it |

## Advanced
| Feature | Status | Notes |
|---|---|---|
| Design optimization engine | Partial | One-parameter sweep, best run, surrogate search |
| Parametric simulation manager | Partial | Speed, angle, intensity, mesh level; not geometry dimensions |
| Adaptive mesh refinement | Not built | |
| Surrogate models | Partial | Polynomial regression with uncertainty and CFD verification; not neural |
| Research report generator | Partial | Markdown with methodology, results, history |
| Experiment manager | Partial | History and studies; not tested with hundreds of runs |
