use super::*;
use egui::text::CharIndex;

fn casing_actions(
    sql: &str,
    schema: &Schema,
    database: &str,
) -> Vec<super::super::query_syntax::QuickAction> {
    let referenced = referenced_databases(sql);
    let mut schemas = vec![(database, database, schema)];
    for name in &referenced {
        if name != database && same_case_insensitive(name, database) {
            schemas.push((name.as_str(), database, schema));
        }
    }
    super::casing_actions(sql, &schemas, database)
        .into_iter()
        .filter(|action| !action.title.starts_with("Match all column casing"))
        .collect()
}

fn schema() -> Schema {
    let mut diagram = crate::diagram::Diagram::new();
    diagram.add_table();
    diagram.tables[0].schema_name = Some("dbo".into());
    diagram.tables[0].name = "Customers".into();
    diagram.tables[0].columns[0].name = "CustomerID".into();
    let mut name = diagram.tables[0].columns[0].clone();
    name.name = "Full Name".into();
    diagram.tables[0].columns.push(name);
    diagram.add_table();
    diagram.tables[1].schema_name = Some("sales".into());
    diagram.tables[1].name = "Orders".into();
    diagram.tables[1].columns[0].name = "OrderID".into();
    Schema {
        tables: diagram.tables,
        relationships: vec![],
        procedures: Vec::new(), functions: Vec::new(), sequences: Vec::new(), synonyms: Vec::new(), catalog: Default::default(), views: Vec::new(),
        refresh_baseline: None,
        island_names: vec![],
    }
}

fn complete(sql_with_cursor: &str) -> Vec<String> {
    complete_with_wrap(sql_with_cursor, true)
}

fn complete_with_wrap(sql_with_cursor: &str, wrap: bool) -> Vec<String> {
    let byte = sql_with_cursor.find('|').unwrap();
    let mut sql = sql_with_cursor.to_owned();
    sql.remove(byte);
    let end = sql[..byte].chars().count();
    let start = sql[..byte]
        .chars()
        .enumerate()
        .filter(|(_, c)| boundary(*c))
        .last()
        .map_or(0, |(i, _)| i + 1);
    let word: String = sql.chars().skip(start).take(end - start).collect();
    suggestions(
        &egui::CompletionQuery {
            text: &sql,
            word: &word,
            word_range: CharIndex(start)..CharIndex(end),
        },
        &schema(),
        "AdventureWorks",
        wrap,
    )
    .into_iter()
    .map(|s| s.insert)
    .collect()
}

#[test]
fn suggests_tables_schemas_columns_and_aliases() {
    assert_eq!(complete("SELECT * FROM cus|"), vec!["[dbo].[Customers]"]);
    assert_eq!(complete("SELECT * FROM adven|"), vec!["[AdventureWorks]"]);
    assert_eq!(
        complete("SELECT * FROM AdventureWorks.dbo.c|"),
        vec!["[Customers]"]
    );
    assert_eq!(complete("SELECT * FROM dbo.c|"), vec!["[Customers]"]);
    assert_eq!(
        complete("SELECT c.| FROM [dbo].[Customers] AS c"),
        vec!["[CustomerID]", "[Full Name]"]
    );
    assert_eq!(
        complete("SELECT c.f| FROM dbo.Customers c"),
        vec!["[Full Name]"]
    );
    assert_eq!(
        complete("SELECT c.[f| FROM dbo.Customers c"),
        vec!["[Full Name]"]
    );
    assert_eq!(
        complete("SELECT ord| FROM sales.Orders"),
        vec!["[OrderID]", "[sales].[Orders]"]
    );
    assert_eq!(
        complete("SELECT * FROM [sales].[Orders] o WHERE o.[ord|"),
        vec!["[OrderID]"]
    );
}

