//! Cavity demo: a small lid-driven cavity with the Ghia et al. (1982) comparison.
use super::*;

// ====================================================================== Cavity tabs
impl App {
    pub(crate) fn cavity_tab(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("controls").min_width(300.0).show(ctx, |ui| {
            ui.add_space(4.0);
            theme::card(ui, "Lid-driven cavity", |ui| {
                ui.add_enabled_ui(!self.running, |ui| {
                    egui::Grid::new("settings").num_columns(2).show(ui, |ui| {
                        ui.label("Case folder");
                        ui.text_edit_singleline(&mut self.case_dir);
                        ui.end_row();
                        ui.label("Cells per side");
                        ui.add(egui::DragValue::new(&mut self.settings.cells).clamp_range(5..=200));
                        ui.end_row();
                        ui.label("Lid speed (m/s)");
                        ui.add(egui::DragValue::new(&mut self.settings.lid_speed).speed(0.05));
                        ui.end_row();
                        ui.label("Viscosity (m²/s)");
                        ui.add(egui::DragValue::new(&mut self.settings.viscosity).speed(0.0005).clamp_range(1e-6..=1.0));
                        ui.end_row();
                        ui.label("End time (s)");
                        ui.add(egui::DragValue::new(&mut self.settings.end_time).speed(0.05));
                        ui.end_row();
                        ui.label("Time step (s)");
                        ui.add(egui::DragValue::new(&mut self.settings.delta_t).speed(0.0005).clamp_range(1e-5..=0.1));
                        ui.end_row();
                    });
                    if ui.button("Preset: Ghia benchmark (Re = 100)").clicked() {
                        self.settings = CavitySettings { end_time: 3.0, delta_t: 0.0005, viscosity: 0.001, lid_speed: 1.0, cells: 64 };
                    }
                });
                if theme::primary_button(ui, "Run", !self.running) {
                    self.start_cavity(ctx);
                }
                // the shared status line belongs to the STL workflow: show it here only for cavity runs
                if self.running && self.job == JobKind::Cavity || self.job == JobKind::Cavity && self.elapsed.is_some() {
                    self.status_row(ui);
                } else {
                    ui.weak("Ready");
                }

                // Courant number warning: a simple pre-run check (u*dt/dx should stay below 1).
                let dx = 0.1 / self.settings.cells as f64;
                let courant = self.settings.lid_speed.abs() * self.settings.delta_t / dx;
                if courant > 1.0 {
                    ui.colored_label(BAD, format!("Courant number {courant:.2} > 1: the run will likely diverge. Lower the time step."));
                } else {
                    ui.label(format!("Courant number: {courant:.2}"));
                }
                ui.label(format!("Reynolds number: {:.0}", self.settings.lid_speed.abs() * 0.1 / self.settings.viscosity));
            });
        });

        self.log_panel(ctx);

        egui::CentralPanel::default().show(ctx, |ui| {
            theme::card(ui, "Residuals (log10 of initial residual)", |ui| {
                ui.set_min_height(300.0);
                residual_plot(ui, "residuals", &self.series);
            });
        });
    }

