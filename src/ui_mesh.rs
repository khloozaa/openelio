//! Mesh Studio: background box, refinement, boundary layers, ground plane, mesh report and advisor.
use super::ui_elio::show_finding;
use super::*;

impl App {
    pub(crate) fn mesh_tab(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("mesh_side").min_width(390.0).default_width(410.0).show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.add_space(4.0);
                theme::card(ui, "Domain and refinement", |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Presets:");
                        let (cores, scale, xf, cleanup) = (self.ext.cores, self.ext.stl_scale, self.ext.body_xf.clone(), self.ext.cleanup);
                        let keep = |mut s: ExternalSettings| {
                            s.cores = cores;
                            s.stl_scale = scale;
                            s.body_xf = xf.clone();
                            s.cleanup = cleanup;
                            s
                        };
                        if ui.button("Generic").clicked() {
                            self.ext = keep(ExternalSettings::default());
                        }
                        if ui.button("Car").on_hover_text("Moving road, sharp edges, 30 m/s").clicked() {
                            self.ext = keep(ExternalSettings::preset_car());
                        }
                        if ui.button("Wing").on_hover_text("4° angle of attack, sharp edges, 40 m/s").clicked() {
                            self.ext = keep(ExternalSettings::preset_wing());
                        }
                    });
                    let e = &mut self.ext;
                    egui::Grid::new("mesh_grid").num_columns(2).show(ui, |ui| {
                        ui.label("Upstream (body lengths)");
                        ui.add(egui::DragValue::new(&mut e.up).speed(0.1).clamp_range(1.0..=30.0));
                        ui.end_row();
                        ui.label("Downstream (body lengths)");
                        ui.add(egui::DragValue::new(&mut e.down).speed(0.1).clamp_range(1.0..=60.0));
                        ui.end_row();
                        ui.label("Side/top (body lengths)");
                        ui.add(egui::DragValue::new(&mut e.side).speed(0.1).clamp_range(1.0..=30.0));
                        ui.end_row();
                        ui.label("Background cells per length");
                        ui.add(egui::DragValue::new(&mut e.base_div).speed(0.2).clamp_range(3.0..=60.0));
                        ui.end_row();
                        ui.label("Surface refinement min / max");
                        ui.horizontal(|ui| {
                            ui.add(egui::DragValue::new(&mut e.surf_min).clamp_range(0..=9));
                            ui.add(egui::DragValue::new(&mut e.surf_max).clamp_range(0..=9));
                        });
                        ui.end_row();
                        ui.label("Shell refinement level");
                        ui.add(egui::DragValue::new(&mut e.region_level).clamp_range(0..=9));
                        ui.end_row();
                        ui.label("Shell thickness (body lengths)");
                        ui.add(egui::DragValue::new(&mut e.region_dist).speed(0.02).clamp_range(0.05..=5.0));
                        ui.end_row();
                        ui.label("Sharp-edge refinement (0 = off)");
                        ui.add(egui::DragValue::new(&mut e.edge_level).clamp_range(0..=9));
                        ui.end_row();
                        ui.label("Boundary layers (experimental)");
                        ui.add(egui::DragValue::new(&mut e.layers).clamp_range(0..=10));
                        ui.end_row();
                    });
                    if self.ext.edge_level > 0 {
                        ui.weak("Sharp edges use the surfaceFeatures tool before meshing.");
                    }
                    if self.ext.layers > 0 {
                        ui.colored_label(WARN, "Layers can fail on rough STLs. If meshing fails, set this back to 0.");
                    }
                });

                theme::card(ui, "Ground plane", |ui| {
                    ui.checkbox(&mut self.ext.ground_plane, "Ground plane under the body");
                    if self.ext.ground_plane {
                        ui.horizontal(|ui| {
                            ui.label("Gap (body lengths)");
                            ui.add(egui::DragValue::new(&mut self.ext.ground_gap).speed(0.005).clamp_range(0.0..=1.0));
                        });
                        egui::ComboBox::from_id_source("ground_mode").selected_text(self.ext.ground.label()).show_ui(ui, |ui| {
                            for g in GroundMode::ALL {
                                ui.selectable_value(&mut self.ext.ground, g, g.label());
                            }
                        });
                    }
                });

                theme::card(ui, "Size and run", |ui| {
                    if let Some(info) = self.combined() {
                        let d = external::domain(&info, &self.ext);
                        let est = external::estimate_cells(&info, &self.ext);
                        let ram = external::estimate_mesh_ram_gb(est);
                        ui.label(format!(
                            "Domain {:.2} × {:.2} × {:.2} m, background {}×{}×{} cells",
                            d.max[0] - d.min[0], d.max[1] - d.min[1], d.max[2] - d.min[2], d.cells[0], d.cells[1], d.cells[2]
                        ));
                        ui.label(RichText::new(format!("≈ {:.2} million cells (rough estimate)", est / 1.0e6)).strong());
                        let msg = format!("Meshing needs roughly {ram:.1} GB of RAM");
                        match self.avail_ram {
                            Some(a) if ram > a * 0.8 => {
                                ui.colored_label(BAD, format!("{msg}, but only {a:.1} GB is free. Lower the refinement."));
                            }
                            Some(a) => {
                                ui.weak(format!("{msg} ({a:.1} GB free)"));
                            }
                            None => {
                                ui.weak(msg);
                            }
                        }
                    }
                    ui.horizontal(|ui| {
                        ui.label("CPU cores");
                        let max = std::thread::available_parallelism().map(|n| n.get() as u32).unwrap_or(4);
                        ui.add(egui::DragValue::new(&mut self.ext.cores).clamp_range(1..=max));
                    });
                    let blocking = self.issues(false).iter().any(|i| i.level == Level::Error);
                    if theme::primary_button(ui, "Generate mesh", !blocking && !self.running) {
                        self.start_mesh(ctx);
                    }
                    if blocking {
                        ui.colored_label(BAD, "Fix the errors listed in the Physics tab first.");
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

                theme::card(ui, "Mesh report", |ui| match &self.mesh_report {
                    Some(r) => {
                        ui.horizontal(|ui| {
                            if let Some(c) = r.cells {
                                ui.label(RichText::new(format!("{c} cells")).size(26.0).strong());
                            }
                            match r.ok {
                                Some(true) => theme::pill(ui, "Mesh OK", GOOD),
                                Some(false) => theme::pill(ui, "checkMesh problems", BAD),
                                None => theme::pill(ui, "verdict unknown", WARN),
                            }
                        });
                        ui.horizontal(|ui| {
                            if let Some(v) = r.max_non_orth {
                                ui.label(format!("Max non-orthogonality {v:.1}°"));
                            }
                            if let Some(v) = r.max_skew {
                                ui.label(format!("   Max skewness {v:.2}"));
                            }
                        });
                    }
                    None => {
                        ui.label("No mesh yet. Press Generate mesh on the left.");
                    }
                });

                if let Some(r) = self.mesh_report.clone() {
                    theme::card(ui, "Mesh advisor (Elio)", |ui| {
                        for f in elio::mesh_advice(&r) {
                            show_finding(ui, &f);
                        }
                    });
                }

                let meshes: Vec<&RunRecord> = self.history.iter().filter(|r| r.kind == "mesh" && r.cells.is_some()).collect();
                if !meshes.is_empty() {
                    theme::card(ui, "Mesh comparison (all meshes of this case)", |ui| {
                        egui::Grid::new("mesh_cmp").striped(true).num_columns(6).show(ui, |ui| {
                            for h in ["Run", "Cells", "Non-orth °", "Skewness", "Levels", "Time (s)"] {
                                ui.label(RichText::new(h).strong());
                            }
                            ui.end_row();
                            for r in meshes {
                                ui.label(&r.id);
                                ui.label(r.cells.map_or(String::new(), |c| c.to_string()));
                                ui.label(r.max_non_orth.map_or(String::new(), |v| format!("{v:.1}")));
                                ui.label(r.max_skew.map_or(String::new(), |v| format!("{v:.2}")));
                                ui.label(format!("{}-{} / {}", r.settings.surf_min, r.settings.surf_max, r.settings.region_level));
                                ui.label(format!("{:.0}", r.seconds));
                                ui.end_row();
                            }
                        });
                    });
                }
            });
        });
    }
}