#[test]
fn completion_uses_separate_dotted_schema_and_table_names() {
    let mut schema = schema();
    schema.tables[0].schema_name = Some("odd.schema".into());
    schema.tables[0].name = "item".into();
    schema.tables[1].schema_name = Some("odd".into());
    schema.tables[1].name = "schema.item".into();
    let sql = "SELECT * FROM \"odd.schema\".item i JOIN odd.\"schema.item\" j ON i.CustomerID = j.OrderID";
    let (first_tokens, _) = tokens(sql);
    let found = aliases(&first_tokens, &schema, sql.len(), crate::system(crate::diagram::models::Dbms::DuckDb));
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].1.id, schema.tables[0].id);
    assert_eq!(found[1].1.id, schema.tables[1].id);

    let text = "SELECT * FROM it";
    let query = egui::CompletionQuery {
        text,
        word: "it",
        word_range: CharIndex(text.len() - 2)..CharIndex(text.len()),
    };
    let names: Vec<_> = suggestions_in(crate::system(crate::diagram::models::Dbms::DuckDb), &query, &schema, "", false)
        .into_iter().map(|suggestion| suggestion.insert).collect();
    assert!(names.contains(&"\"odd.schema\".item".to_owned()));
    let names: Vec<_> = suggestions_in(crate::system(crate::diagram::models::Dbms::SqlServer), &query, &schema, "", false)
        .into_iter().map(|suggestion| suggestion.insert).collect();
    assert!(names.contains(&"[odd.schema].item".to_owned()));
    let sql = "SELECT * FROM [odd.schema].item i JOIN odd.[schema.item] j ON i.CustomerID = j.OrderID";
    let (tokens, _) = tokens(sql);
    let found = aliases(&tokens, &schema, sql.len(), crate::system(crate::diagram::models::Dbms::SqlServer));
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].1.id, schema.tables[0].id);
    assert_eq!(found[1].1.id, schema.tables[1].id);
}

#[test]
fn sql_server_completion_does_not_split_unqualified_dotted_names() {
    let mut schema = schema();
    schema.tables[0].schema_name = None;
    schema.tables[0].name = "dbo.item".into();
    schema.tables[1].schema_name = Some("dbo".into());
    schema.tables[1].name = "item".into();
    let system = crate::system(crate::diagram::models::Dbms::SqlServer);
    let sql = "SELECT * FROM [dbo.item] a JOIN dbo.item b ON a.CustomerID = b.OrderID";
    let (tokens, _) = tokens(sql);
    let found = aliases(&tokens, &schema, sql.len(), system);
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].1.id, schema.tables[0].id);
    assert_eq!(found[1].1.id, schema.tables[1].id);
    let text = "SELECT * FROM dbo";
    let query = egui::CompletionQuery {
        text,
        word: "dbo",
        word_range: CharIndex(text.len() - 3)..CharIndex(text.len()),
    };
    let names: Vec<_> = suggestions_in(system, &query, &schema, "", false)
        .into_iter().map(|suggestion| suggestion.insert).collect();
    assert!(names.contains(&"[dbo.item]".into()), "{names:?}");
}

#[test]
fn postgres_completion_keeps_dotted_table_names_unqualified() {
    let mut schema = schema();
    schema.tables[0].schema_name = None;
    schema.tables[0].name = "public.item".into();
    schema.tables[1].schema_name = Some("public".into());
    schema.tables[1].name = "item".into();
    let system = crate::system(crate::diagram::models::Dbms::PostgreSql);
    let sql = "SELECT * FROM \"public.item\" a JOIN public.item b ON a.CustomerID = b.OrderID";
    let (tokens, _) = tokens(sql);
    let found = aliases(&tokens, &schema, sql.len(), system);
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].1.id, schema.tables[0].id);
    assert_eq!(found[1].1.id, schema.tables[1].id);
}