    pub(crate) fn cavity_results_tab(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("result_controls").min_width(300.0).show(ctx, |ui| {
            ui.add_space(4.0);
            theme::card(ui, "Cavity results", |ui| {
                if ui.button("Reload from case folder").clicked() {
                    self.load_results();
                }
                ui.label(&self.results_msg);
                ui.add_space(4.0);
                for f in [Field::Speed, Field::Ux, Field::Uy, Field::Pressure] {
                    ui.radio_value(&mut self.field, f, f.label());
                }
                ui.checkbox(&mut self.show_arrows, "Velocity arrows");
                ui.checkbox(&mut self.show_validation, "Compare with Ghia et al. (1982)");
                ui.weak("Hover over the plot to read values.");
            });
        });

        // ---- benchmark comparison
        if self.show_validation {
            if let Some(d) = &self.data {
                egui::TopBottomPanel::bottom("ghia").resizable(true).default_height(260.0).show(ctx, |ui| {
                    let lid = self.settings.lid_speed;
                    let ys: Vec<f64> = validation::GHIA_RE100_U.iter().map(|p| p.0).collect();
                    let reference: Vec<f64> = validation::GHIA_RE100_U.iter().map(|p| p.1).collect();
                    let sim = validation::centerline_u(d, lid, &ys);
                    let rms = validation::rms_error(&sim, &reference);
                    let re = lid.abs() * 0.1 / self.settings.viscosity;
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("u along the vertical centre line vs. Ghia et al. (1982), Re = 100").strong());
                        theme::pill(ui, &format!("RMS error {rms:.4}"), if rms < 0.02 { GOOD } else { WARN });
                    });
                    if (re - 100.0).abs() > 1.0 {
                        ui.colored_label(WARN, format!("This case has Re = {re:.0}. The reference data is for Re = 100: use the preset on the Cavity demo tab."));
                    }
                    let dense: Vec<f64> = (0..=100).map(|k| k as f64 / 100.0).collect();
                    let line: Vec<[f64; 2]> = validation::centerline_u(d, lid, &dense).iter().zip(&dense).map(|(u, y)| [*u, *y]).collect();
                    let pts: Vec<[f64; 2]> = reference.iter().zip(&ys).map(|(u, y)| [*u, *y]).collect();
                    Plot::new("ghia_plot").legend(Legend::default()).x_axis_label("u / U_lid").y_axis_label("y / L").show(ui, |p| {
                        p.line(Line::new(PlotPoints::new(line)).name("yourcfd"));
                        p.points(Points::new(PlotPoints::new(pts)).radius(4.0).name("Ghia et al. 1982"));
                    });
                });
            }
        }

        egui::CentralPanel::default().show(ctx, |ui| {
            let Some(d) = &self.data else {
                ui.label("Run the cavity (Cavity demo tab) and the flow field appears here.");
                return;
            };
            let vals = self.field.values(d);
            let (mut lo, mut hi) = (f64::MAX, f64::MIN);
            for v in &vals {
                lo = lo.min(*v);
                hi = hi.max(*v);
            }
            let span = if hi - lo < 1e-12 { 1.0 } else { hi - lo };

            ui.label(format!("{}   at t = {} s", self.field.label(), d.time));

            let avail = ui.available_size();
            let side = (avail.x - 90.0).min(avail.y - 10.0).max(100.0);
            ui.horizontal(|ui| {
                // ----- the flow field -----
                let (resp, painter) = ui.allocate_painter(Vec2::splat(side), Sense::hover());
                let rect = resp.rect;
                let n = d.n;
                let cell = side / n as f32;
                for j in 0..n {
                    for i in 0..n {
                        let v = vals[i + j * n];
                        let x = rect.left() + i as f32 * cell;
                        let y = rect.bottom() - (j + 1) as f32 * cell; // row 0 is the bottom
                        let r = Rect::from_min_size(Pos2::new(x, y), Vec2::splat(cell + 0.5));
                        painter.rect_filled(r, 0.0, colormap((v - lo) / span));
                    }
                }
                if self.show_arrows {
                    let stride = (n / 20).max(1);
                    let umax = d.u.iter().map(|v| (v[0] * v[0] + v[1] * v[1]).sqrt()).fold(1e-12, f64::max);
                    let len = cell * stride as f32 * 0.9;
                    for j in (0..n).step_by(stride) {
                        for i in (0..n).step_by(stride) {
                            let u = d.u[i + j * n];
                            let o = Pos2::new(rect.left() + (i as f32 + 0.5) * cell, rect.bottom() - (j as f32 + 0.5) * cell);
                            let v = Vec2::new(u[0] as f32, -(u[1] as f32)) * (len / umax as f32);
                            painter.arrow(o, v, Stroke::new(1.0, Color32::from_white_alpha(220)));
                        }
                    }
                }
                painter.rect_stroke(rect, 0.0, Stroke::new(1.0, Color32::GRAY));

                // ----- hover readout -----
                if let Some(p) = resp.hover_pos() {
                    let i = (((p.x - rect.left()) / cell) as usize).min(n - 1);
                    let j = (((rect.bottom() - p.y) / cell) as usize).min(n - 1);
                    let u = d.u[i + j * n];
                    let x = (i as f64 + 0.5) * 0.1 / n as f64;
                    let y = (j as f64 + 0.5) * 0.1 / n as f64;
                    resp.on_hover_text(format!(
                        "x = {x:.4} m, y = {y:.4} m\nUx = {:.4}, Uy = {:.4} m/s\np = {:.4}\nshown value = {:.4}",
                        u[0], u[1], d.p[i + j * n], vals[i + j * n]
                    ));
                }

                // ----- colour bar -----
                ui.vertical(|ui| {
                    ui.label(format!("{hi:.3}"));
                    let (_, bp) = ui.allocate_painter(Vec2::new(20.0, side - 40.0), Sense::hover());
                    let br = bp.clip_rect();
                    let steps = 64;
                    let h = (side - 40.0) / steps as f32;
                    for k in 0..steps {
                        let t = 1.0 - k as f64 / (steps - 1) as f64;
                        let r = Rect::from_min_size(Pos2::new(br.left(), br.top() + k as f32 * h), Vec2::new(20.0, h + 0.5));
                        bp.rect_filled(r, 0.0, colormap(t));
                    }
                    ui.label(format!("{lo:.3}"));
                });
            });
        });
    }
}

