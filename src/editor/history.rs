use super::*;

#[derive(Clone)]
pub struct Snapshot {
    pub diagram: Diagram,
    pub selected: HashSet<u64>,
}

impl Snapshot {
    pub fn new(editor: &Editor) -> Self {
        Self {
            diagram: editor.diagram.clone(),
            selected: editor.selected_tables.clone(),
        }
    }

    pub fn same_content(&self, diagram: &Diagram) -> bool {
        same_diagram_content(&self.diagram, diagram)
    }
}

pub fn same_diagram_content(a: &Diagram, b: &Diagram) -> bool {
    a.next_id == b.next_id && a.notation == b.notation
        && a.connection_style == b.connection_style && a.tables == b.tables
        && a.relationships == b.relationships
        && a.design_model == b.design_model
        && models_same_content(&a.models, &b.models)
        && a.columnar_positions == b.columnar_positions
}

pub fn models_same_content(a: &[crate::diagram::models::ImportedModels], b: &[crate::diagram::models::ImportedModels]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| {
        a.name == b.name && a.logical == b.logical
            && a.physical_models.len() == b.physical_models.len()
            && a.physical_models.iter().zip(&b.physical_models).all(|(a, b)| {
                a.dbms == b.dbms && a.schema == b.schema && a.actuals == b.actuals
                    && a.database_creation == b.database_creation
                    && a.database_properties == b.database_properties
                    && a.presentation.notation == b.presentation.notation
                    && a.presentation.connection_style == b.presentation.connection_style
                    && a.presentation.logical_table_sources == b.presentation.logical_table_sources
            })
    })
}

#[derive(Default)]
pub struct History {
    pub current: Option<Snapshot>,
    pub undo: Vec<Snapshot>,
    pub redo: Vec<Snapshot>,
    pub group: Option<egui::Id>,
}

impl Editor {
    pub fn reset_history(&mut self) {
        self.history = History {
            current: Some(Snapshot::new(self)),
            ..Default::default()
        };
    }

    pub fn record_history(&mut self, group: Option<egui::Id>) {
        if let Some(previous) = &mut self.history.current {
            if previous.same_content(&self.diagram) {
                previous.selected = self.selected_tables.clone();
                if group.is_none() {
                    self.history.group = None;
                }
                return;
            }
        }
        let snapshot = Snapshot::new(self);
        if let Some(previous) = self.history.current.take() {
            if group.is_none() || self.history.group != group {
                self.history.undo.push(previous);
            }
            self.history.redo.clear();
            self.history.group = group;
        }
        self.history.current = Some(snapshot);
    }

    pub fn capture_history(&mut self, ctx: &egui::Context) {
        let group = if ctx.egui_wants_keyboard_input() {
            ctx.memory(|memory| memory.focused())
        } else if ctx.input(|input| input.pointer.any_down())
            || (self.history.group == Some(egui::Id::unique("diagram_history_pointer"))
                && ctx.input(|input| input.pointer.any_released()))
        {
            Some(egui::Id::unique("diagram_history_pointer"))
        } else {
            None
        };
        self.record_history(group);
    }

    pub fn capture_toolbar_edit(&mut self) {
        if self
            .history
            .current
            .as_ref()
            .is_some_and(|snapshot| !snapshot.same_content(&self.diagram))
        {
            self.record_history(None);
        }
    }

    pub fn history_available(&self) -> bool {
        self.import_preview.is_none()
            && self.database_preview.is_none()
            && !self.server.settings_open
            && !self.server.connection_open
            && !self.explorer.has_pending_dialog()
            && self.explorer.worker.is_none()
            && self.explorer.table_script.is_none()
            && self.explorer.key_script.is_none()
            && self.explorer.creation_recovery.is_none()
            && self.pending_delete.is_none()
            && self.pending_diagram_action.is_none()
            && self.error.is_none()
            && match self.active_tab {
                DesignTab::Physical(model, physical) => self.physical_editors.get(&(model, physical))
                    .is_none_or(|child| child.pending_delete.is_none()),
                DesignTab::PhysicalColumnar(model, physical) => self.physical_columnar_editors.get(&(model, physical))
                    .is_none_or(|child| child.pending_delete.is_none()),
                _ => true,
            }
    }
}