#[test]
fn postgres_completion_resolves_quoted_and_unquoted_case_distinct_names() {
    let mut schema = schema();
    for table in &mut schema.tables { table.schema_name = Some("public".into()); }
    schema.tables[0].name = "item".into();
    schema.tables[0].columns[0].name = "lower_column".into();
    schema.tables[1].name = "Item".into();
    schema.tables[1].columns[0].name = "upper_column".into();
    let system = crate::system(crate::diagram::models::Dbms::PostgreSql);
    let sql = "SELECT * FROM PUBLIC.ITEM a JOIN public.\"Item\" \"B\" ON a.lower_column = \"B\".upper_column";
    let (tokens, _) = tokens(sql);
    let found = aliases(&tokens, &schema, sql.len(), system);
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].1.id, schema.tables[0].id);
    assert_eq!(found[1].1.id, schema.tables[1].id);
    let text = "SELECT \"B\". FROM PUBLIC.ITEM a JOIN public.\"Item\" \"B\" ON true";
    let end = text.find(". ").unwrap() + 1;
    let query = egui::CompletionQuery { text, word: "", word_range: CharIndex(end)..CharIndex(end) };
    let result: Vec<_> = suggestions_in(system, &query, &schema, "", false)
        .into_iter().map(|suggestion| suggestion.insert).collect();
    assert!(result.contains(&"upper_column".to_owned()), "{result:?}");
    assert!(!result.contains(&"lower_column".to_owned()), "{result:?}");
}

#[test]
fn avoids_strings_comments_other_statements_and_partial_suffixes() {
    for sql in [
        "SELECT 'cus|'",
        "SELECT 1 -- cus|",
        "SELECT /* cus| */ 1",
        "SELECT cus|tomers",
        "SELECT c.[f|] FROM dbo.Customers c",
        "SELECT x.|; SELECT * FROM dbo.Customers x",
    ] {
        assert!(complete(sql).is_empty(), "{sql}");
    }
    assert_eq!(
        complete("SELECT 'é'; SELECT * FROM cus|"),
        vec!["[dbo].[Customers]"]
    );
}

#[test]
fn quotes_sql_server_identifiers_safely() {
    assert_eq!(er_diagrams::test_support::dbms::sql_server::dialect::quote("odd]name"), "[odd]]name]");
}

#[test]
fn casing_actions_resolve_schema_names_and_preserve_quoting() {
    let sql = "SELECT c.customerid, c.[full name], c.\"customerid\" FROM [adventureworks].[DBO].[customers] AS c";
    let actions = casing_actions(sql, &schema(), "AdventureWorks");
    assert_eq!(actions.len(), 6);
    let mut fixed = sql.to_owned();
    let mut ordered: Vec<_> = actions.iter().collect();
    ordered.sort_by_key(|action| std::cmp::Reverse(action.range.start));
    for action in ordered {
        super::super::query_syntax::apply(&mut fixed, action);
    }
    assert_eq!(
        fixed,
        "SELECT c.CustomerID, c.[Full Name], c.\"CustomerID\" FROM [AdventureWorks].[dbo].[Customers] AS c"
    );
}

#[test]
fn cross_database_casing_uses_each_referenced_schema() {
    let local = schema();
    let mut remote = schema();
    remote.tables[0].columns[0].name = "RemoteID".into();
    let sql = "SELECT r.remoteid, l.customerid FROM [otherdb].[DBO].[customers] r JOIN AdventureWorks.dbo.Customers l ON r.remoteid = l.customerid";
    assert_eq!(referenced_databases(sql), vec!["otherdb", "AdventureWorks"]);
    let actions = super::casing_actions(
        sql,
        &[
            ("AdventureWorks", "AdventureWorks", &local),
            ("otherdb", "OtherDb", &remote),
        ],
        "AdventureWorks",
    );
    let mut ordered: Vec<_> = actions
        .iter()
        .filter(|action| !action.title.starts_with("Match all column casing"))
        .collect();
    ordered.sort_by_key(|action| std::cmp::Reverse(action.range.start));
    let mut fixed = sql.to_owned();
    for action in ordered {
        super::super::query_syntax::apply(&mut fixed, action);
    }
    assert_eq!(
        fixed,
        "SELECT r.RemoteID, l.CustomerID FROM [OtherDb].[dbo].[Customers] r JOIN AdventureWorks.dbo.Customers l ON r.RemoteID = l.CustomerID"
    );
    assert!(
        super::casing_actions(
            "SELECT remoteid FROM otherdb.dbo.Customers",
            &[("AdventureWorks", "AdventureWorks", &local)],
            "AdventureWorks"
        )
        .is_empty()
    );
    assert!(
        referenced_databases(
            "SELECT 'FROM x.dbo.t'; -- FROM y.dbo.t\n SELECT * FROM server.db.dbo.t"
        )
        .is_empty()
    );
    assert!(referenced_databases("SELECT * FROM [unfinished.dbo.table").is_empty());
}

