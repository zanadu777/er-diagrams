use super::*;

#[test]
fn trigger_state_syntax_accepts_valid_statements_and_rejects_missing_targets() {
    for sql in [
        "DISABLE TRIGGER [Sales].[tr_Detail] ON [Sales].[Detail];",
        "ENABLE TRIGGER dbo.tr_First, dbo.tr_Second ON dbo.Example;",
        "DISABLE TRIGGER ALL ON dbo.Example;",
        "ENABLE TRIGGER ALL ON DATABASE;",
        "SELECT 1\nDISABLE TRIGGER dbo.tr_Example ON dbo.Example\nSELECT 2",
    ] {
        assert!(check_all(sql).is_empty(), "{sql}: {:?}", check_all(sql));
    }
    for sql in [
        "DISABLE TRIGGER ON dbo.Example;",
        "DISABLE TRIGGER dbo.tr_Example ON;",
        "ENABLE dbo.tr_Example ON dbo.Example;",
        "DISABLE TRIGGER dbo.tr_Example ON dbo.Example garbage;",
    ] {
        assert!(!check_all(sql).is_empty(), "Invalid SQL accepted: {sql}");
    }
    let sql = "DISABLE TRIGGER dbo.tr_Example ON dbo.Example;\nSELECTt 1;";
    let errors = check_all(sql);
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].range.start, sql.find("SELECTt").unwrap());
}

#[test]
fn foreign_key_replication_suffix_is_checked_without_masking_real_errors() {
    let valid = "ALTER TABLE dbo.Child WITH CHECK ADD CONSTRAINT FK_Child FOREIGN KEY (ID, Code) REFERENCES dbo.Parent (ID, Code) ON DELETE CASCADE ON UPDATE SET DEFAULT NOT FOR REPLICATION;";
    assert!(check_all(valid).is_empty(), "{:?}", check_all(valid));
    for sql in [
        valid.replace("REPLICATION", "REPLICATON"),
        valid.replace("NOT FOR REPLICATION", "NOT REPLICATION"),
        valid.replace("FOREIGN KEY (ID, Code)", "FOREIGN KEY ()"),
        valid.replace("REFERENCES dbo.Parent (ID, Code)", "REFERENCES dbo.Parent ()"),
        valid.replace("ON DELETE CASCADE", "ON DELETE INVALID"),
    ] {
        assert!(!check_all(&sql).is_empty(), "Invalid SQL accepted: {sql}");
    }
    let sql = format!("{valid}\r\nSELECTt 1;");
    let errors = check_all(&sql);
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].range.start, sql.find("SELECTt").unwrap());
}

#[test]
fn generated_default_constraint_scripts_pass_syntax_check_without_masking_errors() {
    use crate::{ddl::{object_script::{generate, ObjectScript}, metadata::{ColumnDefinition, TableDefinition},
        identifier_quoting::IdentifierQuoting}, diagram::{Diagram, models::{Schema, Dbms}}};
    let mut diagram = Diagram::new();
    diagram.add_table();
    let table = &mut diagram.tables[0];
    table.name = "Production.Example".into();
    table.columns[0].name = "Value".into();
    table.native = Some(TableDefinition { original_columns: table.columns.clone(),
        columns: [("Value".into(), ColumnDefinition::default())].into(), ..Default::default() });
    let id = table.id;
    let mut schema = Schema { tables: diagram.tables, relationships: vec![], procedures: Vec::new(), functions: Vec::new(), sequences: Vec::new(), synonyms: Vec::new(), catalog: Default::default(), views: vec![],
        refresh_baseline: None, island_names: vec![] };
    for expression in ["((0))", "(getdate())", "(newid())", "N'O''Brien \u{1f642}'", "(CONVERT(int, (1)))", "(NULL)", "(-1)"] {
        schema.tables[0].native.as_mut().unwrap().columns.get_mut("Value").unwrap().default = Some(("DF_Example_Value".into(), expression.into()));
        for quoting in [IdentifierQuoting::Always, IdentifierQuoting::WhenNeeded] {
            let sql = generate(&schema, crate::system(Dbms::SqlServer), &ObjectScript::Defaults(Some(id)), quoting).unwrap();
            assert!(check_all(&sql).is_empty(), "{sql}: {:?}", check_all(&sql));
            assert!(!check_all(&sql.replace(" FOR ", " FR ")).is_empty(), "Malformed FOR accepted");
        }
    }
    for sql in [
        "ALTER TABLE dbo.Example ADD CONSTRAINT DF_Example DEFAULT FOR Value;",
        "ALTER TABLE dbo.Example ADD CONSTRAINT DF_Example DEFAULT (0) FOR;",
        "ALTER TABLE dbo.Example ADD CONSTRAINT DF_Example DEFAULT (1 +) FOR Value;",
        "ALTER TABLE dbo.Example ADD CONSTRAINT DF_Example DEFAULT (0) FOR Value garbage;",
    ] {
        assert!(!check_all(sql).is_empty(), "Invalid SQL accepted: {sql}");
    }
}

