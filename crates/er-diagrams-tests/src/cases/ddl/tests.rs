use super::identifier_quoting::IdentifierQuoting;
use crate::diagram::{
    Column, Relationship, Table,
    models::{Dbms, Schema},
};
use rusqlite::Connection;

fn generate(schema: &Schema, dbms: Dbms) -> Result<String, String> {
    super::generate(schema, dbms, IdentifierQuoting::Always)
}

fn script_tables(schema: &Schema, dbms: Dbms) -> Result<String, String> {
    super::script_tables(schema, dbms, IdentifierQuoting::Always)
}

#[test]
fn default_generation_quotes_only_required_sql_server_identifiers() {
    let schema = Schema {
        tables: vec![table(1, " schema 2.Customer", vec![
            column(2, "Name", "[dbo].[Name]", false, false),
            column(3, "Order", "[ schema 2].[Select]", false, true),
            column(4, "odd]column", "[dbo].[odd]]type]", false, true),
        ])],
        relationships: vec![], views: vec![], refresh_baseline: None, island_names: vec![],
    };
    for sql in [super::generate(&schema, Dbms::SqlServer, Default::default()).unwrap(),
        super::script_tables(&schema, Dbms::SqlServer, Default::default()).unwrap()] {
        assert!(sql.contains("CREATE TABLE [ schema 2].Customer"), "{sql}");
        assert!(sql.contains("Name dbo.Name NOT NULL"), "{sql}");
        assert!(sql.contains("[Order] [ schema 2].[Select] NULL"), "{sql}");
        assert!(sql.contains("[odd]]column] dbo.[odd]]type] NULL"), "{sql}");
        assert!(!sql.contains("dbo.Name("), "{sql}");
    }
    let sql = super::script_tables(&schema, Dbms::SqlServer, Default::default()).unwrap();
    assert!(sql.contains("EXEC(N'CREATE SCHEMA [ schema 2]')"), "{sql}");
    let sql = generate(&schema, Dbms::SqlServer).unwrap();
    assert!(sql.contains("[ schema 2].[Customer]"), "{sql}");
    assert!(sql.contains("[Name] [dbo].[Name] NOT NULL"), "{sql}");
}

#[test]
fn default_table_script_formats_modeled_names_but_preserves_stored_sql() {
    let mut schema = scripted_schema();
    schema.tables[1].sql_server.as_mut().unwrap().columns.get_mut("Code").unwrap().default =
        Some(("DF_Code".into(), "(N'[dbo].[Name] '' [literal]')".into()));
    let sql = super::script_tables(&schema, Dbms::SqlServer, Default::default()).unwrap();
    for fragment in [
        "CREATE TABLE Sales.Parent", "CONSTRAINT PK_Parent PRIMARY KEY CLUSTERED (ID DESC)",
        "CREATE UNIQUE NONCLUSTERED INDEX UX_Parent_Code ON Sales.Parent (Code ASC)",
        "FOREIGN KEY (Code) REFERENCES Sales.Parent (Code)",
        "CREATE PRIMARY XML INDEX PXML_Detail ON Sales.Detail (Document)",
        "CONSTRAINT CK_Detail_Code CHECK (([Code]>=(0)))",
        "Total AS ([Code]*(2)) PERSISTED",
        "INCLUDE (rowguid) WHERE [Code]>0",
        "DEFAULT (N'[dbo].[Name] '' [literal]')",
    ] {
        assert!(sql.contains(fragment), "Missing {fragment} in {sql}");
    }
    for dependency in &schema.tables[1].sql_server.as_ref().unwrap().dependencies {
        assert!(sql.contains(dependency), "{sql}");
    }
}

#[test]
fn default_sqlite_generation_executes_with_simple_reserved_and_escaped_names() {
    let schema = Schema {
        tables: vec![table(1, " schema 2", vec![
            column(2, "Name", "TEXT", false, false),
            column(3, "select", "INTEGER", false, true),
            column(4, "a\"b", "TEXT", false, true),
        ]), table(5, "plain_table", vec![column(6, "simple", "INTEGER", true, false)])],
        relationships: vec![], views: vec![], refresh_baseline: None, island_names: vec![],
    };
    let sql = super::generate(&schema, Dbms::Sqlite, Default::default()).unwrap();
    assert!(sql.contains("CREATE TABLE \" schema 2\""), "{sql}");
    assert!(sql.contains("Name TEXT NOT NULL"), "{sql}");
    assert!(sql.contains("\"select\" INTEGER NULL"), "{sql}");
    assert!(sql.contains("\"a\"\"b\" TEXT NULL"), "{sql}");
    assert!(sql.contains("CREATE TABLE plain_table"), "{sql}");
    let connection = Connection::open_in_memory().unwrap();
    connection.execute_batch(&sql).unwrap();
    connection.execute("INSERT INTO \" schema 2\" (Name, \"select\", \"a\"\"b\") VALUES ('sample', 2, 'bracket]')", []).unwrap();
    assert_eq!(connection.query_row("SELECT Name FROM \" schema 2\"", [], |row| row.get::<_, String>(0)).unwrap(), "sample");
    let sql = generate(&schema, Dbms::Sqlite).unwrap();
    assert!(sql.contains("CREATE TABLE \"plain_table\""), "{sql}");
    assert!(sql.contains("\"Name\" TEXT NOT NULL"), "{sql}");
}