#[test]
fn screenshot_query_suggests_cross_database_column_casing() {
    let mut diagram = crate::diagram::Diagram::new();
    diagram.add_table();
    diagram.tables[0].schema_name = Some("Person".into());
    diagram.tables[0].name = "AddressType".into();
    diagram.tables[0].columns[0].name = "Name".into();
    let remote = Schema {
        tables: diagram.tables,
        relationships: vec![],
        procedures: Vec::new(), functions: Vec::new(), sequences: Vec::new(), synonyms: Vec::new(), catalog: Default::default(), views: Vec::new(),
        refresh_baseline: None,
        island_names: vec![],
    };
    let sql = "SELECT TOP (1000) [AddressTypeID]\n,[NamE]\n,[rowguid]\n,[ModifiedDate]\nFROM [AdventureWorks2025].[Person].[AddressType]";
    let actions = super::casing_actions(
        sql,
        &[("AdventureWorks2025", "AdventureWorks2025", &remote)],
        "AdventureWorks",
    );
    assert_eq!(actions.len(), 1);
    let mut fixed = sql.to_owned();
    super::super::query_syntax::apply(&mut fixed, &actions[0]);
    assert!(fixed.contains("[Name]"));
}

#[test]
fn match_all_columns_changes_only_resolved_columns_across_statements() {
    let local = schema();
    let mut remote = schema();
    remote.tables[0].columns[0].name = "RemoteID".into();
    let sql = "SELECT N'é', c.[customerid], c.\"full name\" FROM [DBO].[customers] c WHERE c.customerid = 1; \
                   SELECT r.remoteid FROM [otherdb].dbo.Customers r -- customerid";
    let schemas = [
        ("AdventureWorks", "AdventureWorks", &local),
        ("otherdb", "OtherDb", &remote),
    ];
    let actions = super::casing_actions(sql, &schemas, "AdventureWorks");
    let bulk = actions
        .iter()
        .find(|action| action.title == "Match all column casing (4 changes)")
        .unwrap();
    let mut fixed = sql.to_owned();
    super::super::query_syntax::apply(&mut fixed, bulk);
    assert_eq!(
        fixed,
        "SELECT N'é', c.[CustomerID], c.\"Full Name\" FROM [DBO].[customers] c WHERE c.CustomerID = 1; \
                   SELECT r.RemoteID FROM [otherdb].dbo.Customers r -- customerid"
    );
    assert!(
        super::casing_actions(&fixed, &schemas, "AdventureWorks")
            .iter()
            .all(|action| !action.title.starts_with("Match all column casing"))
    );
}

#[test]
fn match_all_columns_skips_ambiguous_names() {
    let mut local = schema();
    local.tables[1].columns[0].name = "CustomerID".into();
    let sql = "SELECT customerid, c.customerid, c.[full name] FROM dbo.Customers c JOIN sales.Orders o ON 1=1";
    let actions = super::casing_actions(sql, &[("db", "db", &local)], "db");
    let bulk = actions
        .iter()
        .find(|action| action.title == "Match all column casing (2 changes)")
        .unwrap();
    let mut fixed = sql.to_owned();
    super::super::query_syntax::apply(&mut fixed, bulk);
    assert_eq!(
        fixed,
        "SELECT customerid, c.CustomerID, c.[Full Name] FROM dbo.Customers c JOIN sales.Orders o ON 1=1"
    );
}

