use crate::diagram::{
    Table,
    models::{Schema, ViewIdentity},
};
use sqlparser::{
    ast::{
        BinaryOperator, Expr, JoinConstraint, JoinOperator, Query, Select, SetExpr,
        TableFactor, TableWithJoins, Visit, Visitor,
    },
};
use std::{collections::HashSet, ops::ControlFlow};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JoinExtraction {
    pub edges: Vec<JoinEdge>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct JoinEdge {
    pub from_table: u64,
    pub from_column: u64,
    pub to_table: u64,
    pub to_column: u64,
}

struct Binding<'a> {
    qualifiers: Vec<Vec<String>>,
    table: Option<&'a Table>,
}

struct Extractor<'a> {
    schema: &'a Schema,
    system: &'a dyn crate::dbms::Dialect,
    database: Option<&'a str>,
    current_view: ViewIdentity,
    ctes: Vec<HashSet<String>>,
    pending_views: Vec<ViewIdentity>,
    result: JoinExtraction,
}

fn identifier_value(ident: &sqlparser::ast::Ident, postgres: bool) -> String {
    if postgres && ident.quote_style.is_none() {
        ident.value.to_ascii_lowercase()
    } else {
        ident.value.clone()
    }
}

fn may_contain_where_join(expr: &Expr) -> bool {
    struct HasColumn(bool);
    impl Visitor for HasColumn {
        type Break = ();
        fn pre_visit_expr(&mut self, expr: &Expr) -> ControlFlow<()> {
            if matches!(expr, Expr::Identifier(_) | Expr::CompoundIdentifier(_)) {
                self.0 = true;
                return ControlFlow::Break(());
            }
            ControlFlow::Continue(())
        }
    }
    fn has_column(expr: &Expr) -> bool {
        let mut visitor = HasColumn(false);
        let _ = expr.visit(&mut visitor);
        visitor.0
    }
    match expr {
        Expr::Nested(inner) => may_contain_where_join(inner),
        Expr::BinaryOp { left, op: BinaryOperator::And | BinaryOperator::Or, right } =>
            may_contain_where_join(left) || may_contain_where_join(right),
        Expr::BinaryOp { left, right, .. } => has_column(left) && has_column(right),
        _ => false,
    }
}

impl<'a> Extractor<'a> {
    fn warn(&mut self, message: impl AsRef<str>) {
        self.result
            .warnings
            .push(format!("{}: {}", self.current_view.name, message.as_ref()));
    }

    fn source(&mut self, factor: &TableFactor, bindings: &mut Vec<Binding<'a>>) {
        match factor {
            TableFactor::Table {
                name,
                alias,
                args: None,
                ..
            } => {
                let parts = if self.system.dbms() == crate::diagram::models::Dbms::PostgreSql {
                    crate::ddl::view_sql::postgres_object_parts(name)
                } else {
                    super::view_diagram::object_parts(name)
                };
                let Some(mut parts) = parts else {
                    self.warn(format!("Unsupported dynamic table source {name}."));
                    bindings.push(Binding {
                        qualifiers: Vec::new(),
                        table: None,
                    });
                    return;
                };
                let postgres = self.system.dbms() == crate::diagram::models::Dbms::PostgreSql;
                let qualifiers = if let Some(alias) = alias {
                    vec![vec![identifier_value(&alias.name, postgres)]]
                } else {
                    vec![parts.clone(), vec![parts.last().cloned().unwrap_or_default()]]
                };
                if alias.as_ref().is_some_and(|a| !a.columns.is_empty()) {
                    self.warn(format!("Column aliases on source {name} are unsupported."));
                    bindings.push(Binding {
                        qualifiers,
                        table: None,
                    });
                    return;
                }
                if parts.len() == 1
                    && self
                        .ctes
                        .iter()
                        .rev()
                        .any(|scope| scope.contains(&parts[0].to_lowercase()))
                {
                    self.warn(format!(
                        "CTE source {name} cannot be mapped to base-table columns."
                    ));
                    bindings.push(Binding {
                        qualifiers,
                        table: None,
                    });
                    return;
                }
                if parts.len() == 3 && self.system.schema_qualified_tables() {
                    if !self
                        .database
                        .is_some_and(|db| db.eq_ignore_ascii_case(&parts[0]))
                    {
                        self.warn(format!("Source {name} is outside the known database."));
                        bindings.push(Binding {
                            qualifiers,
                            table: None,
                        });
                        return;
                    }
                    parts.remove(0);
                } else if parts.len() == 2
                    && self.system.implicit_qualifier().is_some_and(|qualifier| parts[0].eq_ignore_ascii_case(qualifier))
                {
                    parts.remove(0);
                } else if parts.len() > 2 || (parts.len() == 2 && !self.system.schema_qualified_tables()) {
                    self.warn(format!("Source {name} is outside the known database."));
                    bindings.push(Binding {
                        qualifiers,
                        table: None,
                    });
                    return;
                }
                let candidates = if let (1, Some(default)) = (parts.len(), self.system.default_schema()) {
                    let namespace = super::view_diagram::view_namespace(&self.current_view, self.system, default);
                    vec![vec![namespace.to_owned(), parts[0].clone()], vec![default.to_owned(), parts[0].clone()]]
                } else {
                    vec![parts.clone()]
                };
                for key in candidates {
                    let tables: Vec<_> = self.schema.tables.iter()
                        .filter(|table| super::view_diagram::table_matches_parts(table, &key, self.system)).collect();
                    let views: Vec<_> = self.schema.views.iter()
                        .filter(|view| super::view_diagram::view_matches_parts(view, &key, self.system)).collect();
                    if tables.len() + views.len() > 1 {
                        self.warn(format!("Source {name} is ambiguous in the schema snapshot."));
                        bindings.push(Binding { qualifiers, table: None });
                        return;
                    }
                    if let Some(table) = tables.first() {
                        bindings.push(Binding { qualifiers, table: Some(table) });
                        return;
                    }
                    if let Some(view) = views.first() {
                        self.pending_views.push(view.identity());
                        self.warn(format!("View source {name} has no resolved column lineage; its own joins will be examined."));
                        bindings.push(Binding { qualifiers, table: None });
                        return;
                    }
                }
                self.warn(format!("Source {name} is missing in the schema snapshot."));
                bindings.push(Binding { qualifiers, table: None });
            }
            TableFactor::NestedJoin {
                table_with_joins,
                alias,
            } => {
                let mut nested = Vec::new();
                self.table_joins(table_with_joins, &mut nested);
                if let Some(alias) = alias {
                    self.warn(format!(
                        "Aliased nested join {} cannot be mapped to base-table columns.",
                        alias.name
                    ));
                    bindings.push(Binding {
                        qualifiers: vec![vec![alias.name.value.clone()]],
                        table: None,
                    });
                } else {
                    bindings.extend(nested);
                }
            }
            TableFactor::Derived { alias, .. } => {
                self.warn(format!(
                    "Derived source {factor} cannot be mapped to base-table columns."
                ));
                bindings.push(Binding {
                    qualifiers: alias.iter().map(|a| vec![a.name.value.clone()]).collect(),
                    table: None,
                });
            }
            _ => {
                self.warn(format!("Unsupported table source {factor}."));
                bindings.push(Binding {
                    qualifiers: Vec::new(),
                    table: None,
                });
            }
        }
    }