#[test]
fn identifier_policy_preserves_required_escaping_and_dialect_keywords() {
    use super::identifier_quoting::{can_be_unquoted, reserved};
    for name in ["dbo", "Name", "_id", "Customer2"] {
        assert!(can_be_unquoted(name, Dbms::SqlServer), "{name}");
        assert_eq!(IdentifierQuoting::WhenNeeded.quote(name, Dbms::SqlServer), name);
    }
    for name in [" schema 2", "Order", "select", "a.b", "a]b", "2table", "", "caf\u{e9}"] {
        assert!(!can_be_unquoted(name, Dbms::SqlServer), "{name}");
    }
    assert!(reserved("WITHIN", Dbms::SqlServer));
    assert!(reserved("RETURNING", Dbms::Sqlite));
    assert!(!reserved("Name", Dbms::SqlServer));
    assert_eq!(IdentifierQuoting::WhenNeeded.format_type("[dbo].[Name]", Dbms::SqlServer).unwrap(), "dbo.Name");
    assert_eq!(IdentifierQuoting::WhenNeeded.format_type("[ schema 2].[a]]b]", Dbms::SqlServer).unwrap(), "[ schema 2].[a]]b]");
    assert_eq!(IdentifierQuoting::Always.format_type("dbo.Name", Dbms::SqlServer).unwrap(), "[dbo].[Name]");
    assert_eq!(IdentifierQuoting::Always.format_type("caf\u{e9}.Name", Dbms::SqlServer).unwrap(), "[caf\u{e9}].[Name]");
    assert_eq!(IdentifierQuoting::WhenNeeded.format_type("caf\u{e9}.Name", Dbms::SqlServer).unwrap(), "[caf\u{e9}].Name");
    assert!(IdentifierQuoting::WhenNeeded.format_type("[dbo].[unfinished", Dbms::SqlServer).is_err());
}

fn column(id: u64, name: &str, data_type: &str, pk: bool, nullable: bool) -> Column {
    Column {
        id,
        name: name.into(),
        data_type: data_type.into(),
        length: None,
        primary_key: pk,
        nullable,
    }
}

fn table(id: u64, name: &str, columns: Vec<Column>) -> Table {
    Table {
        sql_server: None,
        id,
        name: name.into(),
        x: 0.0,
        y: 0.0,
        header_color: [0; 3],
        columns,
    }
}

fn link(id: u64, from_table: u64, from_column: u64, to_table: u64, to_column: u64) -> Relationship {
    Relationship {
        id,
        from_table,
        from_column,
        to_table,
        to_column,
        foreign_key: None,
    }
}

fn imported_link(id: u64, from_table: u64, from_column: u64, to_table: u64, to_column: u64, group: &str, ordinal: usize, count: usize) -> Relationship {
    let mut link = link(id, from_table, from_column, to_table, to_column);
    link.foreign_key = Some(crate::diagram::ForeignKeyPart {
        group: group.into(), ordinal, count, from_table, from_column, to_table, to_column,
    });
    link
}

fn scripted_schema() -> Schema {
    use super::table_script::*;
    let mut parent = table(1, "Sales.Parent", vec![
        column(2, "ID", "int", true, false),
        column(3, "Code", "int", false, false),
    ]);
    parent.sql_server = Some(TableDefinition {
        original_name: parent.name.clone(), original_columns: parent.columns.clone(),
        indexes: vec![
            IndexDefinition { name: "PK_Parent".into(), kind: "CLUSTERED".into(), primary: true, unique: true,
                columns: vec![("ID".into(), true)], ..Default::default() },
            IndexDefinition { name: "UX_Parent_Code".into(), kind: "NONCLUSTERED".into(), unique: true,
                columns: vec![("Code".into(), false)], ..Default::default() },
        ], ..Default::default()
    });
    let mut child = table(4, "Sales.Detail", vec![
        column(5, "ID", "int", true, false),
        column(6, "Code", "int", false, false),
        column(7, "Total", "decimal(18,2)", false, true),
        column(8, "rowguid", "uniqueidentifier", false, false),
        column(9, "Document", "xml", false, true),
        column(10, "Name", "[dbo].[Name]", false, false),
    ]);
    child.sql_server = Some(TableDefinition {
        original_name: child.name.clone(), original_columns: child.columns.clone(),
        columns: [
            ("ID".into(), ColumnDefinition { identity: Some("IDENTITY(10,2) NOT FOR REPLICATION".into()), ..Default::default() }),
            ("Code".into(), ColumnDefinition { default: Some(("DF_Detail_Code".into(), "((0))".into())), ..Default::default() }),
            ("Total".into(), ColumnDefinition { computed: Some("([Code]*(2))".into()), persisted: true, ..Default::default() }),
            ("rowguid".into(), ColumnDefinition { rowguid: true, default: Some(("DF_Detail_guid".into(), "(newid())".into())), ..Default::default() }),
            ("Document".into(), ColumnDefinition { xml_collection: Some("[Sales].[DocumentSchema]".into()), ..Default::default() }),
        ].into(),
        checks: vec![CheckDefinition { name: "CK_Detail_Code".into(), expression: "([Code]>=(0))".into(), ..Default::default() }],
        indexes: vec![
            IndexDefinition { name: "PK_Detail".into(), kind: "CLUSTERED".into(), primary: true, unique: true,
                columns: vec![("ID".into(), false)], ..Default::default() },
            IndexDefinition { name: "IX_Detail_Code".into(), kind: "NONCLUSTERED".into(),
                columns: vec![("Code".into(), true)], included: vec!["rowguid".into()], filter: Some("[Code]>0".into()), ..Default::default() },
            IndexDefinition { name: "PXML_Detail".into(), kind: "XML".into(),
                columns: vec![("Document".into(), false)], ..Default::default() },
            IndexDefinition { name: "IXML_Detail_PATH".into(), kind: "XML".into(), xml_parent: Some("PXML_Detail".into()),
                options: "PATH".into(), columns: vec![("Document".into(), false)], ..Default::default() },
        ],
        foreign_keys: [("fk".into(),ForeignKeyDefinition { name: "FK_Detail_Code".into(),
            delete_action: "CASCADE".into(), update_action: "NO_ACTION".into(), not_for_replication: true, ..Default::default() })].into(),
        dependencies: vec!["CREATE TYPE [dbo].[Name] FROM nvarchar(50) NOT NULL;".into(),
            "CREATE XML SCHEMA COLLECTION [Sales].[DocumentSchema] AS N'<schema />';".into()],
        storage: " ON [PRIMARY] TEXTIMAGE_ON [PRIMARY]".into(),
        ..Default::default()
    });
    Schema { tables: vec![parent,child],relationships: vec![imported_link(11,4,6,1,3,"fk",0,1)],views: Vec::new(), refresh_baseline: None, island_names: vec![] }
}