#[test]
fn casing_actions_are_conservative_and_handle_unicode_offsets() {
    let sql = "SELECT 'é', customerid FROM dbo.Customers -- customerid";
    let actions = casing_actions(sql, &schema(), "AdventureWorks");
    assert_eq!(actions.len(), 1);
    let mut fixed = sql.to_owned();
    super::super::query_syntax::apply(&mut fixed, &actions[0]);
    assert_eq!(
        fixed,
        "SELECT 'é', CustomerID FROM dbo.Customers -- customerid"
    );
    for sql in [
        "SELECT CustomerID FROM dbo.Customers",
        "SELECT customerid FROM unknown.Customers",
        "SELECT customerid FROM dbo.Customers, sales.Orders",
        "SELECT customerid FROM dbo.Customers WHERE EXISTS (SELECT 1)",
        "WITH c AS (SELECT customerid FROM dbo.Customers) SELECT * FROM c",
        "SELECT 'customerid' FROM dbo.Customers",
        "SELECT customerid FROM OtherDb.dbo.Customers",
        "SELECT customerid AS customerid FROM dbo.Customers",
    ] {
        assert!(
            casing_actions(sql, &schema(), "AdventureWorks").is_empty(),
            "{sql}"
        );
    }
    let mut ambiguous = schema();
    ambiguous.tables[1].columns[0].name = "CustomerID".into();
    assert!(
        casing_actions(
            "SELECT customerid FROM dbo.Customers c JOIN sales.Orders o ON 1=1",
            &ambiguous,
            "AdventureWorks"
        )
        .is_empty()
    );
    assert_eq!(
        casing_actions(
            "SELECT c.customerid FROM dbo.Customers c JOIN sales.Orders o ON 1=1",
            &ambiguous,
            "AdventureWorks"
        )
        .len(),
        1
    );
    let mut unusual = schema();
    unusual.tables[0].columns[0].name = "From".into();
    unusual.tables[0].columns[1].name = "Odd]Name".into();
    let sql = "SELECT [from], [odd]]name] FROM dbo.Customers";
    let mut actions = casing_actions(sql, &unusual, "AdventureWorks");
    assert_eq!(actions.len(), 2);
    actions.sort_by_key(|action| std::cmp::Reverse(action.range.start));
    let mut fixed = sql.to_owned();
    for action in &actions {
        super::super::query_syntax::apply(&mut fixed, action);
    }
    assert_eq!(fixed, "SELECT [From], [Odd]]Name] FROM dbo.Customers");
}

#[test]
fn wraps_only_when_required_or_explicitly_requested() {
    assert_eq!(
        complete_with_wrap("SELECT * FROM cus|", false),
        vec!["dbo.Customers"]
    );
    assert_eq!(
        complete_with_wrap("SELECT * FROM dbo.c|", false),
        vec!["Customers"]
    );
    assert_eq!(
        complete_with_wrap("SELECT * FROM adven|", false),
        vec!["AdventureWorks"]
    );
    assert_eq!(
        complete_with_wrap("SELECT c.| FROM dbo.Customers c", false),
        vec!["[Full Name]", "CustomerID"]
    );
    assert_eq!(
        complete_with_wrap("SELECT c.[cus| FROM dbo.Customers c", false),
        vec!["[CustomerID]"]
    );
    assert_eq!(
        complete_with_wrap("SELECT * FROM cus|", true),
        vec!["[dbo].[Customers]"]
    );
    for (name, expected) in [
        ("Person", "Person"),
        ("_name", "_name"),
        ("user", "[user]"),
        ("Order", "[Order]"),
        ("1name", "[1name]"),
        ("@name", "[@name]"),
        ("two words", "[two words]"),
        ("odd]name", "[odd]]name]"),
        ("café", "[café]"),
    ] {
        assert_eq!(format_name(name, false), expected);
    }
}

#[test]
fn postgres_completion_quotes_with_double_quotes_only_when_needed() {
    let pg = crate::system(er_diagrams::test_support::diagram::models::Dbms::PostgreSql);
    let sql = "SELECT * FROM cus";
    let query = egui::CompletionQuery { text: sql, word: "cus", word_range: CharIndex(14)..CharIndex(17) };
    let names: Vec<_> = suggestions_in(pg, &query, &schema(), "pagila", false).into_iter().map(|s| s.insert).collect();
    assert_eq!(names, vec!["dbo.\"Customers\""]);
    let names: Vec<_> = suggestions_in(pg, &query, &schema(), "pagila", true).into_iter().map(|s| s.insert).collect();
    assert_eq!(names, vec!["\"dbo\".\"Customers\""]);
}
