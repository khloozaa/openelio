//! Geometry Studio: import STL/STEP, place bodies, clean up, check, and look at them in 3D.
use super::*;

impl App {
    pub(crate) fn geometry_tab(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("geo_side").min_width(390.0).default_width(410.0).show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.add_space(4.0);

                theme::card(ui, "Bodies", |ui| {
                    ui.label("Drop STL or STEP files on the window, or type a path:");
                    let mut remove: Option<usize> = None;
                    let mut select: Option<usize> = None;
                    for (i, p) in self.stl_paths.iter().enumerate() {
                        ui.horizontal(|ui| {
                            let name = Path::new(p).file_name().map_or(p.clone(), |n| n.to_string_lossy().to_string());
                            if ui.selectable_label(self.selected_body == i, RichText::new(format!("body{i}: {name}")).strong()).clicked() {
                                select = Some(i);
                            }
                            match self.stl_infos.get(i) {
                                Some(Ok(info)) if info.open_edges == 0 => {
                                    ui.colored_label(GOOD, format!("✔ {:.3} m", info.max_extent()));
                                }
                                Some(Ok(info)) => {
                                    ui.colored_label(BAD, format!("✖ {} open edges", info.open_edges));
                                }
                                Some(Err(e)) => {
                                    ui.colored_label(BAD, e);
                                }
                                None => {}
                            }
                            if ui.small_button("Remove").on_hover_text("Remove this body").clicked() {
                                remove = Some(i);
                            }
                        });
                    }
                    if let Some(i) = select {
                        self.selected_body = i;
                    }
                    if let Some(i) = remove {
                        self.remove_stl(i);
                    }
                    ui.horizontal(|ui| {
                        ui.text_edit_singleline(&mut self.new_stl);
                        if ui.button("Add").clicked() {
                            let p = std::mem::take(&mut self.new_stl);
                            self.add_stl(p);
                        }
                    });
                    if ui.button("Create example sphere").clicked() {
                        let p = PathBuf::from("example_sphere.stl");
                        let tris = stl::sphere_triangles(0.5, [0.0; 3], 32, 64);
                        match stl::write_ascii_stl(&p, "body", &tris) {
                            Ok(()) => {
                                self.ext.stl_scale = 1.0;
                                let abs = std::fs::canonicalize(&p).unwrap_or(p).display().to_string();
                                self.add_stl(abs);
                            }
                            Err(e) => self.set_status(format!("Cannot write the example: {e}"), BAD),
                        }
                    }
                    ui.horizontal(|ui| {
                        ui.label("CAD (STEP) mesh size, m:");
                        ui.add(egui::DragValue::new(&mut self.step_size).speed(0.002).clamp_range(0.0005..=10.0));
                    });
                    if !geometry::gmsh_available() {
                        ui.weak("STEP import needs Gmsh: sudo apt install gmsh");
                    }
                });

                theme::card(ui, "Units and clean-up", |ui| {
                    ui.horizontal(|ui| {
                        ui.label("STL units:");
                        for (name, f) in [("m", 1.0), ("mm", 0.001), ("cm", 0.01), ("inch", 0.0254)] {
                            if ui.selectable_label((self.ext.stl_scale - f).abs() < 1e-12, name).clicked() {
                                self.ext.stl_scale = f;
                                self.reload_stls();
                            }
                        }
                    });
                    if ui.checkbox(&mut self.ext.cleanup, "Remove degenerate (zero-area) triangles").changed() {
                        self.reload_stls();
                    }
                    let removed: usize = self.stl_removed.iter().sum();
                    if self.ext.cleanup && removed > 0 {
                        ui.colored_label(WARN, format!("{removed} degenerate triangles were removed."));
                    }
                    ui.weak("Holes cannot be repaired automatically: fix them in your CAD or mesh editor.");
                });

                theme::card(ui, "Placement of the selected body", |ui| {
                    let sel = self.selected_body;
                    if sel >= self.ext.body_xf.len() {
                        ui.label("Select a body above.");
                        return;
                    }
                    let mut changed = false;
                    egui::Grid::new("xf_grid").num_columns(4).show(ui, |ui| {
                        let xf = &mut self.ext.body_xf[sel];
                        ui.label("Move (m)");
                        for k in 0..3 {
                            changed |= ui.add(egui::DragValue::new(&mut xf.translate[k]).speed(0.01)).changed();
                        }
                        ui.end_row();
                        ui.label("Rotate (°)");
                        for k in 0..3 {
                            changed |= ui.add(egui::DragValue::new(&mut xf.rotate_deg[k]).speed(0.5)).changed();
                        }
                        ui.end_row();
                    });
                    ui.horizontal(|ui| {
                        if ui.button("Stand on z = 0").on_hover_text("Moves the body so its lowest point is at z = 0").clicked() {
                            if let Some(Ok(info)) = self.stl_infos.get(sel) {
                                let dz = geometry::z_offset_to_ground(info, 0.0);
                                self.ext.body_xf[sel].translate[2] += dz;
                                changed = true;
                            }
                        }
                        if ui.button("Reset placement").clicked() {
                            self.ext.body_xf[sel] = BodyXf::default();
                            changed = true;
                        }
                    });
                    ui.weak("Rotation is about the body's own centre (x, then y, then z), then the move is applied.");
                    if changed {
                        self.reload_stls();
                    }
                });

                theme::card(ui, "Geometry checks", |ui| {
                    match self.combined() {
                        Some(i) => {
                            let s = i.size();
                            ui.label(format!("Together: {:.3} × {:.3} × {:.3} m   ·   {} triangles", s[0], s[1], s[2], i.triangles));
                            ui.label(format!("Surface {:.3} m²   ·   frontal area (along x) {:.3} m²", i.area, i.proj_area[0]));
                            if i.open_edges > 0 {
                                ui.colored_label(BAD, format!("Not watertight: {} open edges. Repair the STL (snappyHexMesh needs closed surfaces).", i.open_edges));
                            } else if i.nonmanifold_edges > 0 {
                                ui.colored_label(WARN, format!("{} edges are shared by more than two triangles. Meshing may fail.", i.nonmanifold_edges));
                            } else {
                                ui.colored_label(GOOD, "All surfaces are closed ✔");
                            }
                            let ext = i.max_extent();
                            if ext > 200.0 {
                                ui.colored_label(WARN, format!("Geometry is {ext:.0} m long. Is the STL in millimetres? Pick the right units."));
                            } else if ext < 0.005 {
                                ui.colored_label(WARN, format!("Geometry is only {ext:.4} m long. Check the STL units."));
                            }
                        }
                        None => {
                            ui.label("Add a valid STL body to see its checks.");
                        }
                    }
                });
            });
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.checkbox(&mut self.viewer.wire, "Wireframe");
                ui.checkbox(&mut self.viewer.show_box, "Show fluid domain");
                if ui.button("Reset view").clicked() {
                    self.viewer.reset();
                }
                ui.weak("Drag = rotate · right-drag = move · scroll = zoom · double-click = reset");
            });
            let dom = self.combined().map(|i| {
                let d = external::domain(&i, &self.ext);
                (d.min, d.max)
            });
            self.viewer.draw(ui, &self.body_tris, self.selected_body, dom);
        });
    }
}