#[test]
fn object_index_scripts_preserve_index_semantics_and_quoting_without_creating_tables() {
    use super::{object_script::{generate, ObjectScript}, identifier_quoting::IdentifierQuoting};
    let mut schema = scripted_schema();
    let metadata = schema.tables[1].sql_server.as_mut().unwrap();
    metadata.indexes[1].disabled = true;
    metadata.indexes[1].options = " WITH (FILLFACTOR = 80)".into();
    metadata.indexes[1].storage = " ON [PRIMARY]".into();
    let sql = generate(&schema, Dbms::SqlServer,
        &ObjectScript::Index(4, Some("IX_Detail_Code".into())), IdentifierQuoting::Always).unwrap();
    assert!(sql.contains("CREATE NONCLUSTERED INDEX [IX_Detail_Code] ON [Sales].[Detail] ([Code] DESC) INCLUDE ([rowguid]) WHERE [Code]>0 WITH (FILLFACTOR = 80) ON [PRIMARY];"), "{sql}");
    assert!(sql.contains("ALTER INDEX [IX_Detail_Code] ON [Sales].[Detail] DISABLE;"));
    assert!(!sql.contains("CREATE TABLE"));
    assert!(!sql.contains("PK_Detail"));
    let primary = generate(&schema, Dbms::SqlServer, &ObjectScript::Index(1, Some("PK_Parent".into())), IdentifierQuoting::WhenNeeded).unwrap();
    assert!(primary.contains("ALTER TABLE Sales.Parent ADD CONSTRAINT PK_Parent PRIMARY KEY CLUSTERED (ID DESC);"), "{primary}");
    schema.tables[0].sql_server.as_mut().unwrap().indexes[1].constraint = true;
    let unique = generate(&schema, Dbms::SqlServer, &ObjectScript::Index(1, Some("UX_Parent_Code".into())), IdentifierQuoting::Always).unwrap();
    assert!(unique.contains("ADD CONSTRAINT [UX_Parent_Code] UNIQUE NONCLUSTERED ([Code] ASC);"));
    assert!(!unique.contains("CREATE UNIQUE"));
    schema.tables[0].columns[0].primary_key = false;
    schema.tables[0].columns[1].primary_key = true;
    let edited = generate(&schema, Dbms::SqlServer, &ObjectScript::Index(1, Some("PK_Parent".into())), IdentifierQuoting::Always).unwrap();
    assert!(edited.contains("PRIMARY KEY CLUSTERED ([Code]);"));
    schema.tables[0].columns[1].nullable = true;
    assert!(generate(&schema, Dbms::SqlServer, &ObjectScript::Index(1, Some("PK_Parent".into())), IdentifierQuoting::Always).unwrap_err().contains("nullable"));
}

#[test]
fn object_index_scripts_use_edited_names_and_reject_deleted_or_stale_columns() {
    use super::{object_script::{generate, ObjectScript}, identifier_quoting::IdentifierQuoting};
    let mut schema = scripted_schema();
    let object = ObjectScript::Index(1, Some("UX_Parent_Code".into()));
    schema.tables[0].name = "Sales.Order".into();
    schema.tables[0].columns[1].name = "NewCode".into();
    let sql = generate(&schema, Dbms::SqlServer, &object, IdentifierQuoting::WhenNeeded).unwrap();
    assert!(sql.contains("ON Sales.[Order] (NewCode ASC)"), "{sql}");
    schema.tables[0].columns.pop();
    assert!(generate(&schema, Dbms::SqlServer, &object, IdentifierQuoting::Always).unwrap_err().contains("deleted column"));
    let mut schema = scripted_schema();
    schema.tables[1].columns[1].name = "NewCode".into();
    let filtered = ObjectScript::Index(4, Some("IX_Detail_Code".into()));
    assert!(generate(&schema, Dbms::SqlServer, &filtered, IdentifierQuoting::Always).unwrap_err().contains("renamed/deleted"));
}