#[test]
fn sql_server_constraint_state_statements_are_valid_and_checked() {
    for sql in [
        "ALTER TABLE Production.BillOfMaterials CHECK CONSTRAINT CK_BillOfMaterials_BOMLevel;",
        "ALTER TABLE dbo.Example NOCHECK CONSTRAINT CK_Example;",
        "ALTER TABLE [dbo].[Example] WITH CHECK CHECK CONSTRAINT [CK_Example];",
        "ALTER TABLE dbo.Example WITH NOCHECK CHECK CONSTRAINT CK_First, CK_Second;",
        "ALTER TABLE dbo.Example CHECK CONSTRAINT ALL;",
        "ALTER TABLE dbo.Example NOCHECK CONSTRAINT ALL;",
    ] {
        assert!(check_all(sql).is_empty(), "{sql}: {:?}", check_all(sql));
    }
    for sql in [
        "ALTER TABLE dbo.Example CHECK CONSTRAINT;",
        "ALTER TABLE dbo.Example CHECK CK_Example;",
        "ALTER TABLE dbo.Example NOCHECK CONSTRAINT CK_First,;",
        "ALTER TABLE dbo.Example WITH OF CHECK CONSTRAINT CK_Example;",
        "ALTER TABLE dbo.Example CHECK CONSTRAINT CK_Example unexpected;",
        "ALTER TABLE dbo.Example ADD CONSTRAINT CK_Example CHECK NOT FOR REPLICATON (ID > 0);",
        "ALTER TABLE dbo.Example ADD CONSTRAINT CK_Example CHECK NOT FOR REPLICATION ();",
        "ALTER TABLE dbo.Example ADD CONSTRAINT CK_Example CHECK NOT FOR REPLICATION (ID >);",
    ] {
        assert!(!check_all(sql).is_empty(), "Invalid SQL accepted: {sql}");
    }
    let sql = "ALTER TABLE dbo.Example CHECK CONSTRAINT CK_Example;\nSELECTt 1;";
    let errors = check_all(sql);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0].range.start, sql.find("SELECTt").unwrap());
}

#[test]
fn generated_check_scripts_have_no_false_syntax_findings_for_any_state() {
    use crate::{ddl::{object_script::{generate, ObjectScript}, metadata::{CheckDefinition, TableDefinition},
        identifier_quoting::IdentifierQuoting}, diagram::{Diagram, models::{Schema, Dbms}}};
    let mut diagram = Diagram::new();
    diagram.add_table();
    let table = &mut diagram.tables[0];
    table.name = "Production.BillOfMaterials".into();
    table.columns[0].name = "BOMLevel".into();
    table.native = Some(TableDefinition { original_columns: table.columns.clone(),
        checks: vec![CheckDefinition { name: "CK_BillOfMaterials_BOMLevel".into(),
            expression: "[BOMLevel] >= 0".into(), ..Default::default() }], ..Default::default() });
    let id = table.id;
    let mut schema = Schema { tables: diagram.tables, relationships: vec![], procedures: Vec::new(), functions: Vec::new(), sequences: Vec::new(), synonyms: Vec::new(), catalog: Default::default(), views: vec![],
        refresh_baseline: None, island_names: vec![] };
    for disabled in [false, true] {
        for untrusted in [false, true] {
            for replication in [false, true] {
                let check = &mut schema.tables[0].native.as_mut().unwrap().checks[0];
                check.disabled = disabled;
                check.untrusted = untrusted;
                check.not_for_replication = replication;
                for quoting in [IdentifierQuoting::Always, IdentifierQuoting::WhenNeeded] {
                    let sql = generate(&schema, crate::system(Dbms::SqlServer), &ObjectScript::Checks(Some(id)), quoting).unwrap();
                    assert!(check_all(&sql).is_empty(), "{sql}: {:?}", check_all(&sql));
                }
            }
        }
    }
}

