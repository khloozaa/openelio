//! Elio AI: a local engineering assistant. It runs on explicit rules (no cloud, no guessing):
//! it proposes setup changes for review, explains the case, diagnoses errors, judges convergence,
//! reads mesh reports and results, and drafts the methodology text.
use super::*;
use openelio::elio::Finding;
use openelio::physics::Level as L;

/// One finding as a coloured block: title, explanation, suggested fix.
pub(crate) fn show_finding(ui: &mut egui::Ui, f: &Finding) {
    let (mark, color) = match f.level {
        L::Error => ("✖", BAD),
        L::Warning => ("⚠", WARN),
        L::Info => ("●", Color32::from_rgb(140, 170, 210)),
    };
    ui.horizontal_wrapped(|ui| {
        ui.colored_label(color, mark);
        ui.label(RichText::new(&f.title).strong());
    });
    if !f.explanation.is_empty() {
        ui.label(&f.explanation);
    }
    if !f.fix.is_empty() {
        ui.label(RichText::new(format!("Fix: {}", f.fix)).color(ACCENT));
    }
    ui.add_space(4.0);
}

impl App {
    pub(crate) fn elio_tab(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("elio_side").min_width(400.0).default_width(430.0).show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.add_space(4.0);
                theme::card(ui, "Ask Elio to set up the case", |ui| {
                    ui.weak("Elio understands short requests about the fluid, speed, angle, model, time mode, ground, mesh level, layers and cores. Nothing changes until you press Apply.");
                    ui.add(egui::TextEdit::multiline(&mut self.elio_request).desired_rows(3).desired_width(f32::INFINITY).hint_text("e.g. Create a simulation using water with an inlet velocity of 1 m/s"));
                    ui.horizontal_wrapped(|ui| {
                        for ex in ["water at 2 m/s", "transient k-epsilon with 4 cores", "angle of attack 5 degrees", "add a moving road", "finer mesh with 3 layers"] {
                            if ui.small_button(ex).clicked() {
                                self.elio_request = ex.to_string();
                            }
                        }
                    });
                    if theme::primary_button(ui, "Propose changes", !self.elio_request.trim().is_empty()) {
                        self.proposal = Some(elio::propose(&self.elio_request, &self.ext));
                    }
                });

                if let Some(p) = self.proposal.clone() {
                    theme::card(ui, "Proposed changes (review before applying)", |ui| {
                        if p.changes.is_empty() {
                            ui.label("No changes.");
                        }
                        for c in &p.changes {
                            ui.horizontal_wrapped(|ui| {
                                if c.physical {
                                    ui.colored_label(WARN, "⚠");
                                }
                                ui.label(RichText::new(&c.what).strong());
                                ui.label(format!("{}   >>   {}", c.from, c.to));
                            });
                        }
                        for n in &p.notes {
                            ui.weak(n);
                        }
                        ui.horizontal(|ui| {
                            if ui.add_enabled(!p.changes.is_empty(), egui::Button::new("Apply")).clicked() {
                                self.undo.push(self.ext.clone());
                                self.ext = p.new_settings.clone();
                                self.proposal = None;
                                self.set_status(format!("Applied {} change(s). Use Undo to go back.", p.changes.len()), GOOD);
                            }
                            if ui.button("Discard").clicked() {
                                self.proposal = None;
                            }
                        });
                    });
                }

                theme::card(ui, "History of changes", |ui| {
                    ui.label(format!("{} change(s) can be undone.", self.undo.len()));
                    if ui.add_enabled(!self.undo.is_empty(), egui::Button::new("Undo last applied change")).clicked() {
                        if let Some(prev) = self.undo.pop() {
                            self.ext = prev;
                            self.set_status("Undone", GOOD);
                        }
                    }
                });

                theme::card(ui, "About Elio", |ui| {
                    ui.weak("Elio runs on this computer using explicit engineering rules. It does not send your data anywhere and it never changes physical assumptions silently. A connection to a language model can be added later; every change would still go through this review step.");
                });
            });
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                let info = self.combined();

                theme::card(ui, "Explain this case", |ui| {
                    ui.label(elio::explain_case(info.as_ref(), self.stl_paths.len(), &self.ext, self.mesh_report.as_ref()));
                });

                theme::card(ui, "Diagnose the last run", |ui| {
                    let found = elio::diagnose_log(&self.log);
                    if self.log.is_empty() {
                        ui.label("No run yet.");
                    } else if found.is_empty() {
                        ui.colored_label(GOOD, "No known problems found in the log.");
                    }
                    for f in &found {
                        show_finding(ui, f);
                    }
                });

                theme::card(ui, "Convergence", |ui| {
                    let target = self.job_settings.as_ref().map_or(self.ext.residual_target, |s| s.residual_target).log10();
                    let trends = elio::analyze_residuals(&self.series, target);
                    if trends.is_empty() {
                        ui.label("Residuals appear here while a solver runs.");
                    } else {
                        show_finding(ui, &elio::overall_advice(&trends));
                        for t in &trends {
                            ui.label(format!("{}: {:.1} (dropped {:.1} orders): {}", t.field, t.last_log10, t.drop_orders, t.note));
                        }
                    }
                    if let Some(c) = &self.coeffs {
                        let q = analysis::series_quality(&c.cd);
                        ui.label(format!("Cd: {} (noise {:.2} %, trend {:+.2} %)", q.verdict.label(), 100.0 * q.rel_std, 100.0 * q.rel_drift));
                    }
                });

                theme::card(ui, "Mesh advisor", |ui| match self.mesh_report.clone() {
                    Some(r) => {
                        for f in elio::mesh_advice(&r) {
                            show_finding(ui, &f);
                        }
                    }
                    None => {
                        ui.label("Generate a mesh to get advice.");
                    }
                });

                theme::card(ui, "Interpret the results", |ui| match &info {
                    Some(i) => {
                        for l in elio::interpret_results(i, &self.ext, self.coeffs.as_ref()) {
                            ui.label(format!("• {l}"));
                        }
                    }
                    None => {
                        ui.label("Add a geometry first.");
                    }
                });

                theme::card(ui, "Methodology paragraph for a report", |ui| match &info {
                    Some(i) => {
                        let version = self.history.iter().find_map(|r| (!r.openfoam_version.is_empty()).then(|| r.openfoam_version.clone()));
                        let text = elio::methodology(i, self.stl_paths.len(), &self.ext, self.mesh_report.as_ref(), version.as_deref());
                        // read-only but selectable, so it can be copied into a report
                        ui.add(egui::TextEdit::multiline(&mut text.as_str()).desired_rows(8).desired_width(f32::INFINITY));
                        if ui.button("Save the full report (includes this text)").clicked() {
                            self.export_report();
                        }
                    }
                    None => {
                        ui.label("Add a geometry first.");
                    }
                });

                theme::card(ui, "What to try next", |ui| {
                    let has_mesh_study = self.study.as_ref().map_or(false, |s| s.param == Param::MeshLevel && s.rows.iter().filter(|r| r.cd.is_some()).count() >= 3);
                    for s in elio::suggest_experiments(&self.ext, has_mesh_study, self.coeffs.is_some()) {
                        ui.label(format!("• {s}"));
                    }
                });
            });
        });
    }
}