#[test]
fn object_index_scripts_isolate_unsupported_definitions_and_validate_missing_objects() {
    use super::{object_script::{generate, ObjectScript}, identifier_quoting::IdentifierQuoting};
    use super::table_script::IndexDefinition;
    let mut schema = scripted_schema();
    let metadata = schema.tables[0].sql_server.as_mut().unwrap();
    metadata.unsupported.push("COLUMNSTORE index 'Unsupported' cannot be scripted yet".into());
    metadata.indexes.push(IndexDefinition { name: "Unsupported".into(), kind: "COLUMNSTORE".into(),
        columns: vec![("ID".into(), false)], ..Default::default() });
    let script = |object| generate(&schema, Dbms::SqlServer, &object, IdentifierQuoting::Always);
    assert!(script(ObjectScript::Index(1, Some("UX_Parent_Code".into()))).is_ok());
    assert!(script(ObjectScript::Index(1, Some("Unsupported".into()))).unwrap_err().contains("COLUMNSTORE"));
    assert!(script(ObjectScript::Indexes(None)).is_err());
    assert!(script(ObjectScript::Index(999, Some("Missing".into()))).is_err());
    assert!(script(ObjectScript::Index(1, Some("Missing".into()))).is_err());
    assert!(script(ObjectScript::Index(1, None)).is_err());
    assert!(script(ObjectScript::Table(999)).is_err());
    let metadata = schema.tables[0].sql_server.as_mut().unwrap();
    metadata.unsupported.push("partitioned index 'UX_Parent_Code' cannot be scripted yet".into());
    assert!(generate(&schema, Dbms::SqlServer, &ObjectScript::Index(1, Some("UX_Parent_Code".into())), IdentifierQuoting::Always).unwrap_err().contains("partitioned"));
}

#[test]
fn object_index_folders_preserve_xml_spatial_fulltext_and_disable_order() {
    use super::{object_script::{generate, ObjectScript}, identifier_quoting::IdentifierQuoting};
    use super::table_script::{IndexDefinition, FullTextDefinition};
    let mut schema = scripted_schema();
    let child = &mut schema.tables[1];
    child.columns.push(column(12,"Location","geography",false,true));
    let metadata = child.sql_server.as_mut().unwrap();
    metadata.original_columns = child.columns.clone();
    metadata.indexes.swap(2, 3);
    metadata.indexes.push(IndexDefinition { name: "IX_Location".into(), kind: "SPATIAL".into(),
        columns: vec![("Location".into(), false)], options: " USING GEOGRAPHY_AUTO_GRID WITH (CELLS_PER_OBJECT = 16)".into(), ..Default::default() });
    metadata.fulltext = Some(FullTextDefinition { catalog: "Documents".into(), key: "PK_Detail".into(), tracking: "AUTO".into(),
        system_stoplist: true, enabled: false, columns: vec![("Name".into(), None, 1033, true)] });
    metadata.indexes[0].disabled = true;
    let sql = generate(&schema, Dbms::SqlServer, &ObjectScript::Indexes(Some(4)), IdentifierQuoting::Always).unwrap();
    assert!(!sql.contains("CREATE TABLE"));
    assert!(!sql.contains("UX_Parent_Code"));
    assert!(sql.find("CREATE PRIMARY XML").unwrap() < sql.find("USING XML INDEX").unwrap());
    assert!(sql.contains("CREATE SPATIAL INDEX [IX_Location]"));
    assert!(sql.contains("LANGUAGE 1033 STATISTICAL_SEMANTICS"));
    assert!(sql.contains("ALTER FULLTEXT INDEX ON [Sales].[Detail] DISABLE;"));
    assert!(sql.find("CREATE FULLTEXT INDEX").unwrap() < sql.find("ALTER INDEX [PK_Detail]").unwrap());
    let fulltext = generate(&schema, Dbms::SqlServer, &ObjectScript::Index(4, None), IdentifierQuoting::Always).unwrap();
    assert_eq!(fulltext.matches("CREATE FULLTEXT INDEX").count(), 1);
    assert!(!fulltext.contains("ADD CONSTRAINT"));
    schema.tables[1].sql_server.as_mut().unwrap().unsupported.push("custom full-text stoplists/search property lists are not supported yet".into());
    assert!(generate(&schema, Dbms::SqlServer, &ObjectScript::Index(4, None), IdentifierQuoting::Always).is_err());
}

#[test]
fn object_single_table_scripts_keep_external_foreign_keys_without_creating_other_tables() {
    use super::{object_script::{generate, ObjectScript}, identifier_quoting::IdentifierQuoting};
    let mut schema = scripted_schema();
    schema.tables[0].sql_server.as_mut().unwrap().unsupported.push("temporal tables are not supported yet".into());
    let sql = generate(&schema, Dbms::SqlServer, &ObjectScript::Table(4), IdentifierQuoting::Always).unwrap();
    assert_eq!(sql.matches("CREATE TABLE").count(), 1, "{sql}");
    assert!(sql.contains("CREATE TABLE [Sales].[Detail]"));
    assert!(sql.contains("REFERENCES [Sales].[Parent] ([Code])"));
    assert!(!sql.contains("CREATE TABLE [Sales].[Parent]"));
    assert!(!sql.contains("CREATE UNIQUE NONCLUSTERED INDEX [UX_Parent_Code]"));
    schema.tables[1].columns[5].data_type = "text".into();
    let sql = generate(&schema, Dbms::Sqlite, &ObjectScript::Table(4), IdentifierQuoting::Always).unwrap();
    assert_eq!(sql.matches("CREATE TABLE").count(), 1);
    assert!(sql.contains("REFERENCES \"Sales.Parent\" (\"Code\")"));
    assert!(generate(&schema, Dbms::Sqlite, &ObjectScript::Indexes(None), IdentifierQuoting::Always).is_err());
}