#[test]
fn semicolon_free_tsql_checks_each_statement_without_splitting_valid_multiline_queries() {
    for sql in [
        "SELECT 1\nSELECT 2\nSELECT 3",
        "SET ANSI_NULLS ON\nSET QUOTED_IDENTIFIER ON\nSELECT 1",
        "SELECT\n  1 AS Value\nFROM\n  dbo.Example\nWHERE ID > 0\nSELECT 2",
        "SELECT (\n SELECT 1\n) AS Value\nSELECT 2",
        "WITH Example AS (\n SELECT 1 AS ID\n)\nSELECT ID FROM Example\nSELECT 2",
        "INSERT INTO dbo.Example (ID)\nSELECT 1\nSELECT 2",
        "IF 1 = 1\nSELECT 1\nELSE\nSELECT 2\nSELECT 3",
        "SELECT 'a\nSELECTt still inside a valid string' AS Value\nSELECT 2",
        "/* comment\nSELECTt not SQL\n*/\nSELECT 1\nSELECT 2",
    ] {
        assert!(check_all(sql).is_empty(), "{sql}: {:?}", check_all(sql));
    }
}

#[test]
fn syntax_failure_recovers_at_later_statement_lines_without_semicolons() {
    for sql in [
        "SELECTt 1\nSELECTt 2\nSELECTt 3",
        "SELECT (1\nSELECTt 2\nSELECTt 3",
        "SELECT * FROM\nSELECTt 2\nSELECTt 3",
        "gibberish @@@\n  SELECTt 2\n\tSELECTt 3",
    ] {
        let errors = check_all(sql);
        assert_eq!(errors.len(), 3, "{sql}: {errors:?}");
        assert!(!errors[0].tentative, "{sql}: {errors:?}");
        assert!(errors[1..].iter().all(|error| error.tentative));
        for (error, text) in errors[1..].iter().zip(["SELECTt 2", "SELECTt 3"]) {
            assert_eq!(error.range.start, sql[..sql.find(text).unwrap()].chars().count());
        }
    }
    let sql = "SELECTt 1\nSELECT 2\nSELECTt 3;\nSELECTt 4";
    let errors = check_all(sql);
    assert_eq!(errors.len(), 3, "{errors:?}");
    assert!(errors[1].tentative);
    assert!(!errors[2].tentative, "A semicolon restores a definite statement boundary");
}

#[test]
fn lexical_errors_also_resume_on_sql_looking_lines_and_preserve_unicode_positions() {
    for broken in ["SELECT 'unfinished", "SELECT [unfinished", "SELECT \"unfinished", "/* unfinished"] {
        let sql = format!("SELECT N'é';\r\n{broken}\r\n  SELECTt 2\r\nSELECTt 3;");
        let errors = check_all(&sql);
        assert_eq!(errors.len(), 3, "{sql}: {errors:?}");
        assert!(!errors[0].tentative);
        for (error, text) in errors[1..].iter().zip(["SELECTt 2", "SELECTt 3"]) {
            assert!(error.tentative);
            assert_eq!(error.range.start, sql[..sql.find(text).unwrap()].chars().count());
        }
    }
}

