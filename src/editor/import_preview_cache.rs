use crate::import::{
    csv::InferredTable,
    plan::{ImportPlan, InferredLink},
    ImportPreview,
};
use eframe::egui;
use std::sync::Arc;

pub struct ImportPreviewCache {
    tables: Vec<InferredTable>,
    selected: Vec<bool>,
    links: Vec<InferredLink>,
    case_sensitive_names: bool,
    pub summary: Result<(usize, usize), String>,
}

impl ImportPreviewCache {
    pub fn table(ctx: &egui::Context, table: &InferredTable) -> Arc<Self> {
        Self::get(
            ctx,
            egui::Id::unique("table_import_summary"),
            std::slice::from_ref(table),
            &[],
            &[],
            false,
            || table.plan(),
        )
    }

    pub fn database(ctx: &egui::Context, preview: &ImportPreview) -> Arc<Self> {
        Self::get(
            ctx,
            egui::Id::unique("database_import_summary"),
            &preview.tables,
            &preview.selected,
            &preview.links,
            preview.case_sensitive_names,
            || preview.plan(),
        )
    }

    fn get(
        ctx: &egui::Context,
        id: egui::Id,
        tables: &[InferredTable],
        selected: &[bool],
        links: &[InferredLink],
        case_sensitive_names: bool,
        plan: impl FnOnce() -> Result<ImportPlan, String>,
    ) -> Arc<Self> {
        let cached = ctx.data_mut(|data| data.get_temp::<Arc<Self>>(id));
        if let Some(cached) = cached.filter(|cached| {
            cached.tables == tables && cached.selected == selected && cached.links == links
                && cached.case_sensitive_names == case_sensitive_names
        }) {
            return cached;
        }
        let summary = plan().map(|plan| (plan.tables.len(), plan.links.len()));
        let cached = Arc::new(Self {
            tables: tables.to_vec(),
            selected: selected.to_vec(),
            links: links.to_vec(),
            case_sensitive_names,
            summary,
        });
        ctx.data_mut(|data| data.insert_temp(id, cached.clone()));
        cached
    }
}