#[test]
fn object_view_folder_scripts_escape_batch_definitions_and_report_inaccessible_views() {
    use super::{object_script::{generate, ObjectScript}, identifier_quoting::IdentifierQuoting};
    let mut schema = scripted_schema();
    schema.views.push(crate::diagram::models::DatabaseView {
        name: "dbo.Example".into(),
        definition: Some("CREATE VIEW dbo.Example AS SELECT 'x' AS Value".into()),
    });
    let sql = generate(&schema, Dbms::SqlServer, &ObjectScript::Views, IdentifierQuoting::Always).unwrap();
    assert!(sql.contains("EXEC(N'CREATE VIEW dbo.Example AS SELECT ''x'' AS Value');"));
    schema.views[0].definition = None;
    assert!(generate(&schema, Dbms::SqlServer, &ObjectScript::Views, IdentifierQuoting::Always).unwrap_err().contains("inaccessible"));
}

#[test]
fn table_script_preserves_representative_sql_server_definitions_and_order() {
    let schema = scripted_schema();
    let sql = script_tables(&schema,Dbms::SqlServer).unwrap();
    for fragment in [
        "CREATE SCHEMA [Sales]", "CREATE TYPE [dbo].[Name]", "[ID] int IDENTITY(10,2) NOT FOR REPLICATION NOT NULL",
        "[Total] AS ([Code]*(2)) PERSISTED", "[rowguid] uniqueidentifier ROWGUIDCOL NOT NULL CONSTRAINT [DF_Detail_guid] DEFAULT (newid())",
        "[Document] xml (CONTENT [Sales].[DocumentSchema]) NULL", "CONSTRAINT [PK_Parent] PRIMARY KEY CLUSTERED ([ID] DESC)",
        "CREATE UNIQUE NONCLUSTERED INDEX [UX_Parent_Code]", "INCLUDE ([rowguid]) WHERE [Code]>0",
        "CREATE PRIMARY XML INDEX [PXML_Detail]", "USING XML INDEX [PXML_Detail] FOR PATH",
        "CONSTRAINT [CK_Detail_Code] CHECK (([Code]>=(0)))", "ON DELETE CASCADE NOT FOR REPLICATION",
        "ON [PRIMARY] TEXTIMAGE_ON [PRIMARY]",
    ] { assert!(sql.contains(fragment),"Missing {fragment} in {sql}"); }
    assert!(sql.find("CREATE TYPE").unwrap() < sql.find("CREATE TABLE").unwrap());
    assert!(sql.find("CREATE XML SCHEMA COLLECTION").unwrap() < sql.find("CREATE TABLE").unwrap());
    assert!(sql.find("CREATE UNIQUE NONCLUSTERED INDEX").unwrap() < sql.find("ADD CONSTRAINT [FK_Detail_Code]").unwrap());
    assert!(!sql.contains("    UNIQUE ([Code])"));
    assert!(!sql.lines().any(|line| line.trim()=="GO"));
    assert_eq!(sql,script_tables(&serde_json::from_str::<Schema>(&serde_json::to_string(&schema).unwrap()).unwrap(),Dbms::SqlServer).unwrap());
}

#[test]
fn table_script_uses_physical_edits_and_rejects_stale_expression_or_index_references() {
    let mut schema = scripted_schema();
    schema.tables[0].name = "Sales.EditedParent".into();
    schema.tables[0].columns[1].name = "EditedCode".into();
    let sql = script_tables(&schema,Dbms::SqlServer).unwrap();
    assert!(sql.contains("ON [Sales].[EditedParent] ([EditedCode] ASC)"));
    assert!(sql.contains("REFERENCES [Sales].[EditedParent] ([EditedCode])"));
    schema.tables[1].columns[1].name = "Renamed".into();
    assert!(script_tables(&schema,Dbms::SqlServer).unwrap_err().contains("expressions"));
    schema.tables[1].columns[1].name = "Code".into();
    schema.tables[0].columns[0].primary_key = false;
    schema.tables[0].columns[1].primary_key = true;
    let sql = script_tables(&schema,Dbms::SqlServer).unwrap();
    assert!(sql.contains("CONSTRAINT [PK_Parent] PRIMARY KEY CLUSTERED ([EditedCode])"));
    schema.tables[0].columns[1].data_type = "varchar(max)".into();
    schema.relationships.clear();
    assert!(script_tables(&schema,Dbms::SqlServer).is_err());
}

#[test]
fn table_script_reports_unsupported_metadata_without_partial_success() {
    let mut schema = scripted_schema();
    schema.tables[0].sql_server.as_mut().unwrap().unsupported.push("partitioned tables are not supported yet".into());
    assert!(script_tables(&schema,Dbms::SqlServer).unwrap_err().contains("partitioned"));
    let mut schema = scripted_schema();
    schema.tables[1].columns[0].data_type = "bigint".into();
    assert!(script_tables(&schema,Dbms::SqlServer).unwrap_err().contains("Identity"));
}