#[test]
fn unterminated_comments_keep_earlier_errors_and_resume_with_tentative_findings() {
    let sql = "SELECTt N'é';\n/* unfinished explanation\nordinary prose\n  SELECTt 2;\nSELECT 3;\nSELECTt 4;";
    let errors = check_all(sql);
    assert_eq!(errors.len(), 4, "{errors:?}");
    assert!(!errors[0].tentative);
    assert!(!errors[1].tentative);
    assert_eq!(sql.chars().skip(errors[1].range.start).take(errors[1].range.len()).collect::<String>(), "/*");
    assert!(errors[1].message.contains("missing '*/'"));
    for (error, expected) in errors[2..].iter().zip(["SELECTt 2", "SELECTt 4"]) {
        assert!(error.tentative);
        assert_eq!(error.range.start, sql[..sql.find(expected).unwrap()].chars().count());
        assert!(actions(sql, Some(error)).is_empty(), "Do not offer edits inside potentially commented-out SQL");
    }
    let corrected = sql.replace("unfinished explanation\nordinary prose", "unfinished explanation\nordinary prose */");
    let errors = check_all(&corrected);
    assert!(errors.iter().all(|error| !error.tentative));
}

#[test]
fn comment_recovery_handles_nested_multiple_comments_unicode_and_crlf_offsets() {
    let sql = "SELECT N'é';\r\n/* outer /* nested */\r\n\tSELECTt 2;\r\n/* second\r\n  SELECTt 4;";
    let errors = check_all(sql);
    assert_eq!(errors.len(), 4, "{errors:?}");
    let starts = ["/* outer", "SELECTt 2", "/* second", "SELECTt 4"].map(|text|
        sql[..sql.find(text).unwrap()].chars().count());
    assert_eq!(errors.iter().map(|error| error.range.start).collect::<Vec<_>>(), starts);
    assert!(!errors[0].tentative);
    assert!(errors[1..].iter().all(|error| error.tentative));
    for sql in ["/* unfinished", "/* unfinished\nprose only\n", "/* /* nested */"] {
        let errors = check_all(sql);
        assert_eq!(errors.len(), 1, "{sql}: {errors:?}");
        assert_eq!(errors[0].range, 0..2);
    }
}

#[test]
fn comment_recovery_does_not_reinterpret_valid_comments_or_literal_comment_markers() {
    for sql in [
        "/* comment\nSELECTt 1;\n/* nested */\n*/\nSELECT 2;",
        "SELECT N'/* not a comment'; SELECT 2;",
        "-- /* not a block comment\nSELECT 2;",
        "/* comment\nSELECTt 1;\n*/",
    ] {
        assert!(check_all(sql).is_empty(), "{sql}: {:?}", check_all(sql));
    }
    let sql = "SELECTt 1;\nSELECT 'unterminated";
    let errors = check_all(sql);
    assert_eq!(errors.len(), 2, "{errors:?}");
    assert_eq!(errors[0].range, 0..7, "Tokenizer failures must not erase earlier syntax findings");
    assert!(errors.iter().all(|error| !error.tentative));
}

