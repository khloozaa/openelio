//! Solver Studio: numerics, run control (pause / resume / stop), live residuals, convergence analysis,
//! error diagnosis, CPU and RAM monitor, and the history of every run.
use super::ui_elio::show_finding;
use super::*;

impl App {
    pub(crate) fn solver_tab(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("solver_side").min_width(390.0).default_width(410.0).show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.add_space(4.0);
                theme::card(ui, "Numerical schemes and convergence", |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Velocity");
                        egui::ComboBox::from_id_source("conv_u").selected_text(self.ext.conv_u.label()).show_ui(ui, |ui| {
                            for c in Conv::ALL {
                                ui.selectable_value(&mut self.ext.conv_u, c, c.label());
                            }
                        });
                    });
                    ui.horizontal(|ui| {
                        ui.label("Turbulence");
                        egui::ComboBox::from_id_source("conv_t").selected_text(self.ext.conv_turb.label()).show_ui(ui, |ui| {
                            for c in Conv::ALL {
                                ui.selectable_value(&mut self.ext.conv_turb, c, c.label());
                            }
                        });
                    });
                    egui::Grid::new("num_grid").num_columns(2).show(ui, |ui| {
                        if self.ext.transient {
                            ui.label("Max Courant number");
                            ui.add(egui::DragValue::new(&mut self.ext.max_co).speed(0.02).clamp_range(0.1..=5.0));
                            ui.end_row();
                            ui.label("Simulated time (s)");
                            ui.add(egui::DragValue::new(&mut self.ext.end_time).speed(0.05).clamp_range(0.001..=10000.0));
                            ui.end_row();
                        } else {
                            ui.label("Max iterations");
                            ui.add(egui::DragValue::new(&mut self.ext.iterations).speed(10.0).clamp_range(10..=100000));
                            ui.end_row();
                            ui.label("Under-relaxation");
                            ui.add(egui::DragValue::new(&mut self.ext.relax).speed(0.01).clamp_range(0.1..=1.0));
                            ui.end_row();
                            ui.label("Stop when residuals below");
                            ui.add(egui::DragValue::new(&mut self.ext.residual_target).speed(1e-5).clamp_range(1e-9..=1.0).custom_formatter(|v, _| format!("{v:e}")));
                            ui.end_row();
                        }
                    });
                    ui.weak("Lower relaxation is slower but safer. Upwind is the most robust scheme; linear-upwind is more accurate.");
                });

                theme::card(ui, "Run", |ui| {
                    ui.horizontal(|ui| {
                        ui.label("CPU cores");
                        let max = std::thread::available_parallelism().map(|n| n.get() as u32).unwrap_or(4);
                        ui.add(egui::DragValue::new(&mut self.ext.cores).clamp_range(1..=max));
                    });
                    ui.checkbox(&mut self.ext.force_coeffs, "Force coefficients (Cd, Cl)");
                    ui.checkbox(&mut self.ext.flux_monitors, "Inlet/outlet flow and pressure monitors");
                    let issues = self.issues(true);
                    let blocking = issues.iter().any(|i| i.level == Level::Error);
                    if theme::primary_button(ui, "Run solver", !blocking && !self.running) {
                        self.start_solve(ctx);
                    }
                    if blocking {
                        for i in issues.iter().filter(|i| i.level == Level::Error) {
                            ui.colored_label(BAD, &i.msg);
                        }
                    }
                });
            });
        });

        self.log_panel(ctx);

        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                let steps = self.steps();
                theme::stepper(ui, &steps);
                ui.add_space(6.0);
                self.status_row(ui);
                ui.add_space(6.0);

                theme::card(ui, "Residuals (log10 of initial residual)", |ui| {
                    ui.set_min_height(240.0);
                    residual_plot(ui, "residuals_solver", &self.series);
                });

                theme::card(ui, "Convergence analyzer and diagnosis (Elio)", |ui| {
                    let target = self.job_settings.as_ref().map_or(self.ext.residual_target, |s| s.residual_target).log10();
                    let trends = elio::analyze_residuals(&self.series, target);
                    if !trends.is_empty() {
                        show_finding(ui, &elio::overall_advice(&trends));
                    }
                    let found = elio::diagnose_log(&self.log);
                    for f in &found {
                        show_finding(ui, f);
                    }
                    if trends.is_empty() && found.is_empty() {
                        ui.label("Nothing to report yet.");
                    }
                });

                theme::card(ui, "CPU and RAM", |ui| {
                    let h = &self.sampler.history;
                    if h.len() < 2 {
                        ui.label("Monitoring starts when a job runs.");
                    } else {
                        ui.columns(2, |cols| {
                            let cpu: PlotPoints = h.iter().map(|s| [s[0], s[1]]).collect();
                            Plot::new("cpu_plot").height(120.0).include_y(0.0).include_y(100.0).y_axis_label("CPU %").show(&mut cols[0], |p| {
                                p.line(Line::new(cpu).name("CPU %"));
                            });
                            let ram: PlotPoints = h.iter().map(|s| [s[0], s[2]]).collect();
                            Plot::new("ram_plot").height(120.0).include_y(0.0).y_axis_label("RAM GB").show(&mut cols[1], |p| {
                                p.line(Line::new(ram).name("RAM used (GB)"));
                            });
                        });
                        ui.weak(format!("Peak RAM used on the machine: {:.1} GB of {:.1} GB", self.sampler.peak_ram_gb(), self.sampler.total_gb));
                    }
                });

                theme::card(ui, "Simulation history (reproducible runs)", |ui| {
                    if self.history.is_empty() {
                        ui.label("Every mesh and solver run is saved with its settings, commands, log and dictionaries in <case>/runs/.");
                    } else {
                        let mut reuse: Option<usize> = None;
                        egui::Grid::new("history_grid").striped(true).num_columns(9).show(ui, |ui| {
                            for h in ["Run", "Outcome", "Cells", "Cd", "Cl", "Time (s)", "Cores", "OpenFOAM", ""] {
                                ui.label(RichText::new(h).strong());
                            }
                            ui.end_row();
                            for (i, r) in self.history.iter().enumerate().take(30) {
                                ui.label(&r.id);
                                ui.label(&r.outcome);
                                ui.label(r.cells.map_or(String::new(), |c| c.to_string()));
                                ui.label(r.cd.map_or(String::new(), |v| format!("{v:.4}")));
                                ui.label(r.cl.map_or(String::new(), |v| format!("{v:.4}")));
                                ui.label(format!("{:.0}", r.seconds));
                                ui.label(r.cores.to_string());
                                ui.label(&r.openfoam_version);
                                if ui.small_button("Use settings").on_hover_text("Loads this run's settings so it can be repeated").clicked() {
                                    reuse = Some(i);
                                }
                                ui.end_row();
                            }
                        });
                        if let Some(i) = reuse {
                            self.ext = self.history[i].settings.clone();
                            self.set_status("Settings of that run loaded", GOOD);
                        }
                        if ui.button("Export history (CSV)").clicked() {
                            let p = PathBuf::from(&self.ext_case_dir).join("history.csv");
                            match std::fs::write(&p, history::records_csv(&self.history)) {
                                Ok(()) => self.set_status(format!("Saved {}", p.display()), GOOD),
                                Err(e) => self.set_status(format!("Could not export: {e}"), BAD),
                            }
                        }
                    }
                });
            });
        });
    }
}