impl Editor {
    pub fn restore_snapshot(&mut self, snapshot: Snapshot) {
        let structure_changed = self.diagram.models.len() != snapshot.diagram.models.len()
            || self.diagram.models.iter().any(|model| {
                snapshot.diagram.models.iter()
                    .find(|candidate| candidate.name == model.name)
                    .is_some_and(|candidate| {
                        candidate.physical_models.len() != model.physical_models.len()
                    })
            });
        if structure_changed {
            let old = &self.diagram.models;
            let new = &snapshot.diagram.models;
            let remap = |index: usize| {
                let name = &old.get(index)?.name;
                if old.iter().filter(|model| &model.name == name).count() != 1
                    || new.iter().filter(|model| &model.name == name).count() != 1 {
                    return None;
                }
                new.iter().position(|model| &model.name == name)
            };
            let remap_physical = |model: usize, physical: usize| {
                let new_model = remap(model)?;
                let old_model = old.get(model)?;
                let old_physical = old_model.physical_models.get(physical)?;
                let new_model_ref = new.get(new_model)?;
                let actuals_match = |candidate: &crate::diagram::models::PhysicalModel| {
                    candidate.actuals.len() == old_physical.actuals.len()
                        && old_physical.actuals.iter().all(|actual| {
                            candidate.actuals.iter().any(|other| other.source == actual.source)
                        })
                };
                let candidates: Vec<_> = new_model_ref.physical_models.iter().enumerate()
                    .filter(|(_, candidate)| candidate.dbms == old_physical.dbms)
                    .collect();
                let new_physical = if old_physical.dbms.is_some() && candidates.len() == 1 {
                    candidates[0].0
                } else {
                    let matching: Vec<_> = candidates.into_iter()
                        .filter(|(_, candidate)| actuals_match(candidate))
                        .collect();
                    if matching.len() == 1 {
                        matching[0].0
                    } else if old_model.physical_models.len() == new_model_ref.physical_models.len()
                        && new_model_ref.physical_models.get(physical)
                            .is_some_and(|candidate| candidate.dbms == old_physical.dbms
                                && actuals_match(candidate))
                    {
                        physical
                    } else {
                        return None;
                    }
                };
                Some((new_model, new_physical))
            };
            self.physical_editors = std::mem::take(&mut self.physical_editors).into_iter()
                .filter_map(|((model, physical), editor)| {
                    remap_physical(model, physical).map(|key| (key, editor))
                }).collect();
            self.physical_columnar_editors = std::mem::take(&mut self.physical_columnar_editors).into_iter()
                .filter_map(|((model, physical), editor)| {
                    remap_physical(model, physical).map(|key| (key, editor))
                }).collect();
            let remap_tab = |tab| match tab {
                DesignTab::Physical(model, physical) => remap_physical(model, physical)
                    .map(|(model, physical)| DesignTab::Physical(model, physical)),
                DesignTab::PhysicalColumnar(model, physical) => remap_physical(model, physical)
                    .map(|(model, physical)| DesignTab::PhysicalColumnar(model, physical)),
                other => Some(other),
            };
            let active = remap_tab(self.active_tab);
            self.pinned_tabs = self.pinned_tabs.iter().filter_map(|tab| remap_tab(*tab)).collect();
            for tab in &mut self.queries.tabs { tab.model = tab.model.and_then(remap); }
            for view in self.view_diagrams.values_mut() {
                if let Some(target) = &mut view.target {
                    let mut remove_target = false;
                    let old_model = target.model;
                    if let Some(model) = remap(old_model) {
                        target.model = model;
                        match &mut target.kind {
                            super::explorer::ModelKind::Physical(physical) => {
                                if let Some((_, mapped)) = remap_physical(old_model, *physical) {
                                    *physical = mapped;
                                } else {
                                    remove_target = true;
                                }
                            }
                            super::explorer::ModelKind::Actual(source) => {
                                remove_target = !new.get(model)
                                    .is_some_and(|model| model.has_source(source));
                            }
                            super::explorer::ModelKind::Logical => {}
                        }
                    } else {
                        remove_target = true;
                    }
                    if remove_target {
                        view.target = None;
                        view.target_definition = None;
                    }
                }
            }
            if let Some(tab) = active { self.active_tab = tab; } else { self.select_open_tab(); }
            self.clear_explorer_selection();
            self.explorer.rename = None;
            self.explorer.live.clear();
            self.explorer.refresh_errors.clear();
            self.explorer.pending_refresh.clear();
            self.explorer.remembered_connections.clear();
            self.explorer.model_refresh_requested = None;
        }
        let view = self.diagram.view;
        let physical_views: Vec<Vec<_>> = self.diagram.models.iter().map(|model| {
            model.physical_models.iter().map(|physical| (physical.presentation.view, physical.presentation.columnar_view)).collect()
        }).collect();
        self.diagram = snapshot.diagram;
        if !structure_changed {
            for (model, views) in self.diagram.models.iter_mut().zip(physical_views) {
                for (physical, (view, columnar_view)) in model.physical_models.iter_mut().zip(views) {
                    physical.presentation.view = view;
                    physical.presentation.columnar_view = columnar_view;
                }
            }
        }
        self.clear_column_selection();
        self.column_drag = None;
        self.selected_relationship = None;
        self.diagram.view = view;
        self.selected_tables = snapshot.selected;
        self.selected_tables
            .retain(|id| self.diagram.tables.iter().any(|table| table.id == *id));
        self.selected = if self.selected_tables.len() == 1 {
            self.selected_tables.iter().next().copied()
        } else {
            None
        };
        self.selection_start = None;
        self.link_source = None;
        self.hand_dragging = false;
        self.relationship_source = None;
        self.relationship_target_table = None;
        self.relationship_target_column = None;
        self.history.current = Some(Snapshot::new(self));
        self.history.group = None;
    }