#[test]
fn inline_sql_server_keys_accept_valid_index_options_without_hiding_errors() {
    let sql = "-- \u{1f642}\r\nSET ANSI_NULLS ON;
IF SCHEMA_ID(N'dbo') IS NULL EXEC(N'CREATE SCHEMA dbo');
CREATE TABLE dbo.AWBuildVersion (
    SystemInformationID tinyint IDENTITY(1,1) NOT NULL,
    [Database Version] nvarchar(25) COLLATE SQL_Latin1_General_CP1_CI_AS NOT NULL,
    VersionDate datetime NOT NULL,
    ModifiedDate datetime NOT NULL CONSTRAINT DF_AWBuildVersion_ModifiedDate DEFAULT (getdate()),
    CONSTRAINT PK_AWBuildVersion_SystemInformationID PRIMARY KEY CLUSTERED (SystemInformationID ASC)
        WITH (PAD_INDEX = OFF, IGNORE_DUP_KEY = OFF, STATISTICS_NORECOMPUTE = OFF, ALLOW_ROW_LOCKS = ON, ALLOW_PAGE_LOCKS = ON) ON [PRIMARY],
    CONSTRAINT UQ_Version UNIQUE NONCLUSTERED ([Database Version] DESC) WITH (FILLFACTOR = 80) ON [PRIMARY]
) ON [PRIMARY];";
    assert!(check_all(sql).is_empty(), "{:?}", check_all(sql));
    for sql in [
        sql.replace("PAD_INDEX = OFF", "PAD_INDEX = OF"),
        sql.replace("PAD_INDEX = OFF", "PAD_INDX = OFF"),
        sql.replace("FILLFACTOR = 80", "FILLFACTOR = 101"),
        sql.replace("CLUSTERED (SystemInformationID ASC)", "CLUSTERED ()"),
        sql.replace("VersionDate datetime NOT NULL,", "VersionDate datetime NOT NULL"),
        sql.replace(") ON [PRIMARY];", ") ON;"),
    ] {
        assert!(!check_all(&sql).is_empty(), "Invalid SQL accepted: {sql}");
    }
    let sql = format!("{sql}\r\nSELECTt 2;");
    let errors = check_all(&sql);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0].range.start, sql[..sql.find("SELECTt").unwrap()].chars().count());
}

#[test]
fn accepts_sql_server_key_and_rowstore_index_options_without_masking_invalid_sql() {
    let options = "WITH (PAD_INDEX = OFF, IGNORE_DUP_KEY = OFF, ALLOW_ROW_LOCKS = ON, ALLOW_PAGE_LOCKS = ON, FILLFACTOR = 80) ON [PRIMARY]";
    let valid = [
        format!("ALTER TABLE dbo.AWBuildVersion ADD CONSTRAINT PK_AWBuildVersion_SystemInformationID PRIMARY KEY CLUSTERED (SystemInformationID ASC) {options};"),
        format!("ALTER TABLE dbo.DatabaseLog ADD CONSTRAINT PK_DatabaseLog_DatabaseLogID PRIMARY KEY NONCLUSTERED (DatabaseLogID ASC) {options};"),
        format!("ALTER TABLE dbo.ErrorLog ADD CONSTRAINT PK_ErrorLog_ErrorLogID PRIMARY KEY CLUSTERED (ErrorLogID DESC) {options};"),
        format!("ALTER TABLE dbo.Example ADD CONSTRAINT UQ_Example UNIQUE NONCLUSTERED (Name ASC, ID DESC) {options};"),
        format!("CREATE UNIQUE NONCLUSTERED INDEX AK_Department_Name ON HumanResources.Department (Name ASC) {options};"),
        format!("CREATE NONCLUSTERED INDEX IX_Name ON dbo.Example (Name DESC) INCLUDE (OtherName) WHERE ID > 0 {options};"),
        "CREATE CLUSTERED INDEX IX_Example ON dbo.Example (ID);".into(),
    ];
    let sql = valid.join("\n\n");
    assert!(check_all(&sql).is_empty(), "{:?}", check_all(&sql));
    for sql in [
        valid[0].replace("PAD_INDEX = OFF", "PAD_INDEX = OF"),
        valid[0].replace("FILLFACTOR = 80", "FILLFACTOR = 101"),
        valid[0].replace("PAD_INDEX = OFF", "PAD_INDX = OFF"),
        valid[0].replace("WITH (PAD_INDEX", "WITH PAD_INDEX"),
        valid[0].replace("CLUSTERED (SystemInformationID ASC)", "CLUSTERED ()"),
        valid[0].replace("ON [PRIMARY]", "ON"),
        valid[0].replace("WITH (PAD_INDEX", "WTH (PAD_INDEX"),
        valid[4].replace("(Name ASC)", "()"),
        valid[5].replace("INCLUDE (OtherName)", "INCLUDE ()"),
        valid[5].replace("WHERE ID > 0", "WHERE ID >"),
    ] {
        assert!(!check_all(&sql).is_empty(), "Invalid SQL accepted: {sql}");
    }
}

