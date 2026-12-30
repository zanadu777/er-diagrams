use crate::diagram::{DependencyDepth, Diagram, Relationship, Table, models::Schema};
use eframe::egui;
use std::{collections::HashMap, sync::Arc};

type Groups = (Vec<Vec<u64>>, Vec<u64>);

pub struct GraphCache {
    tables: Vec<Table>,
    links: Vec<Relationship>,
    pub depths: HashMap<u64, DependencyDepth>,
    pub islands: Vec<Vec<u64>>,
    pub disconnected: Vec<u64>,
    pub cycles: HashMap<Vec<u64>, Arc<Groups>>,
    pub rows: Vec<logical_grid::Row>,
}

impl GraphCache {
    pub fn get(
        ctx: &egui::Context,
        id: egui::Id,
        tables: &[Table],
        links: &[Relationship],
    ) -> Arc<Self> {
        let cached = ctx.data_mut(|data| data.get_temp::<Arc<Self>>(id));
        if let Some(cached) = cached.filter(|cached| cached.matches(tables, links)) {
            return cached;
        }
        let mut diagram = Diagram::new();
        diagram.tables = tables
            .iter()
            .map(|table| Table {
                id: table.id,
                name: table.name.clone(),
                schema_name: table.schema_name.clone(),
                x: 0.0,
                y: 0.0,
                header_color: table.header_color,
                is_lookup: false,
                is_subtype: false,
                is_join: false,
                sync_key: false,
                specified_values: false,
                lookup_rows: Vec::new(),
                identity_overrides: Default::default(),
                row_version_columns: Default::default(),
                native: None,
                columns: table
                    .columns
                    .iter()
                    .map(|column| crate::diagram::Column {
                        id: column.id,
                        name: String::new(),
                        data_type: String::new(),
                        length: None,
                        primary_key: column.primary_key,
                        nullable: false,
                    })
                    .collect(),
            })
            .collect();
        diagram.relationships = links
            .iter()
            .map(|link| Relationship {
                id: link.id,
                from_table: link.from_table,
                from_column: link.from_column,
                to_table: link.to_table,
                to_column: link.to_column,
                foreign_key: None,
            })
            .collect();
        let depths = diagram.dependency_depths();
        let rows = super::logical_grid::rows(&diagram);
        let schema = Schema {
            tables: diagram.tables,
            relationships: diagram.relationships,
            procedures: Vec::new(), functions: Vec::new(), sequences: Vec::new(), synonyms: Vec::new(), catalog: Default::default(), views: vec![],
            island_names: vec![],
            refresh_baseline: None,
        };
        let (islands, disconnected) = schema.decomposition();
        let cycles = islands
            .iter()
            .map(|members| (members.clone(), Arc::new(schema.cycle_groups(members))))
            .collect();
        let cache = Arc::new(Self {
            tables: schema.tables,
            links: schema.relationships,
            depths,
            rows,
            islands,
            disconnected,
            cycles,
        });
        ctx.data_mut(|data| data.insert_temp(id, cache.clone()));
        cache
    }

    pub fn cycle_groups(self: &Arc<Self>, ctx: &egui::Context, members: &[u64]) -> Arc<Groups> {
        if let Some(groups) = self.cycles.get(members) {
            return groups.clone();
        }
        // A selected island can outlive a topology edit that splits or merges it.
        let id = egui::Id::unique("selected_cycle_groups");
        let cached =
            ctx.data_mut(|data| data.get_temp::<Arc<(Arc<Self>, Vec<u64>, Arc<Groups>)>>(id));
        if let Some(cached) =
            cached.filter(|cached| Arc::ptr_eq(self, &cached.0) && cached.1 == members)
        {
            return cached.2.clone();
        }
        let schema = Schema {
            tables: self.tables.clone(),
            relationships: self.links.clone(),
            procedures: Vec::new(), functions: Vec::new(), sequences: Vec::new(), synonyms: Vec::new(), catalog: Default::default(), views: vec![],
            island_names: vec![],
            refresh_baseline: None,
        };
        let groups = Arc::new(schema.cycle_groups(members));
        ctx.data_mut(|data| {
            data.insert_temp(
                id,
                Arc::new((self.clone(), members.to_vec(), groups.clone())),
            )
        });
        groups
    }

    fn matches(&self, tables: &[Table], links: &[Relationship]) -> bool {
        self.tables.len() == tables.len()
            && self.links.len() == links.len()
            && self.tables.iter().zip(tables).all(|(old, table)| {
                old.id == table.id
                    && old.name == table.name
                    && old.schema_name == table.schema_name
                    && old.columns.len() == table.columns.len()
                    && old.columns.iter().zip(&table.columns).all(|(old, column)| {
                        old.id == column.id && old.primary_key == column.primary_key
                    })
            })
            && self.links.iter().zip(links).all(|(old, link)| {
                old.id == link.id
                    && old.from_table == link.from_table
                    && old.to_table == link.to_table
                    && old.from_column == link.from_column
                    && old.to_column == link.to_column
            })
    }
}