#[test]
fn table_script_emits_spatial_fulltext_and_constraint_states_once() {
    use super::table_script::*;
    let mut schema = scripted_schema();
    let child = &mut schema.tables[1];
    child.columns.push(column(12,"Location","geography",false,true));
    let metadata = child.sql_server.as_mut().unwrap();
    metadata.original_columns = child.columns.clone();
    metadata.indexes.push(IndexDefinition { name:"IX_Location".into(),kind:"SPATIAL".into(),
        columns:vec![("Location".into(),false)],options:" USING GEOGRAPHY_AUTO_GRID WITH (CELLS_PER_OBJECT = 16)".into(),..Default::default() });
    metadata.fulltext = Some(FullTextDefinition { catalog:"Documents".into(),key:"PK_Detail".into(),tracking:"AUTO".into(),
        system_stoplist:true,enabled:false,columns:vec![("Name".into(),None,1033,false)] });
    let foreign = metadata.foreign_keys.get_mut("fk").unwrap();
    foreign.disabled = true;
    foreign.untrusted = true;
    metadata.checks[0].untrusted = true;
    let sql = script_tables(&schema,Dbms::SqlServer).unwrap();
    assert!(sql.contains("CREATE SPATIAL INDEX [IX_Location] ON [Sales].[Detail] ([Location]) USING GEOGRAPHY_AUTO_GRID"));
    assert_eq!(sql.matches("CREATE FULLTEXT INDEX").count(),1);
    assert!(sql.contains("([Name] LANGUAGE 1033) KEY INDEX [PK_Detail] ON [Documents] WITH (CHANGE_TRACKING = AUTO, STOPLIST = SYSTEM)"));
    assert!(sql.contains("ALTER FULLTEXT INDEX ON [Sales].[Detail] DISABLE"));
    assert!(sql.contains("WITH NOCHECK ADD CONSTRAINT [FK_Detail_Code]"));
    assert!(sql.contains("NOCHECK CONSTRAINT [FK_Detail_Code]"));
    assert!(sql.contains("WITH NOCHECK ADD CONSTRAINT [CK_Detail_Code]"));
}

#[test]
fn table_script_keeps_referenced_uniqueness_when_a_physical_primary_key_changes() {
    let mut schema = scripted_schema();
    schema.relationships[0].to_column = 2;
    schema.relationships[0].foreign_key.as_mut().unwrap().to_column = 2;
    schema.tables[0].columns[0].primary_key = false;
    schema.tables[0].columns[1].primary_key = true;
    let sql = script_tables(&schema,Dbms::SqlServer).unwrap();
    assert!(sql.contains("    UNIQUE ([ID])"));
    assert!(sql.contains("REFERENCES [Sales].[Parent] ([ID])"));
}

#[test]
fn sql_server_generates_composite_and_unique_foreign_keys_separately() {
    let model = Schema {
        tables: vec![
            table(1, "Sales.SpecialOfferProduct", vec![
                column(2, "SpecialOfferID", "int", true, false),
                column(3, "ProductID", "int", true, false),
                column(4, "Code", "int", false, false),
            ]),
            table(5, "Sales.SalesOrderDetail", vec![
                column(6, "Offer", "int", false, false),
                column(7, "Product", "int", false, false),
                column(8, "Code", "int", false, false),
                column(9, "OtherOffer", "int", false, false),
                column(10, "OtherProduct", "int", false, false),
            ]),
        ],
        relationships: vec![
            imported_link(11, 5, 6, 1, 2, "first", 0, 2),
            imported_link(12, 5, 7, 1, 3, "first", 1, 2),
            imported_link(13, 5, 8, 1, 4, "unique", 0, 1),
            imported_link(14, 5, 9, 1, 2, "second", 0, 2),
            imported_link(15, 5, 10, 1, 3, "second", 1, 2),
        ],
        views: Vec::new(), refresh_baseline: None, island_names: vec![],
    };
    let serialized = serde_json::to_string(&model).unwrap();
    let restored: Schema = serde_json::from_str(&serialized).unwrap();
    let ddl = generate(&restored, Dbms::SqlServer).unwrap();
    assert!(ddl.contains("PRIMARY KEY ([SpecialOfferID], [ProductID])"));
    assert!(ddl.contains("UNIQUE ([Code])"));
    assert!(ddl.contains("FOREIGN KEY ([Offer], [Product]) REFERENCES [Sales].[SpecialOfferProduct] ([SpecialOfferID], [ProductID])"));
    assert!(ddl.contains("FOREIGN KEY ([OtherOffer], [OtherProduct]) REFERENCES [Sales].[SpecialOfferProduct] ([SpecialOfferID], [ProductID])"));
    assert!(ddl.contains("FOREIGN KEY ([Code]) REFERENCES [Sales].[SpecialOfferProduct] ([Code])"));
    let mut damaged = restored.clone();
    damaged.relationships.remove(1);
    assert!(generate(&damaged, Dbms::SqlServer).unwrap_err().contains("incomplete"));
    let mut damaged = restored;
    damaged.relationships[0].from_column = 9;
    assert!(generate(&damaged, Dbms::SqlServer).unwrap_err().contains("changed"));
}

