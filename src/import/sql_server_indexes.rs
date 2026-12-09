use super::{Connection, number, text};
use crate::ddl::table_script::IndexDefinition;
use futures_util::{Stream, TryStreamExt};
use std::collections::BTreeMap;
use tiberius::{QueryItem, Row};

// Five database-wide result sets in one request, regardless of the table count.
pub const METADATA_SQL: &str = "
SELECT i.object_id,i.index_id,i.name,i.type_desc,CONVERT(int,i.is_primary_key),
 CONVERT(int,i.is_unique_constraint),CONVERT(int,i.is_unique),i.filter_definition,
 CONVERT(int,i.fill_factor),CONVERT(int,i.is_padded),CONVERT(int,i.ignore_dup_key),
 CONVERT(int,i.allow_row_locks),CONVERT(int,i.allow_page_locks),CONVERT(int,i.is_disabled),
 ds.name,ds.type,xi.secondary_type_desc,parent.name,CONVERT(int,i.has_filter),
 CONVERT(int,COALESCE(xi.xml_index_type,0))
 FROM sys.indexes i JOIN sys.tables t ON t.object_id=i.object_id
 LEFT JOIN sys.data_spaces ds ON ds.data_space_id=i.data_space_id
 LEFT JOIN sys.xml_indexes xi ON xi.object_id=i.object_id AND xi.index_id=i.index_id
 LEFT JOIN sys.indexes parent ON parent.object_id=xi.object_id AND parent.index_id=xi.using_xml_index_id
 WHERE t.is_ms_shipped=0 AND i.index_id>0 AND i.is_hypothetical=0
 ORDER BY i.object_id,i.index_id;

SELECT ic.object_id,ic.index_id,c.name,CONVERT(int,ic.is_descending_key),
 CONVERT(int,ic.is_included_column)
 FROM sys.index_columns ic
 JOIN sys.tables t ON t.object_id=ic.object_id
 JOIN sys.indexes i ON i.object_id=ic.object_id AND i.index_id=ic.index_id
 JOIN sys.columns c ON c.object_id=ic.object_id AND c.column_id=ic.column_id
 WHERE t.is_ms_shipped=0 AND i.index_id>0 AND i.is_hypothetical=0
 ORDER BY ic.object_id,ic.index_id,ic.key_ordinal,ic.index_column_id;

SELECT sp.object_id,sp.index_id,sp.tessellation_scheme,
 CONVERT(nvarchar(80),sp.bounding_box_xmin),CONVERT(nvarchar(80),sp.bounding_box_ymin),
 CONVERT(nvarchar(80),sp.bounding_box_xmax),CONVERT(nvarchar(80),sp.bounding_box_ymax),
 sp.level_1_grid_desc,sp.level_2_grid_desc,sp.level_3_grid_desc,sp.level_4_grid_desc,
 CONVERT(int,sp.cells_per_object)
 FROM sys.spatial_index_tessellations sp JOIN sys.tables t ON t.object_id=sp.object_id
 WHERE t.is_ms_shipped=0 ORDER BY sp.object_id,sp.index_id;

SELECT f.object_id,cat.name,CONVERT(int,cat.is_accent_sensitivity_on),i.name,
 f.change_tracking_state_desc,CONVERT(int,COALESCE(f.stoplist_id,-1)),sl.name,
 CONVERT(int,COALESCE(f.property_list_id,0)),CONVERT(int,f.is_enabled)
 FROM sys.fulltext_indexes f JOIN sys.tables t ON t.object_id=f.object_id
 JOIN sys.fulltext_catalogs cat ON cat.fulltext_catalog_id=f.fulltext_catalog_id
 JOIN sys.indexes i ON i.object_id=f.object_id AND i.index_id=f.unique_index_id
 LEFT JOIN sys.fulltext_stoplists sl ON sl.stoplist_id=f.stoplist_id
 WHERE t.is_ms_shipped=0 ORDER BY f.object_id;

SELECT f.object_id,c.name,tc.name,CONVERT(int,f.language_id),CONVERT(int,f.statistical_semantics)
 FROM sys.fulltext_index_columns f JOIN sys.tables t ON t.object_id=f.object_id
 JOIN sys.columns c ON c.object_id=f.object_id AND c.column_id=f.column_id
 LEFT JOIN sys.columns tc ON tc.object_id=f.object_id AND tc.column_id=f.type_column_id
 WHERE t.is_ms_shipped=0 ORDER BY f.object_id,f.column_id;
";

pub async fn read(client: &mut Connection) -> Result<[Vec<Row>; 5], String> {
    let stream = client
        .simple_query(METADATA_SQL)
        .await
        .map_err(|error| format!("Could not query index metadata: {error}"))?;
    collect_results(stream).await
}

pub async fn collect_results<S>(mut stream: S) -> Result<[Vec<Row>; 5], String>
where
    S: Stream<Item = Result<QueryItem, tiberius::error::Error>> + Unpin,
{
    // Tiberius 0.12's into_results loses boundaries around consecutive empty sets.
    // Start every set on metadata, even when it never receives a row.
    let mut results = Vec::<Vec<Row>>::new();
    while let Some(item) = stream
        .try_next()
        .await
        .map_err(|error| format!("Could not read index metadata: {error}"))?
    {
        append_item(
            &mut results,
            match item {
                QueryItem::Metadata(_) => None,
                QueryItem::Row(row) => Some(row),
            },
        )?;
    }
    result_sets(results)
}

pub fn append_item<T>(results: &mut Vec<Vec<T>>, row: Option<T>) -> Result<(), String> {
    match row {
        None => results.push(Vec::new()),
        Some(row) => results
            .last_mut()
            .ok_or("Index metadata row arrived before its result-set metadata.")?
            .push(row),
    }
    Ok(())
}

pub fn result_sets(results: Vec<Vec<Row>>) -> Result<[Vec<Row>; 5], String> {
    results.try_into().map_err(|results: Vec<Vec<Row>>| {
        format!(
            "Incomplete index metadata batch: expected 5 result sets, received {}.",
            results.len()
        )
    })
}

pub fn add_column(
    indexes: &mut BTreeMap<(i32, i32), IndexDefinition>,
    object: i32,
    index: i32,
    name: String,
    descending: bool,
    included: bool,
) {
    if let Some(index) = indexes.get_mut(&(object, index)) {
        if included {
            index.included.push(name);
        } else {
            index.columns.push((name, descending));
        }
    }
}

pub fn read_columns(
    indexes: &mut BTreeMap<(i32, i32), IndexDefinition>,
    rows: Vec<Row>,
) -> Result<(), String> {
    for row in rows {
        add_column(
            indexes,
            number(&row, 0)?,
            number(&row, 1)?,
            text(&row, 2)?,
            number(&row, 3)? != 0,
            number(&row, 4)? != 0,
        );
    }
    Ok(())
}