#[test]
fn generated_rowstore_index_folder_scripts_have_no_false_syntax_diagnostics() {
    use crate::ddl::metadata::{IndexDefinition, TableDefinition};
    use crate::ddl::object_script::{generate, ObjectScript};
    use crate::diagram::{Diagram, models::{Dbms, Schema}};
    let mut diagram = Diagram::new();
    for suffix in ["First", "Second", "Third"] {
        diagram.add_table();
        let table = diagram.tables.last_mut().unwrap();
        table.name = format!("dbo.{suffix}");
        table.columns[0].name = "ID".into();
        table.columns[0].data_type = "int".into();
        let options = " WITH (PAD_INDEX = OFF, IGNORE_DUP_KEY = OFF, ALLOW_ROW_LOCKS = ON, ALLOW_PAGE_LOCKS = ON)".to_owned();
        table.native = Some(TableDefinition {
            original_columns: table.columns.clone(),
            indexes: vec![
                IndexDefinition { name: format!("PK_{suffix}"), primary: true, unique: true,
                    kind: "CLUSTERED".into(), columns: vec![("ID".into(), false)], options: options.clone(),
                    storage: " ON [PRIMARY]".into(), ..Default::default() },
                IndexDefinition { name: format!("IX_{suffix}"), kind: "NONCLUSTERED".into(),
                    columns: vec![("ID".into(), true)], options, disabled: true, filter: Some("ID > 0".into()),
                    storage: " ON [PRIMARY]".into(), ..Default::default() },
            ], ..Default::default()
        });
    }
    let schema = Schema { tables: diagram.tables, relationships: vec![], procedures: Vec::new(), functions: Vec::new(), sequences: Vec::new(), synonyms: Vec::new(), catalog: Default::default(), views: vec![],
        refresh_baseline: None, island_names: vec![] };
    for quoting in [crate::ddl::identifier_quoting::IdentifierQuoting::Always,
        crate::ddl::identifier_quoting::IdentifierQuoting::WhenNeeded] {
        let sql = generate(&schema, crate::system(Dbms::SqlServer), &ObjectScript::Indexes(None), quoting).unwrap();
        assert!(check_all(&sql).is_empty(), "{:?}\n{sql}", check_all(&sql));
        for table in &schema.tables {
            let sql = generate(&schema, crate::system(Dbms::SqlServer), &ObjectScript::Table(table.id), quoting).unwrap();
            assert!(check_all(&sql).is_empty(), "{:?}\n{sql}", check_all(&sql));
        }
    }
}

#[test]
fn syntax_recovery_reports_each_repeated_error_and_keeps_original_character_offsets() {
    let statement = "ALTER TABLE dbo.Example ADD CONSTRAINT PK_Example PRIMARY KEY CLUSTERED (ID ASC) WITH (PAD_INDEX = OF) ON [PRIMARY];";
    let sql = format!("SELECT N'é;'; -- a semicolon ; is not a statement boundary\n{statement}\nSELECT 1;\n{statement}\n/* ; */\n{statement}");
    let errors = check_all(&sql);
    assert_eq!(errors.len(), 3, "{errors:?}");
    let expected = sql.match_indices("= OF)").map(|(offset, _)| sql[..offset + 2].chars().count()).collect::<Vec<_>>();
    assert_eq!(errors.iter().map(|error| error.range.start).collect::<Vec<_>>(), expected);
    for error in &errors {
        assert_eq!(sql.chars().skip(error.range.start).take(error.range.len()).collect::<String>(), "OF");
    }
    // Missing operands can consume a semicolon before returning an error.
    // Recovery must not swallow the following statement as well.
    let sql = "SELECT * FROM;\nSELECTt 2;\nSELECT * FROM;\nSELECTt 4";
    assert_eq!(check_all(sql).len(), 4, "{:?}", check_all(sql));
}

#[test]
fn keyword_fixes_remain_available_when_other_statements_have_errors() {
    let sql = "SELECTt 1;\nSELECTt 2;\nSELECTt 3;";
    let errors = check_all(sql);
    assert_eq!(errors.len(), 3);
    let mut fixed = sql.to_owned();
    for error in errors.iter().rev() {
        let fixes = actions(sql, Some(error));
        assert_eq!(fixes.len(), 1);
        apply(&mut fixed, &fixes[0]);
    }
    assert_eq!(fixed, "SELECT 1;\nSELECT 2;\nSELECT 3;");
    assert!(check_all(&fixed).is_empty());
}