#[test]
fn sqlite_imported_composite_and_unique_keys_generate_executable_constraints() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("source.db");
    let source = Connection::open(&path).unwrap();
    source.execute_batch(
        "CREATE TABLE parent (a INTEGER, b INTEGER, code TEXT UNIQUE, PRIMARY KEY (a, b));
         CREATE TABLE child (a INTEGER, b INTEGER, code TEXT,
             FOREIGN KEY (a, b) REFERENCES parent(a, b),
             FOREIGN KEY (code) REFERENCES parent(code));"
    ).unwrap();
    drop(source);
    let preview = crate::import::sqlite::infer_file(&path).unwrap();
    let model = Schema::from_plan(&preview.plan().unwrap());
    let ddl = generate(&model, Dbms::Sqlite).unwrap();
    assert!(ddl.contains("FOREIGN KEY (\"a\", \"b\") REFERENCES \"parent\" (\"a\", \"b\")"));
    assert!(ddl.contains("UNIQUE (\"code\")"));
    let target = Connection::open_in_memory().unwrap();
    target.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
    target.execute_batch(&ddl).unwrap();
    target.execute_batch("INSERT INTO parent VALUES (1, 2, 'x'); INSERT INTO child VALUES (1, 2, 'x');").unwrap();
    assert!(target.execute("INSERT INTO child VALUES (1, 3, 'x')", []).is_err());
    assert!(target.execute("INSERT INTO child VALUES (1, 2, 'missing')", []).is_err());
    assert!(target.execute("INSERT INTO parent VALUES (3, 4, 'x')", []).is_err());
}

fn schema() -> Schema {
    Schema {
        tables: vec![
            table(
                1,
                "parent\" table",
                vec![
                    column(2, "p\"k", "INTEGER", true, false),
                    column(3, "child", "INTEGER", false, true),
                ],
            ),
            table(
                4,
                "child",
                vec![
                    column(5, "id", "INTEGER", true, false),
                    column(6, "parent", "INTEGER", false, true),
                    column(7, "name", "VARCHAR", false, false),
                ],
            ),
        ],
        relationships: vec![
            link(8, 1, 3, 4, 5),
            link(9, 4, 6, 1, 2),
            link(10, 4, 5, 4, 5),
        ],
        views: Vec::new(), refresh_baseline: None, island_names: vec![],
    }
}

#[test]
fn sqlite_executes_cycles_and_enforces_foreign_keys() {
    let mut schema = schema();
    schema.tables[1].columns[2].length = Some(42);
    let ddl = generate(&schema, Dbms::Sqlite).unwrap();
    assert!(ddl.contains("\"parent\"\" table\""));
    assert!(ddl.contains("\"p\"\"k\" INTEGER NOT NULL"));
    assert!(ddl.contains("\"name\" VARCHAR(42) NOT NULL"));
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
    db.execute_batch(&ddl).unwrap();
    db.execute_batch("INSERT INTO \"parent\"\" table\" VALUES (1, NULL); INSERT INTO child VALUES (2, 1, 'ok'); UPDATE \"parent\"\" table\" SET child = 2 WHERE \"p\"\"k\" = 1;").unwrap();
    assert!(
        db.execute("INSERT INTO child VALUES (3, 99, 'bad')", [])
            .is_err()
    );
    assert!(
        db.execute("INSERT INTO child VALUES (4, 1, NULL)", [])
            .is_err()
    );
}

#[test]
fn sqlite_composite_primary_key_executes_and_is_required() {
    let schema = Schema {
        tables: vec![table(
            1,
            "pair",
            vec![
                column(2, "a", "INTEGER", true, false),
                column(3, "b", "TEXT", true, false),
            ],
        )],
        relationships: vec![],
        views: Vec::new(), refresh_baseline: None, island_names: vec![],
    };
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(&generate(&schema, Dbms::Sqlite).unwrap())
        .unwrap();
    db.execute("INSERT INTO pair VALUES (1, 'x')", []).unwrap();
    assert!(db.execute("INSERT INTO pair VALUES (1, 'x')", []).is_err());
    assert!(
        db.execute("INSERT INTO pair VALUES (NULL, 'y')", [])
            .is_err()
    );
}

#[test]
fn sql_server_exact_ddl_with_schema_quoting_cycles_and_self_link() {
    let mut schema = schema();
    schema.tables[0].name = "sa]les.parent.name".into();
    schema.tables[0].columns[0].name = "p]k".into();
    schema.tables[1].name = "dbo.child".into();
    schema.tables[1].columns[2].data_type = "nvarchar(max)".into();
    schema.tables[0].columns[0].data_type = "int".into();
    schema.tables[0].columns[1].data_type = "int".into();
    schema.tables[1].columns[0].data_type = "int".into();
    schema.tables[1].columns[1].data_type = "int".into();
    assert_eq!(
        generate(&schema, Dbms::SqlServer).unwrap(),
        concat!(
            "CREATE TABLE [sa]]les].[parent.name] (\n",
            "    [p]]k] int NOT NULL,\n    [child] int NULL,\n    PRIMARY KEY ([p]]k])\n);\n\n",
            "CREATE TABLE [dbo].[child] (\n",
            "    [id] int NOT NULL,\n    [parent] int NULL,\n    [name] nvarchar(max) NOT NULL,\n",
            "    PRIMARY KEY ([id])\n);\n\n",
            "ALTER TABLE [sa]]les].[parent.name] ADD FOREIGN KEY ([child]) REFERENCES [dbo].[child] ([id]);\n\n",
            "ALTER TABLE [dbo].[child] ADD FOREIGN KEY ([parent]) REFERENCES [sa]]les].[parent.name] ([p]]k]);\n\n",
            "ALTER TABLE [dbo].[child] ADD FOREIGN KEY ([id]) REFERENCES [dbo].[child] ([id]);"
        )
    );
}

