//! Visualization Studio: slices, vector arrows, streamlines, mesh edges, line graphs, screenshots, exports.
use super::*;

impl App {
    pub(crate) fn viz_tab(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("viz_side").min_width(310.0).default_width(330.0).show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.add_space(4.0);
                theme::card(ui, "Flow field", |ui| {
                    if let Some(s) = self.slice.as_mut() {
                        s.controls(ui);
                    } else {
                        ui.label(&self.slice_msg);
                    }
                    if self.slice_rx.is_none() && ui.button("Load / reload flow field").clicked() {
                        self.refresh_coeffs();
                        self.start_slice_load(ctx);
                    }
                });

                theme::card(ui, "Export", |ui| {
                    if ui.button("Save a screenshot (PNG)").on_hover_text("Saves the picture area at the resolution of your screen").clicked() {
                        self.want_screenshot = true;
                    }
                    if ui.button("Export this slice (CSV)").clicked() {
                        let p = PathBuf::from(&self.ext_case_dir).join("slice.csv");
                        match self.slice.as_mut().map(|s| s.export_csv(&p)) {
                            Some(Ok(n)) => self.set_status(format!("Saved {n} cells to {}", p.display()), GOOD),
                            Some(Err(e)) => self.set_status(format!("Could not export: {e}"), BAD),
                            None => self.set_status("No flow field loaded yet", WARN),
                        }
                    }
                    if ui.button("Open in ParaView (3D, animation, isosurfaces)").clicked() {
                        self.open_paraview();
                    }
                    ui.weak(&self.status);
                });
            });
        });

        // graph along the probe line
        let samples = self.slice.as_mut().map(|s| s.probe_samples()).unwrap_or_default();
        if !samples.is_empty() {
            egui::TopBottomPanel::bottom("probe_plot").resizable(true).default_height(190.0).show(ctx, |ui| {
                ui.label(RichText::new("Along the probe line").strong());
                ui.columns(2, |cols| {
                    let speed: PlotPoints = samples.iter().map(|s| [s.s as f64, s.speed as f64]).collect();
                    Plot::new("probe_speed").x_axis_label("distance (m)").y_axis_label("|U| (m/s)").show(&mut cols[0], |p| {
                        p.line(Line::new(speed).name("speed"));
                    });
                    let pres: PlotPoints = samples.iter().map(|s| [s.s as f64, s.p as f64]).collect();
                    Plot::new("probe_p").x_axis_label("distance (m)").y_axis_label("p (m²/s²)").show(&mut cols[1], |p| {
                        p.line(Line::new(pres).name("pressure"));
                    });
                });
            });
        }

        egui::CentralPanel::default().show(ctx, |ui| {
            if let Some(s) = self.slice.as_mut() {
                let rect = s.draw(ui);
                self.view_rect = Some(rect);
            } else {
                ui.add_space(40.0);
                ui.vertical_centered(|ui| {
                    if self.slice_rx.is_some() {
                        ui.spinner();
                    }
                    ui.label(RichText::new(&self.slice_msg).size(16.0));
                    ui.weak("Run the solver on the Solver tab, or press 'Load / reload flow field'.");
                });
            }
        });
    }
}