    pub fn undo(&mut self) {
        self.record_history(None);
        if let Some(snapshot) = self.history.undo.pop() {
            self.history.redo.push(Snapshot::new(self));
            self.restore_snapshot(snapshot);
        }
    }

    pub fn redo(&mut self) {
        self.record_history(None);
        if let Some(snapshot) = self.history.redo.pop() {
            self.history.undo.push(Snapshot::new(self));
            self.restore_snapshot(snapshot);
        }
    }

    pub fn history_buttons(&mut self, ui: &mut egui::Ui) {
        let (undo, redo) = self.history_controls(ui);
        if undo { self.undo(); }
        if redo { self.redo(); }
    }

    pub fn history_controls(&self, ui: &mut egui::Ui) -> (bool, bool) {
        let available = self.history_available();
        let undo = ui
            .add_enabled(
                available && !self.history.undo.is_empty(),
                egui::Button::new("Undo"),
            )
            .on_hover_text("Undo (Ctrl+Z)")
            .clicked();
        let redo = ui
            .add_enabled(
                available && !self.history.redo.is_empty(),
                egui::Button::new("Redo"),
            )
            .on_hover_text("Redo (Ctrl+Y or Ctrl+Shift+Z)")
            .clicked();
        (undo, redo)
    }

    pub fn history_shortcuts(&mut self, ctx: &egui::Context) {
        if !self.history_available()
            || ctx.egui_wants_keyboard_input()
            || ctx.input(|input| input.pointer.any_down())
        {
            return;
        }
        let (undo, redo) = ctx.input_mut(|input| {
            let redo = input.consume_key(
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                egui::Key::Z,
            ) || input.consume_key(egui::Modifiers::COMMAND, egui::Key::Y);
            let undo = input.consume_key(egui::Modifiers::COMMAND, egui::Key::Z);
            (undo, redo)
        });
        if redo {
            self.redo();
            ctx.request_repaint();
        } else if undo {
            self.undo();
            ctx.request_repaint();
        }
    }
}