    fn column(&self, expr: &Expr, bindings: &[Binding<'a>]) -> Result<(u64, u64), String> {
        let postgres = self.system.dbms() == crate::diagram::models::Dbms::PostgreSql;
        let parts: Vec<String> = match expr {
            Expr::Identifier(id) => vec![identifier_value(id, postgres)],
            Expr::CompoundIdentifier(ids) => ids.iter().map(|id| identifier_value(id, postgres)).collect(),
            Expr::Nested(inner) => return self.column(inner, bindings),
            _ => return Err(format!("Not a direct column reference: {expr}")),
        };
        let Some((column, qualifier)) = parts.split_last() else {
            return Err(format!("Invalid column {expr}"));
        };
        if !qualifier.is_empty()
            && bindings
                .iter()
                .any(|b| b.table.is_none() && b.qualifiers.is_empty())
        {
            return Err(format!(
                "Cannot disambiguate {expr} against an unsupported source"
            ));
        }
        let selected: Vec<_> = bindings
            .iter()
            .filter(|b| {
                qualifier.is_empty()
                    || b.qualifiers
                        .iter()
                        .any(|q| q.len() == qualifier.len()
                            && q.iter().zip(qualifier).all(|(a, b)| if postgres { a == b } else { a.eq_ignore_ascii_case(b) }))
            })
            .collect();
        if selected.is_empty() || selected.iter().any(|b| b.table.is_none()) {
            return Err(format!("Unresolved or ambiguous column {expr}"));
        }
        // A qualified name must identify a single table instance even if only one
        // of the identically named instances has the requested column.
        if !qualifier.is_empty() && selected.len() != 1 {
            return Err(format!("Ambiguous qualifier in {expr}"));
        }
        let columns: Vec<_> = selected
            .iter()
            .flat_map(|binding| {
                let table = binding.table.expect("checked above");
                table
                    .columns
                    .iter()
                    .filter(move |c| if postgres { c.name == *column } else { c.name.eq_ignore_ascii_case(column) })
                    .map(move |c| (table.id, c.id))
            })
            .collect();
        match columns.as_slice() {
            [column] => Ok(*column),
            _ => Err(format!("Unresolved or ambiguous column {expr}")),
        }
    }

    fn predicate(&mut self, expr: &Expr, bindings: &[Binding<'a>]) {
        match expr {
            Expr::Nested(inner) => self.predicate(inner, bindings),
            Expr::BinaryOp {
                left,
                op: BinaryOperator::And,
                right,
            } => {
                self.predicate(left, bindings);
                self.predicate(right, bindings);
            }
            Expr::BinaryOp {
                left,
                op: BinaryOperator::Eq,
                right,
            } => match (self.column(left, bindings), self.column(right, bindings)) {
                (Ok((from_table, from_column)), Ok((to_table, to_column)))
                    if from_table != to_table =>
                {
                    let edge = JoinEdge {
                        from_table,
                        from_column,
                        to_table,
                        to_column,
                    };
                    let reverse = JoinEdge {
                        from_table: to_table,
                        from_column: to_column,
                        to_table: from_table,
                        to_column: from_column,
                    };
                    if !self.result.edges.contains(&edge) && !self.result.edges.contains(&reverse) {
                        self.result.edges.push(edge);
                    }
                }
                (Ok(_), Ok(_)) => {
                    self.warn(format!("Same-table/self join or predicate omitted: {expr}"))
                }
                (left, right) => self.warn(format!(
                    "Unsupported or unresolved ON predicate {expr}: {}; {}",
                    left.err().unwrap_or_default(),
                    right.err().unwrap_or_default()
                )),
            },
            _ => self.warn(format!("Unsupported ON predicate omitted: {expr}")),
        }
    }

    fn table_joins(&mut self, from: &TableWithJoins, bindings: &mut Vec<Binding<'a>>) {
        self.source(&from.relation, bindings);
        for join in &from.joins {
            self.source(&join.relation, bindings);
            let constraint = match &join.join_operator {
                JoinOperator::Join(c)
                | JoinOperator::Inner(c)
                | JoinOperator::Left(c)
                | JoinOperator::LeftOuter(c)
                | JoinOperator::Right(c)
                | JoinOperator::RightOuter(c)
                | JoinOperator::FullOuter(c)
                | JoinOperator::CrossJoin(c) => Some(c),
                _ => None,
            };
            match constraint {
                Some(JoinConstraint::On(expr)) => self.predicate(expr, bindings),
                Some(JoinConstraint::None)
                    if matches!(join.join_operator, JoinOperator::CrossJoin(_)) => {}
                Some(other) => {
                    self.warn(format!("Unsupported join constraint {other:?} in {join}."))
                }
                None => self.warn(format!("Unsupported join operator: {join}")),
            }
        }
    }

    fn select(&mut self, select: &Select) {
        for from in &select.from {
            self.table_joins(from, &mut Vec::new());
        }
        if let Some(expr) = &select.selection && may_contain_where_join(expr) {
            self.warn(format!("WHERE predicate not inspected for joins: {expr}"));
        }
    }

    fn set_expr(&mut self, body: &SetExpr) {
        match body {
            SetExpr::Select(select) => self.select(select),
            SetExpr::SetOperation { left, right, .. } => {
                self.set_expr(left);
                self.set_expr(right);
            }
            SetExpr::Query(_) => {}
            other => self.warn(format!("Unsupported query body: {other}")),
        }
    }
}

impl Visitor for Extractor<'_> {
    type Break = ();
    fn pre_visit_query(&mut self, query: &Query) -> ControlFlow<()> {
        self.ctes.push(
            query
                .with
                .iter()
                .flat_map(|w| &w.cte_tables)
                .map(|cte| cte.alias.name.value.to_lowercase())
                .collect(),
        );
        self.set_expr(&query.body);
        ControlFlow::Continue(())
    }
    fn post_visit_query(&mut self, _: &Query) -> ControlFlow<()> {
        self.ctes.pop();
        ControlFlow::Continue(())
    }
}

/// Extract direct ON-clause column equalities from a saved view and its dependencies.
/// Edges are undirected for deduplication, but retain the first SQL operand order.
pub fn extract(
    schema: &Schema,
    view_name: &str,
    system: &dyn crate::dbms::Dialect,
    database: Option<&str>,
) -> Result<JoinExtraction, String> {
    extract_identity(schema, &ViewIdentity { schema_name: None, name: view_name.into() }, system, database)
}

pub fn extract_identity(
    schema: &Schema,
    identity: &ViewIdentity,
    system: &dyn crate::dbms::Dialect,
    database: Option<&str>,
) -> Result<JoinExtraction, String> {
    super::view_diagram::find_view(schema, identity)?;
    let mut extractor = Extractor {
        schema,
        system,
        database,
        current_view: identity.clone(),
        ctes: Vec::new(),
        pending_views: vec![identity.clone()],
        result: JoinExtraction::default(),
    };
    let mut seen = HashSet::new();
    while let Some(identity) = extractor.pending_views.pop() {
        if !seen.insert(identity.clone()) {
            continue;
        }
        let view = super::view_diagram::find_view(schema, &identity)?;
        let name = view.qualified_name();
        extractor.current_view = identity;
        let Some(sql) = view.definition.as_deref() else {
            if seen.len() == 1 {
                return Err(format!("The definition of view '{name}' is inaccessible."));
            }
            extractor.warn("View definition is inaccessible.");
            continue;
        };
        match super::view_diagram::parse_view_query(sql, system) {
            Ok(query) => {
                let _ = query.visit(&mut extractor);
            }
            Err(error) if seen.len() == 1 => return Err(format!("{name}: {error}")),
            Err(error) => extractor.warn(format!("Could not inspect nested view: {error}")),
        }
    }
    Ok(extractor.result)
}
