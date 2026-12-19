//! Analysis Studio: engineering numbers computed from the simulation data.
use super::*;

impl App {
    pub(crate) fn analysis_tab(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.add_space(4.0);
                let info = self.combined();
                let s = self.job_settings.clone().unwrap_or_else(|| self.ext.clone());

                // ---------------------------------------------------------------- forces
                theme::card(ui, "Forces and coefficients", |ui| match (&info, self.coeffs.as_ref().and_then(|c| c.mean_last(50))) {
                    (Some(i), Some((cd, cl))) => {
                        let f = analysis::forces(cd, cl, s.rho, s.speed, i.proj_area[0]);
                        egui::Grid::new("forces_grid").num_columns(4).show(ui, |ui| {
                            ui.label("Cd");
                            ui.label(RichText::new(format!("{cd:.4}")).strong().color(ACCENT));
                            ui.label("Cl");
                            ui.label(RichText::new(format!("{cl:.4}")).strong().color(ACCENT));
                            ui.end_row();
                            ui.label("Drag force");
                            ui.label(format!("{:.3} N", f.drag_n));
                            ui.label("Lift force");
                            ui.label(format!("{:.3} N", f.lift_n));
                            ui.end_row();
                            ui.label("Dynamic pressure");
                            ui.label(format!("{:.2} Pa", f.dynamic_pressure));
                            ui.label("Drag power");
                            ui.label(format!("{:.2} W", f.drag_power_w));
                            ui.end_row();
                        });
                        if let Some(c) = &self.coeffs {
                            let q = analysis::series_quality(&c.cd);
                            ui.horizontal(|ui| {
                                let color = match q.verdict {
                                    analysis::Verdict::Converged => GOOD,
                                    analysis::Verdict::NotEnoughData => Color32::GRAY,
                                    _ => WARN,
                                };
                                theme::pill(ui, &format!("Cd {}", q.verdict.label()), color);
                                ui.weak(format!("noise {:.2} %, trend {:+.2} % over the last 30 %", 100.0 * q.rel_std, 100.0 * q.rel_drift));
                            });
                        }
                    }
                    _ => {
                        ui.label("Run the solver with force coefficients switched on.");
                    }
                });

                // ---------------------------------------------------------------- flow numbers
                theme::card(ui, "Flow numbers", |ui| match &info {
                    Some(i) => {
                        let l = i.max_extent();
                        let d = external::domain(i, &s);
                        let blockage = i.proj_area[0] / ((d.max[1] - d.min[1]) * (d.max[2] - d.min[2])).max(1e-12);
                        ui.label(format!("Reynolds number (body length {:.3} m): {:.3e}", l, s.speed * l / s.nu));
                        ui.label(format!("Dynamic pressure: {:.2} Pa   ·   frontal area {:.4} m²", 0.5 * s.rho * s.speed * s.speed, i.proj_area[0]));
                        let color = if blockage > 0.05 { WARN } else { GOOD };
                        ui.colored_label(color, format!("Blockage ratio: {:.2} % (aim below 5 %)", blockage * 100.0));
                    }
                    None => {
                        ui.label("Add a geometry first.");
                    }
                });

                // ---------------------------------------------------------------- planes
                theme::card(ui, "Plane analysis: flow rate, pressure drop, uniformity, pumping power", |ui| {
                    let Some(view) = self.slice.as_ref() else {
                        ui.label("Needs the flow field. Run the solver, or load it on the Visualization tab.");
                        return;
                    };
                    let d = &view.data;
                    ui.horizontal(|ui| {
                        ui.label("Planes perpendicular to");
                        for (k, n) in ["x", "y", "z"].iter().enumerate() {
                            if ui.selectable_value(&mut self.plane_axis, k, *n).clicked() {
                                self.plane_a = d.min[k] + 0.25 * (d.max[k] - d.min[k]);
                                self.plane_b = d.min[k] + 0.75 * (d.max[k] - d.min[k]);
                            }
                        }
                    });
                    let (lo, hi) = (d.min[self.plane_axis], d.max[self.plane_axis]);
                    ui.horizontal(|ui| {
                        ui.label("Plane A");
                        ui.add(egui::Slider::new(&mut self.plane_a, lo..=hi).fixed_decimals(3));
                    });
                    ui.horizontal(|ui| {
                        ui.label("Plane B");
                        ui.add(egui::Slider::new(&mut self.plane_b, lo..=hi).fixed_decimals(3));
                    });
                    let a = analysis::plane_stats(d, self.plane_axis, self.plane_a);
                    let b = analysis::plane_stats(d, self.plane_axis, self.plane_b);
                    egui::Grid::new("plane_grid").striped(true).num_columns(3).show(ui, |ui| {
                        ui.label("");
                        ui.label(RichText::new("Plane A").strong());
                        ui.label(RichText::new("Plane B").strong());
                        ui.end_row();
                        let row = |ui: &mut egui::Ui, name: &str, f: &dyn Fn(&analysis::PlaneStats) -> String| {
                            ui.label(name);
                            ui.label(a.as_ref().map_or("-".into(), f));
                            ui.label(b.as_ref().map_or("-".into(), f));
                            ui.end_row();
                        };
                        row(ui, "Area (m²)", &|p| format!("{:.4}", p.area));
                        row(ui, "Volume flow Q (m³/s)", &|p| format!("{:.4}", p.flow_rate));
                        row(ui, "Mean speed (m/s)", &|p| format!("{:.3}", p.mean_speed));
                        row(ui, "Static pressure (Pa)", &|p| format!("{:.3}", p.mean_pressure * s.rho));
                        row(ui, "Flow uniformity (1 = even)", &|p| format!("{:.3}", p.uniformity));
                        if view.data.t.is_some() {
                            row(ui, "Mean temperature (K)", &|p| p.mean_temperature.map_or("-".into(), |t| format!("{t:.2}")));
                        }
                    });
                    if let (Some(pa), Some(pb)) = (&a, &b) {
                        let dp = analysis::pressure_drop_pa(pa, pb, s.rho);
                        let q = 0.5 * (pa.flow_rate.abs() + pb.flow_rate.abs());
                        ui.label(RichText::new(format!("Pressure difference A − B: {dp:.3} Pa")).strong());
                        ui.label(format!("Pumping power (Q · Δp): {:.4} W", analysis::pumping_power_w(q, dp)));
                        ui.weak("Static pressure only, from cell values on the planes. For a duct or heat exchanger put A at the inlet and B at the outlet. Around an external body the difference is not a loss.");
                    }
                });

                // ---------------------------------------------------------------- flux monitors
                theme::card(ui, "Inlet and outlet monitors (mass balance)", |ui| {
                    let last = |n: &str| self.flux.get(n).and_then(|v| v.last()).map(|p| p.1);
                    match (last("inletFlux"), last("outletFlux")) {
                        (Some(i), Some(o)) => {
                            let imbalance = if i.abs() > 1e-12 { 100.0 * (i + o).abs() / i.abs() } else { 0.0 };
                            ui.label(format!("Flow in: {:.5} m³/s   ·   flow out: {:.5} m³/s", i.abs(), o.abs()));
                            let color = if imbalance < 1.0 { GOOD } else if imbalance < 5.0 { WARN } else { BAD };
                            ui.colored_label(color, format!("Mass imbalance: {imbalance:.2} %"));
                            if let (Some(pi), Some(po)) = (last("inletP"), last("outletP")) {
                                ui.label(format!("Inlet − outlet pressure of the box: {:.3} Pa", (pi - po) * s.rho));
                            }
                        }
                        _ => {
                            ui.label("Tick 'Inlet/outlet flow and pressure monitors' on the Solver tab and run again.");
                        }
                    }
                });

                // ---------------------------------------------------------------- cost
                theme::card(ui, "Computational cost", |ui| {
                    let solve = self.history.iter().find(|r| r.kind == "solve" && r.outcome == "finished");
                    let mesh_cells = self.history.iter().find(|r| r.kind == "mesh" && r.cells.is_some()).and_then(|r| r.cells).or_else(|| self.mesh_report.as_ref().and_then(|r| r.cells));
                    match (solve, mesh_cells) {
                        (Some(r), Some(cells)) => {
                            let iters = self.series.values().map(|v| v.len()).max().unwrap_or(0) as f64;
                            match analysis::cost(cells as f64, iters.max(1.0), r.seconds, r.cores) {
                                Some(c) => {
                                    ui.label(format!("{cells} cells, {} cores, {:.0} s: {:.2} core-hours", r.cores, r.seconds, c.core_hours));
                                    ui.label(format!("Throughput: {:.0} cell-iterations per core-second", c.cell_iterations_per_core_s));
                                    ui.weak(format!("Peak RAM used on the machine during that run: {:.1} GB", r.peak_ram_gb));
                                }
                                None => {
                                    ui.label("Not enough timing data.");
                                }
                            }
                        }
                        _ => {
                            ui.label("Available after a finished mesh and solver run.");
                        }
                    }
                });

                // ---------------------------------------------------------------- mesh sensitivity
                theme::card(ui, "Mesh sensitivity (grid convergence index)", |ui| {
                    match self.mesh_study_gci() {
                        Some((g, cd)) => {
                            ui.label(format!("Cd on the three meshes: coarse {:.4}, medium {:.4}, fine {:.4}", cd[2], cd[1], cd[0]));
                            if g.monotonic {
                                ui.label(format!("Observed order of convergence: {:.2}   ·   refinement ratio {:.2}", g.order, g.ratio));
                                ui.label(format!("Extrapolated Cd (infinitely fine mesh): {:.4}", g.extrapolated));
                                let color = if g.gci_fine_percent < 2.0 { GOOD } else { WARN };
                                ui.colored_label(color, format!("GCI of the fine mesh: {:.2} % (numerical uncertainty of Cd)", g.gci_fine_percent));
                            } else {
                                ui.colored_label(WARN, "The three results do not converge monotonically: refine more or check the case.");
                            }
                        }
                        None => {
                            ui.label("Run a mesh independence study on the Studies tab (three mesh levels).");
                        }
                    }
                });

                ui.horizontal(|ui| {
                    if ui.button("Reload results from the case folder").clicked() {
                        self.refresh_coeffs();
                        self.start_slice_load(ctx);
                    }
                    if ui.button("Export a full report (Markdown)").clicked() {
                        self.export_report();
                    }
                });
            });
        });
    }

    /// GCI from a finished mesh-level study with at least three meshes: (gci, [Cd fine, medium, coarse]).
    pub(crate) fn mesh_study_gci(&self) -> Option<(analysis::Gci, [f64; 3])> {
        let st = self.study.as_ref().filter(|s| s.param == Param::MeshLevel)?;
        let mut v: Vec<(f64, f64)> = st.rows.iter().filter_map(|r| Some((r.cells? as f64, r.cd?))).collect();
        v.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        if v.len() < 3 {
            return None;
        }
        let (c, m, f) = (v[0], v[v.len() / 2], v[v.len() - 1]);
        Some((analysis::gci(f.1, m.1, c.1, f.0, m.0, c.0)?, [f.1, m.1, c.1]))
    }
}