#[test]
fn rejects_invalid_relationships_and_unrepresentable_keys() {
    for dbms in [Dbms::Sqlite, Dbms::SqlServer] {
        let mut model = schema();
        model.relationships[0].to_table = 999;
        assert!(
            generate(&model, dbms)
                .unwrap_err()
                .contains("missing target table")
        );
        let mut model = schema();
        model.relationships[0].from_column = 999;
        assert!(
            generate(&model, dbms)
                .unwrap_err()
                .contains("missing source column")
        );
        let mut model = schema();
        model.relationships.push(link(11, 1, 3, 4, 5));
        assert!(
            generate(&model, dbms)
                .unwrap_err()
                .contains("Duplicate relationship")
        );
        let mut model = schema();
        model.tables[1].columns[1].primary_key = true;
        model.tables[1].columns[1].nullable = false;
        assert!(
            generate(&model, dbms)
                .unwrap_err()
                .contains("composite keys")
        );
        let mut model = schema();
        model.relationships[0].to_column = 6;
        assert!(
            generate(&model, dbms)
                .unwrap_err()
                .contains("sole primary key")
        );
    }
}

#[test]
fn rejects_bad_identifiers_ids_and_nullable_primary_keys() {
    for dbms in [Dbms::Sqlite, Dbms::SqlServer] {
        let mut model = schema();
        model.tables[0].name = " ".into();
        assert!(generate(&model, dbms).is_err());
        let mut model = schema();
        model.tables[0].columns[0].name = "bad\0name".into();
        assert!(generate(&model, dbms).is_err());
        let mut model = schema();
        model.tables[0].columns[1].name = model.tables[0].columns[0].name.to_uppercase();
        assert!(
            generate(&model, dbms)
                .unwrap_err()
                .contains("Duplicate column")
        );
        let mut model = schema();
        model.tables[1].name = model.tables[0].name.to_uppercase();
        assert!(
            generate(&model, dbms)
                .unwrap_err()
                .contains("Duplicate table")
        );
        let mut model = schema();
        model.tables[0].columns[0].nullable = true;
        assert!(generate(&model, dbms).unwrap_err().contains("nullable"));
        let mut model = schema();
        model.tables[0].columns[0].id = model.tables[0].id;
        assert!(generate(&model, dbms).unwrap_err().contains("Duplicate ID"));
    }
}

#[test]
fn validates_native_type_syntax_and_lengths() {
    let mut model = Schema {
        tables: vec![table(1, "t", vec![column(2, "value", "int", false, true)])],
        relationships: vec![],
        views: Vec::new(), refresh_baseline: None, island_names: vec![],
    };
    for ty in [
        "",
        "int; DROP TABLE t",
        "int) NOT NULL",
        "int --comment",
        "int /*x*/",
        "int NULL",
        "int(2) DEFAULT 1",
        "int(1,2,3)",
        "int(1); SELECT 1",
    ] {
        model.tables[0].columns[0].data_type = ty.into();
        assert!(generate(&model, Dbms::Sqlite).is_err(), "{ty}");
        assert!(generate(&model, Dbms::SqlServer).is_err(), "{ty}");
    }
    for ty in [
        "nvarchar(max)",
        "decimal(18, 4)",
        "time(7)",
        "datetime2(3)",
        "float(53)",
        "double precision",
        "[my schema].[my]]type]",
        "[my schema].[my(type]",
    ] {
        model.tables[0].columns[0].data_type = ty.into();
        assert!(generate(&model, Dbms::SqlServer).is_ok(), "{ty}");
    }
    for ty in [
        "int(4)",
        "decimal(max)",
        "time(8)",
        "float(54)",
        "nvarchar(4001)",
        "dbo..foo",
    ] {
        model.tables[0].columns[0].data_type = ty.into();
        assert!(generate(&model, Dbms::SqlServer).is_err(), "{ty}");
    }
    model.tables[0].columns[0].data_type = "decimal(18,4)".into();
    model.tables[0].columns[0].length = Some(5);
    assert!(
        generate(&model, Dbms::SqlServer)
            .unwrap_err()
            .contains("already has parameters")
    );
    assert!(
        generate(&model, Dbms::Sqlite)
            .unwrap_err()
            .contains("already has parameters")
    );
    model.tables[0].columns[0].data_type = "VARCHAR".into();
    assert!(
        generate(&model, Dbms::Sqlite)
            .unwrap()
            .contains("VARCHAR(5)")
    );
    assert!(
        generate(&model, Dbms::SqlServer)
            .unwrap()
            .contains("VARCHAR(5)")
    );
    model.tables[0].columns[0].length = Some(0);
    assert!(generate(&model, Dbms::Sqlite).is_err());
}

#[test]
fn sql_server_rejects_incompatible_foreign_key_types() {
    let mut model = schema();
    model.tables[0].columns[1].data_type = "bigint".into();
    assert!(
        generate(&model, Dbms::SqlServer)
            .unwrap_err()
            .contains("incompatible")
    );
}

#[test]
fn sql_server_rejects_non_indexable_key_types() {
    let mut model = schema();
    model.tables[0].columns[0].data_type = "nvarchar(max)".into();
    assert!(
        generate(&model, Dbms::SqlServer)
            .unwrap_err()
            .contains("cannot be used as a key")
    );
    model.tables[0].columns[0].data_type = "xml".into();
    assert!(
        generate(&model, Dbms::SqlServer)
            .unwrap_err()
            .contains("cannot be used as a key")
    );
}
