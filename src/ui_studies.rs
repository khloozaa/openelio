//! Study Manager: parametric sweeps, mesh independence, results table, simple design search,
//! and a polynomial surrogate with a CFD verification step.
use super::*;

impl App {
    pub(crate) fn studies_tab(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("study_side").min_width(380.0).default_width(400.0).show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.add_space(4.0);
                theme::card(ui, "Define a study", |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Vary");
                        egui::ComboBox::from_id_source("study_param").selected_text(self.study_param.label()).show_ui(ui, |ui| {
                            for p in Param::ALL {
                                ui.selectable_value(&mut self.study_param, p, p.label());
                            }
                        });
                    });
                    ui.label("Values (separated by commas or spaces):");
                    ui.text_edit_singleline(&mut self.study_values);
                    if self.study_param == Param::MeshLevel {
                        ui.horizontal(|ui| {
                            if ui.small_button("Mesh independence: -1, 0, 1").clicked() {
                                self.study_values = "-1, 0, 1".into();
                            }
                        });
                        if let Some(info) = self.combined() {
                            for v in study::parse_values(&self.study_values) {
                                let mut s = self.ext.clone();
                                Param::MeshLevel.apply(&mut s, v);
                                ui.weak(format!("level {v:+}: about {:.2} million cells, {:.1} GB to mesh", external::estimate_cells(&info, &s) / 1e6, external::estimate_mesh_ram_gb(external::estimate_cells(&info, &s))));
                            }
                        }
                    } else {
                        ui.weak("The mesh is made once and reused for every value.");
                    }
                    let can = !self.running && self.combined().is_some();
                    if theme::primary_button(ui, "Run the study", can) {
                        self.start_study(ctx, false);
                    }
                    let same = self.study.as_ref().map_or(false, |s| s.param == self.study_param && !s.rows.is_empty());
                    if ui.add_enabled(can && same && self.study_param != Param::MeshLevel, egui::Button::new("Add these values to the existing study")).clicked() {
                        self.start_study(ctx, true);
                    }
                    ui.weak("Each value is a full solver run, one after another. Settings come from the Physics and Solver tabs.");
                });

                theme::card(ui, "Best design", |ui| {
                    egui::ComboBox::from_id_source("objective").selected_text(self.objective.label()).show_ui(ui, |ui| {
                        for o in Objective::ALL {
                            ui.selectable_value(&mut self.objective, o, o.label());
                        }
                    });
                    match self.study.as_ref().and_then(|s| study::best(&s.rows, self.objective).map(|i| (s, i))) {
                        Some((s, i)) => {
                            let r = &s.rows[i];
                            ui.label(RichText::new(format!("{} = {}", s.param.key(), r.value)).strong().color(ACCENT));
                            ui.label(format!("Cd {:.4}, Cl {:.4}", r.cd.unwrap_or(f64::NAN), r.cl.unwrap_or(f64::NAN)));
                            ui.weak("Best of the values you ran, not an optimum between them (see the surrogate below).");
                        }
                        None => {
                            ui.label("Finished runs with Cd and Cl are needed.");
                        }
                    }
                });

                self.surrogate_card(ui, ctx);
            });
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.add_space(4.0);
                self.status_row(ui);
                let Some(st) = &self.study else {
                    ui.add_space(30.0);
                    ui.label("No study yet. Choose a parameter, type the values, and press Run the study.");
                    return;
                };
                let done = st.rows.iter().filter(|r| r.status == "done").count();
                ui.label(format!("{} of {} runs finished{}", done, st.rows.len(), if st.active { " (running)" } else { "" }));

                theme::card(ui, &format!("Results: {}", st.param.label()), |ui| {
                    egui::Grid::new("study_grid").striped(true).num_columns(6).show(ui, |ui| {
                        for h in [st.param.key(), "Cells", "Cd", "Cl", "Time (s)", "Status"] {
                            ui.label(RichText::new(h).strong());
                        }
                        ui.end_row();
                        for r in &st.rows {
                            ui.label(format!("{}", r.value));
                            ui.label(r.cells.map_or(String::new(), |c| c.to_string()));
                            ui.label(r.cd.map_or(String::new(), |v| format!("{v:.4}")));
                            ui.label(r.cl.map_or(String::new(), |v| format!("{v:.4}")));
                            ui.label(format!("{:.0}", r.seconds));
                            let color = match r.status.as_str() {
                                "done" => GOOD,
                                "failed" | "no Cd/Cl" => BAD,
                                "skipped" => Color32::GRAY,
                                _ => ACCENT,
                            };
                            ui.colored_label(color, &r.status);
                            ui.end_row();
                        }
                    });
                    if ui.button("Export table (CSV)").clicked() {
                        let p = PathBuf::from(&self.ext_case_dir).join(format!("study_{}.csv", st.param.key()));
                        let text = study::rows_csv(st.param, &st.rows);
                        match std::fs::write(&p, text) {
                            Ok(()) => self.status = format!("Saved {}", p.display()),
                            Err(e) => self.status = format!("Could not export: {e}"),
                        }
                    }
                });

                let pts_cd: Vec<[f64; 2]> = st.rows.iter().filter_map(|r| Some([r.value, r.cd?])).collect();
                let pts_cl: Vec<[f64; 2]> = st.rows.iter().filter_map(|r| Some([r.value, r.cl?])).collect();
                if !pts_cd.is_empty() {
                    theme::card(ui, "Cd and Cl against the parameter", |ui| {
                        Plot::new("study_plot").height(240.0).legend(Legend::default()).x_axis_label(st.param.key()).show(ui, |p| {
                            p.line(Line::new(PlotPoints::new(pts_cd.clone())).name("Cd"));
                            p.points(Points::new(PlotPoints::new(pts_cd.clone())).radius(4.0).name("Cd runs"));
                            p.line(Line::new(PlotPoints::new(pts_cl.clone())).name("Cl"));
                            p.points(Points::new(PlotPoints::new(pts_cl.clone())).radius(4.0).name("Cl runs"));
                        });
                    });
                }

                if st.param == Param::MeshLevel {
                    if let Some((g, cd)) = self.mesh_study_gci() {
                        theme::card(ui, "Grid convergence", |ui| {
                            ui.label(format!("Cd: coarse {:.4}, medium {:.4}, fine {:.4}", cd[2], cd[1], cd[0]));
                            if g.monotonic {
                                ui.label(format!("Order {:.2}, extrapolated Cd {:.4}, GCI {:.2} %", g.order, g.extrapolated, g.gci_fine_percent));
                            } else {
                                ui.colored_label(WARN, "Not monotonic: the result is still changing in an irregular way.");
                            }
                        });
                    }
                }
            });
        });
    }

    fn surrogate_card(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        theme::card(ui, "Surrogate (polynomial regression)", |ui| {
            let Some(st) = self.study.as_ref().filter(|s| s.param != Param::MeshLevel) else {
                ui.label("Needs a finished sweep of speed, angle or turbulence intensity with at least three runs.");
                return;
            };
            let pts: Vec<(f64, f64)> = st.rows.iter().filter_map(|r| Some((r.value, if self.surr_on_cl { r.cl? } else { r.cd? }))).collect();
            if pts.len() < 3 {
                ui.label("Needs at least three finished runs.");
                return;
            }
            ui.horizontal(|ui| {
                ui.radio_value(&mut self.surr_on_cl, false, "Cd");
                ui.radio_value(&mut self.surr_on_cl, true, "Cl");
                ui.label("degree");
                ui.add(egui::DragValue::new(&mut self.surr_degree).clamp_range(1..=3));
            });
            let (xs, ys): (Vec<f64>, Vec<f64>) = pts.iter().cloned().unzip();
            let degree = self.surr_degree.min(pts.len() - 1);
            match analysis::fit(&xs, &ys, degree) {
                Some(sur) => {
                    ui.add(egui::DragValue::new(&mut self.surr_x).speed(0.1).prefix(format!("{} = ", st.param.key())));
                    let (v, sigma, outside) = sur.predict(self.surr_x);
                    ui.label(format!("Prediction: {:.4}{}", v, sigma.map_or(String::new(), |s| format!(" ± {s:.4}"))));
                    if outside {
                        ui.colored_label(WARN, "Outside the range you simulated: this is extrapolation, do not trust it.");
                    }
                    if sigma.is_none() {
                        ui.weak("Exactly as many points as coefficients: no uncertainty can be estimated.");
                    }
                    // best value inside the tested range
                    let n = 200;
                    let candidates = (0..=n).map(|k| sur.xmin + (sur.xmax - sur.xmin) * k as f64 / n as f64);
                    let best = if self.surr_on_cl {
                        candidates.map(|x| (x, sur.value(x))).max_by(|a, b| a.1.partial_cmp(&b.1).unwrap())
                    } else {
                        candidates.map(|x| (x, sur.value(x))).min_by(|a, b| a.1.partial_cmp(&b.1).unwrap())
                    };
                    if let Some((x, y)) = best {
                        ui.label(format!("Best inside the tested range: {} = {:.3} (predicted {:.4})", st.param.key(), x, y));
                        let can = !self.running;
                        if ui.add_enabled(can, egui::Button::new("Verify this value with CFD")).clicked() {
                            self.study_values = format!("{x:.4}");
                            self.start_study(ctx, true);
                        }
                    }
                    ui.weak("A fit through your own runs, with a CFD check: it is not a trained neural network.");
                }
                None => {
                    ui.label("The values are too similar to fit a curve.");
                }
            }
        });
    }
}