#[test]
fn quick_actions_fix_typos_and_offer_non_error_suggestions() {
    for sql in ["SELECTt 1", "SELCT 1", "SELECT 'é';\nSELECTt 2"] {
        let error = check(sql).unwrap();
        let fixes = actions(sql, Some(&error));
        assert_eq!(fixes.len(), 1, "{sql}");
        let mut fixed = sql.to_owned();
        apply(&mut fixed, &fixes[0]);
        assert!(check(&fixed).is_none(), "{fixed}");
    }
    let sql = "SELECT * FROM";
    assert!(actions(sql, check(sql).as_ref()).is_empty());
    let mut sql = " select 1".to_owned();
    let suggestions = actions(&sql, None);
    assert_eq!(suggestions.len(), 1);
    apply(&mut sql, &suggestions[0]);
    assert_eq!(sql, " SELECT 1");
    assert!(actions("SELECT 1", None).is_empty());
    assert!(actions("SELECT 'SELECTt'", None).is_empty());
}

#[test]
fn checks_sql_server_syntax_without_resolving_objects() {
    for sql in [
        "",
        "-- SELECTt",
        "SELECT TOP (1000) [Name] FROM [db].[Person].[AddressType]",
        "SELECT N'hello'; SELECT 2",
        "BEGIN TRANSACTION; UPDATE dbo.Person SET Name = 'X'; ROLLBACK;",
        "SELECT 'é';\nSELECT [Name] FROM dbo.Person",
    ] {
        assert!(check(sql).is_none(), "{sql}: {:?}", check(sql));
    }
    let error = check("SELECTt TOP (1000) [AddressTypeID]").unwrap();
    assert_eq!(error.range, 0..7);
    assert!(check("SELECT * FROM").is_some());
    let incomplete = "SELECT * FROM";
    let error = check(incomplete).unwrap();
    assert!(error.range.start <= error.range.end && error.range.end <= incomplete.chars().count(),
        "Missing-token diagnostics must remain inside the document, including EOF");
    assert!(check("SELECT (1").is_some());
    assert!(check("SELECT 'unfinished").is_some());
    assert!(check("SELECT 1 /* unfinished").is_some());
    let error = check("SELECT 'é';\nSELECTt 1").unwrap();
    assert_eq!(error.range, 12..19);
}

#[test]
fn accepts_sql_server_conditional_dynamic_execution_without_hiding_errors() {
    for sql in [
        "IF SCHEMA_ID(N'HumanResources') IS NULL EXEC(N'CREATE SCHEMA [HumanResources]');",
        "SET ANSI_NULLS ON;\nIF SCHEMA_ID(N'Person') IS NULL EXEC(N'CREATE SCHEMA [Person]');\nSELECT 1;",
        "IF NOT EXISTS (SELECT 1 FROM sys.schemas WHERE name = N'Sales') EXECUTE(N'CREATE SCHEMA [Sales]');",
        "EXEC(N'SELECT ''escaped''');",
        "IF 1 = 1 SELECT 1 ELSE SELECT 2;",
    ] {
        assert!(check(sql).is_none(), "{sql}: {:?}", check(sql));
    }
    for sql in [
        "IF SCHEMA_ID(N'Person') IS NULL EXEC(N'CREATE SCHEMA [Person]';",
        "IF SCHEMA_ID(N'Person') IS NULL EXEC();",
        "IF IS NULL EXEC(N'SELECT 1');",
        "IF 1 = 1 SELECT * FROM;",
        "EXEC(N'SELECT 1'); SELECTt 2;",
        "EXEC(N'unfinished);",
    ] {
        assert!(check(sql).is_some(), "{sql}");
    }
    let sql = "IF SCHEMA_ID(N'Person') IS NULL EXEC(N'CREATE SCHEMA [Person]');\nSELECTt 1";
    let error = check(sql).unwrap();
    assert_eq!(
        sql.chars()
            .skip(error.range.start)
            .take(error.range.len())
            .collect::<String>(),
        "SELECTt"
    );
}

