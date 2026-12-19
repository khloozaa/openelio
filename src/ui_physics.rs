//! Physics Studio: fluid, flow conditions, turbulence, time, temperature, boundary conditions, and the validator.
use super::*;
use openelio::physics::{FLUIDS, Level as L};

impl App {
    pub(crate) fn physics_tab(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("phys_side").min_width(390.0).default_width(410.0).show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.add_space(4.0);

                theme::card(ui, "Fluid", |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for f in FLUIDS.iter() {
                            if ui.button(f.name).clicked() {
                                self.ext.rho = f.rho;
                                self.ext.nu = f.nu;
                            }
                        }
                    });
                    egui::Grid::new("fluid_grid").num_columns(2).show(ui, |ui| {
                        ui.label("Density (kg/m³)");
                        ui.add(egui::DragValue::new(&mut self.ext.rho).speed(0.01).clamp_range(0.01..=20000.0));
                        ui.end_row();
                        ui.label("Kinematic viscosity (m²/s)");
                        ui.add(egui::DragValue::new(&mut self.ext.nu).speed(1e-7).clamp_range(1e-9..=1.0));
                        ui.end_row();
                    });
                    ui.weak("Incompressible flow. Typical values at 1 atm: check them for your temperature.");
                });

                theme::card(ui, "Flow conditions", |ui| {
                    egui::Grid::new("flow_grid").num_columns(2).show(ui, |ui| {
                        ui.label("Inlet speed (m/s)");
                        ui.add(egui::DragValue::new(&mut self.ext.speed).speed(0.1).clamp_range(0.001..=1000.0));
                        ui.end_row();
                        ui.label("Angle of attack (deg)");
                        ui.add(egui::DragValue::new(&mut self.ext.aoa_deg).speed(0.2).clamp_range(-20.0..=20.0));
                        ui.end_row();
                        ui.label("Turbulence intensity");
                        ui.add(egui::DragValue::new(&mut self.ext.intensity).speed(0.005).clamp_range(0.001..=0.5));
                        ui.end_row();
                    });
                    if let Some(info) = self.combined() {
                        ui.label(format!("Reynolds number: {:.2e}", self.ext.speed * info.max_extent() / self.ext.nu));
                    }
                });

                theme::card(ui, "Turbulence and time", |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Model");
                        egui::ComboBox::from_id_source("turb").selected_text(self.ext.turbulence.label()).show_ui(ui, |ui| {
                            for t in Turb::ALL {
                                ui.selectable_value(&mut self.ext.turbulence, t, t.label());
                            }
                        });
                    });
                    ui.checkbox(&mut self.ext.transient, "Transient run (pimpleFoam) instead of steady (simpleFoam)");
                    if self.ext.transient {
                        egui::Grid::new("trans_grid").num_columns(2).show(ui, |ui| {
                            ui.label("Simulated time (s)");
                            ui.add(egui::DragValue::new(&mut self.ext.end_time).speed(0.05).clamp_range(0.001..=10000.0));
                            ui.end_row();
                            ui.label("First time step (s)");
                            ui.add(egui::DragValue::new(&mut self.ext.dt0).speed(1e-4).clamp_range(1e-7..=1.0));
                            ui.end_row();
                            ui.label("Max Courant number");
                            ui.add(egui::DragValue::new(&mut self.ext.max_co).speed(0.02).clamp_range(0.1..=5.0));
                            ui.end_row();
                        });
                    }
                });

                theme::card(ui, "Heat transfer", |ui| {
                    ui.checkbox(&mut self.ext.heat, "Temperature field (forced convection, passive scalar)");
                    if self.ext.heat {
                        ui.horizontal(|ui| {
                            ui.label("Air °C");
                            ui.add(egui::DragValue::new(&mut self.ext.t_inlet_c).speed(0.5));
                            ui.label("Body wall °C");
                            ui.add(egui::DragValue::new(&mut self.ext.t_wall_c).speed(0.5));
                        });
                    }
                    ui.weak("Constant properties: temperature does not change the flow. No buoyancy, no conjugate heat transfer.");
                });

                theme::card(ui, "Boundary and initial conditions", |ui| {
                    ui.label(format!("Inlet: fixed velocity {} m/s at {}°, turbulence from the intensity above", self.ext.speed, self.ext.aoa_deg));
                    ui.label("Outlet: fixed pressure (0), zero-gradient velocity, backflow-safe turbulence");
                    ui.label("Box sides and top: free slip");
                    if self.ext.ground_plane {
                        ui.label(format!("Ground: {}", self.ext.ground.label()));
                    }
                    ui.label("Body walls: no slip with wall functions");
                    ui.label("Initial field: uniform free-stream velocity");
                    ui.weak("Gravity is not modelled (no buoyancy-driven flow). Per-surface boundary choices are not available yet.");
                });
            });
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                theme::card(ui, "Case summary (Elio)", |ui| {
                    let info = self.combined();
                    ui.label(elio::explain_case(info.as_ref(), self.stl_paths.len(), &self.ext, self.mesh_report.as_ref()));
                });

                let issues = self.issues(false);
                let errors = issues.iter().filter(|i| i.level == L::Error).count();
                let warnings = issues.iter().filter(|i| i.level == L::Warning).count();
                theme::card(ui, "Configuration check", |ui| {
                    ui.horizontal(|ui| {
                        if errors > 0 {
                            theme::pill(ui, &format!("{errors} error(s): the run is blocked"), BAD);
                        } else {
                            theme::pill(ui, "No blocking errors", GOOD);
                        }
                        if warnings > 0 {
                            theme::pill(ui, &format!("{warnings} warning(s)"), WARN);
                        }
                    });
                    for i in &issues {
                        let (mark, color) = match i.level {
                            L::Error => ("✖", BAD),
                            L::Warning => ("⚠", WARN),
                            L::Info => ("ℹ", Color32::from_rgb(140, 170, 210)),
                        };
                        ui.horizontal_wrapped(|ui| {
                            ui.colored_label(color, mark);
                            ui.label(&i.msg);
                        });
                    }
                });
            });
        });
    }
}
