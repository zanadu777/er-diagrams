use std::{collections::BTreeSet, sync::Arc};

use gridcraft_engine::{
    Session,
    core::{CellRef, Value},
    model::LineInfo,
};
use serde_json::json;

use super::{COLUMN_WIDTHS, HEADERS, Row, value};

pub fn export(session: &Session) -> Result<Vec<u8>, String> {
    let mut workbook = session
        .active()
        .ok_or("GridCraft lost the workbook.")?
        .wb
        .as_ref()
        .clone();
    let sheet = workbook
        .sheet_mut(0)
        .ok_or("GridCraft lost the worksheet.")?;
    sheet.name = "Logical grid".into();
    sheet.protection = None;
    sheet
        .tables
        .first_mut()
        .ok_or("GridCraft lost the formatted table.")?
        .filter_button = true;
    gridcraft_engine::io::save_bytes(&workbook, "logical-grid.xlsx")
        .map_err(|error| format!("Could not create Excel workbook: {error}"))
}

pub fn build(
    rows: &[Row],
    excluded: &[BTreeSet<String>; 6],
    sort: Option<(usize, bool)>,
    column_order: &[usize; 6],
    column_layout: &mut [Option<LineInfo>; 6],
) -> Result<Session, String> {
    if rows.len() >= gridcraft_engine::core::MAX_ROWS as usize {
        return Err("The logical grid exceeds the spreadsheet row limit.".into());
    }
    let mut visible: Vec<&Row> = rows
        .iter()
        .filter(|row| {
            (0..HEADERS.len()).all(|column| !excluded[column].contains(&value(row, column)))
        })
        .collect();
    if let Some((column, descending)) = sort {
        visible.sort_by(|a, b| {
            let order = match column {
                0 => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                1 => a.foreign_keys_out.cmp(&b.foreign_keys_out),
                2 => a.foreign_keys_in.cmp(&b.foreign_keys_in),
                3 => a.columns.cmp(&b.columns),
                4 => a.tables_in_key.cmp(&b.tables_in_key),
                5 => a.articulation_level.cmp(&b.articulation_level),
                _ => unreachable!("invalid logical grid column"),
            };
            if descending { order.reverse() } else { order }
        });
    }
    let mut session = Session::new();
    session.new_workbook();
    {
        let doc = session
            .active_mut()
            .ok_or("GridCraft did not create a workbook.")?;
        let workbook = Arc::make_mut(&mut doc.wb);
        let sheet = workbook
            .sheet_mut(0)
            .ok_or("GridCraft did not create a worksheet.")?;
        sheet.freeze = Some((1, 0));
        for (position, &column) in column_order.iter().enumerate() {
            sheet.set_value(
                CellRef::new(0, position as u32),
                Value::from(HEADERS[column]),
            );
        }
        for (index, row) in visible.iter().enumerate() {
            let values = [
                Value::from(row.name.clone()),
                Value::Number(row.foreign_keys_out as f64),
                Value::Number(row.foreign_keys_in as f64),
                Value::Number(row.columns as f64),
                Value::Number(row.tables_in_key as f64),
                Value::Number(row.articulation_level as f64),
            ];
            for (position, &column) in column_order.iter().enumerate() {
                sheet.set_value(
                    CellRef::new(index as u32 + 1, position as u32),
                    values[column].clone(),
                );
            }
        }
    }
    session
        .run(
            "insert.table",
            json!({"range": format!("A1:F{}", visible.len() + 1), "header": true}),
        )
        .map_err(|error| format!("Could not format the logical grid: {error}"))?;
    for (position, &column) in column_order.iter().enumerate() {
        let letter = char::from(b'A' + position as u8);
        session
            .run(
                "home.columnWidth",
                json!({"cols": format!("{letter}:{letter}"), "width": COLUMN_WIDTHS[column]}),
            )
            .map_err(|error| format!("Could not size the logical grid: {error}"))?;
    }
    {
        let doc = session.active_mut().ok_or("GridCraft lost the workbook.")?;
        let sheet = Arc::make_mut(&mut doc.wb)
            .sheet_mut(0)
            .ok_or("GridCraft lost the worksheet.")?;
        for (position, &column) in column_order.iter().enumerate() {
            if let Some(info) = &column_layout[column] {
                sheet.cols.insert(position as u32, info.clone());
            } else {
                column_layout[column] = sheet.cols.get(&(position as u32)).cloned();
            }
        }
        if let Some(table) = sheet.tables.first_mut() {
            table.filter_button = false;
        } else {
            return Err("GridCraft did not create the formatted table.".into());
        }
    }
    session
        .run("review.protectSheet", json!({"formatColumns": true}))
        .map_err(|error| format!("Could not protect the logical grid: {error}"))?;
    let doc = session.active_mut().ok_or("GridCraft lost the workbook.")?;
    doc.undo.clear();
    doc.redo.clear();
    Ok(session)
}