#[test]
fn generated_model_table_script_has_no_false_syntax_diagnostic() {
    let mut diagram = crate::diagram::Diagram::new();
    let parent = diagram.add_table();
    let child = diagram.add_table();
    diagram.tables[0].name = "HumanResources.Example".into();
    diagram.tables[1].name = "HumanResources.Child".into();
    diagram.relationships.push(crate::diagram::Relationship {
        id: diagram.next_id,
        from_table: child,
        from_column: diagram.tables[1].columns[0].id,
        to_table: parent,
        to_column: diagram.tables[0].columns[0].id,
        foreign_key: None,
    });
    let logical = crate::diagram::models::Schema {
        tables: diagram.tables,
        relationships: diagram.relationships,
        procedures: Vec::new(), functions: Vec::new(), sequences: Vec::new(), synonyms: Vec::new(), catalog: Default::default(), views: Vec::new(),
        refresh_baseline: None,
        island_names: vec![],
    };
    let physical =
        crate::physical_generation::generate(&logical, crate::system(crate::diagram::models::Dbms::SqlServer))
            .unwrap();
    let sql =
        crate::ddl::script_tables(&physical, crate::system(crate::diagram::models::Dbms::SqlServer), Default::default()).unwrap();
    assert!(sql.contains("WITH CHECK ADD FOREIGN KEY"));
    assert!(check(&sql).is_none(), "{:?}", check(&sql));
}

#[test]
fn accepts_checked_foreign_keys_and_preserves_real_error_locations() {
    let valid = "ALTER TABLE [Production].[ProductDocument] WITH CHECK ADD FOREIGN KEY ([ProductID]) REFERENCES [Production].[Product] ([ProductID]);";
    for sql in [
            valid.to_owned(),
            valid.replace("WITH CHECK", "WITH NOCHECK"),
            valid.replace("ADD FOREIGN", "ADD CONSTRAINT [FK_Product] FOREIGN"),
            "ALTER TABLE dbo.Example WITH /* validate */ CHECK ADD CONSTRAINT CK_Example CHECK (ID > 0);".into(),
        ] { assert!(check(&sql).is_none(), "{sql}: {:?}", check(&sql)); }
    for sql in [
        valid.replace("WITH CHECK", "WITH CHEK"),
        valid.replace("([ProductID]) REFERENCES", "() REFERENCES"),
        valid.replace(
            "REFERENCES [Production].[Product] ([ProductID])",
            "REFERENCES",
        ),
        "ALTER TABLE dbo.Example WITH CHECK ADD;".into(),
    ] {
        assert!(check(&sql).is_some(), "{sql}");
    }
    let sql = format!("{valid}\nSELECTt 1");
    let error = check(&sql).unwrap();
    assert_eq!(
        sql.chars()
            .skip(error.range.start)
            .take(error.range.len())
            .collect::<String>(),
        "SELECTt"
    );
    assert!(check("SELECT 'ALTER TABLE dbo.Example WITH CHECK ADD';").is_none());
}

#[test]
fn postgres_queries_use_the_postgres_parser() {
    let pg = crate::system(er_diagrams::test_support::diagram::models::Dbms::PostgreSql);
    let sql = "SELECT a.first_name::text, $$x$$ FROM actor a ORDER BY 1 LIMIT 5 OFFSET 2;\nSELECT 1;";
    assert!(check_all_in(pg, sql).is_empty());
    let errors = check_all_in(pg, "SELEC 1;\nSELECT * FROM actor LIMIT;\nSELECT 2;");
    assert_eq!(errors.len(), 2);
    assert_eq!(errors[0].range.start, 0);
    assert!(!check_all_in(pg, "SELECT 'open").is_empty());
    let fixes = actions_in(pg, "SELEC 1", errors.first());
    assert!(fixes.iter().any(|fix| fix.replacement == "SELECT"));
}
