use super::*;

fn editor() -> (tempfile::TempDir, Editor, [u64; 5]) {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let ids = std::array::from_fn(|_| editor.diagram.add_table());
    editor.diagram.link_tables(ids[1], ids[0]).unwrap();
    editor.diagram.link_tables(ids[2], ids[1]).unwrap();
    editor.diagram.link_tables(ids[3], ids[0]).unwrap();
    (dir, editor, ids)
}

#[test]
fn clipboard_preserves_internal_relationships_and_resolves_name_conflicts() {
    let (_dir, mut editor, ids) = editor();
    editor.diagram.tables[0].is_lookup = true;
    editor.diagram.link_tables(ids[0], ids[0]).unwrap();
    editor.diagram.tables[0].specified_values = true;
    editor.diagram.tables[0].lookup_rows = vec![vec![Some("1".into()), None]];
    let identity = editor.diagram.tables[0].columns[0].id;
    editor.diagram.tables[0].identity_overrides.insert(identity, true);
    let mut group = editor.diagram.relationships[0].clone();
    group.foreign_key = Some(crate::diagram::ForeignKeyPart {
        group: "fk_group".into(), ordinal: 0, count: 1,
        from_table: group.from_table, from_column: group.from_column,
        to_table: group.to_table, to_column: group.to_column,
    });
    editor.diagram.relationships[0] = group;
    editor.apply_selection(HashSet::from([ids[0], ids[1]]));
    let text = editor.copy_selected_tables().unwrap().unwrap();
    editor.paste_tables(&text).unwrap();
    assert_eq!(editor.selected_tables.len(), 2);
    let copied: Vec<_> = editor.diagram.tables.iter()
        .filter(|table| editor.selected_tables.contains(&table.id)).collect();
    assert_eq!(copied.iter().map(|table| table.name.as_str()).collect::<Vec<_>>(), vec!["table_1_1", "table_2_1"]);
    assert!(copied[0].is_lookup);
    assert!(copied[0].specified_values);
    assert_eq!(copied[0].lookup_rows, vec![vec![Some("1".into()), None]]);
    assert_ne!(copied[0].columns[0].id, editor.diagram.tables[0].columns[0].id);
    assert!(copied[0].column_is_identity(&copied[0].columns[0]));
    assert!(!copied[0].identity_overrides.contains_key(&identity));
    assert!(!copied[1].is_lookup);
    let links: Vec<_> = editor.diagram.relationships.iter()
        .filter(|link| editor.selected_tables.contains(&link.from_table)).collect();
    assert_eq!(links.len(), 2);
    assert!(links.iter().all(|link| editor.selected_tables.contains(&link.to_table)));
    let grouped = links.iter().find(|link| link.foreign_key.is_some()).unwrap();
    let part = grouped.foreign_key.as_ref().unwrap();
    assert_eq!((part.from_table, part.from_column, part.to_table, part.to_column),
        (grouped.from_table, grouped.from_column, grouped.to_table, grouped.to_column));
    assert_eq!(part.group, "fk_group");
    editor.diagram.validate().unwrap();

    let first_position = (copied[0].x, copied[0].y);
    editor.paste_tables(&text).unwrap();
    assert!(editor.diagram.tables.iter().any(|table| table.name == "table_1_2"));
    assert!(editor.diagram.tables.iter().any(|table| table.name == "table_2_2"));
    let second = editor.diagram.tables.iter().find(|table| table.name == "table_1_2").unwrap();
    assert_ne!((second.x, second.y), first_position);
}

#[test]
fn clipboard_events_work_across_diagrams_and_support_undo() {
    let (_dir, mut editor, ids) = editor();
    editor.apply_selection(HashSet::from([ids[0], ids[1]]));
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, event| {
        crate::editor::test_frame(&ctx, egui::RawInput { events: vec![event], ..Default::default() }, |root| {
            editor.diagram_clipboard_shortcuts(root.ctx());
        })
    };
    let copied = frame(&mut editor, egui::Event::Copy);
    let text = copied.platform_output.commands.iter().find_map(|command| match command {
        egui::OutputCommand::CopyText(text) => Some(text.clone()),
        _ => None,
    }).unwrap();
    editor.replace_diagram(Diagram::new(), None);
    let _ = frame(&mut editor, egui::Event::Paste(text.clone()));
    assert_eq!(editor.diagram.tables.len(), 2);
    assert_eq!(editor.diagram.relationships.len(), 1);
    assert_eq!(editor.diagram.tables[0].name, "table_1");
    editor.undo();
    assert!(editor.diagram.tables.is_empty());
    editor.redo();
    assert_eq!(editor.diagram.tables.len(), 2);
    let before = serde_json::to_string(&editor.diagram).unwrap();
    let _ = frame(&mut editor, egui::Event::Paste("ordinary clipboard text".into()));
    assert_eq!(serde_json::to_string(&editor.diagram).unwrap(), before);
}

#[test]
fn clipboard_rejects_bad_payloads_without_modifying_the_diagram() {
    let (_dir, mut editor, ids) = editor();
    editor.apply_selection(HashSet::from([ids[0]]));
    let text = editor.copy_selected_tables().unwrap().unwrap();
    let (_, json) = text.split_once('\n').unwrap();
    let mut payload: serde_json::Value = serde_json::from_str(json).unwrap();
    payload["tables"][0]["columns"][0]["id"] = payload["tables"][0]["id"].clone();
    let malformed = format!("er-diagrams:tables:v1\n{payload}");
    let before = serde_json::to_string(&editor.diagram).unwrap();
    assert!(editor.paste_tables(&malformed).is_err());
    assert_eq!(serde_json::to_string(&editor.diagram).unwrap(), before);
}

#[test]
fn clipboard_detects_name_conflicts_per_schema_without_case_sensitivity() {
    let (_dir, mut editor, ids) = editor();
    editor.diagram.tables[0].name = "Users".into();
    editor.diagram.tables[0].schema_name = Some("Sales".into());
    editor.diagram.tables[1].name = "users_1".into();
    editor.diagram.tables[1].schema_name = Some("sales".into());
    editor.apply_selection(HashSet::from([ids[0]]));
    let text = editor.copy_selected_tables().unwrap().unwrap();
    editor.paste_tables(&text).unwrap();
    assert!(editor.diagram.tables.iter().any(|table| table.name == "Users_2"));
}

#[test]
fn clipboard_pastes_in_columnar_view_and_preserves_logical_positions() {
    let (_dir, mut editor, ids) = editor();
    editor.active_tab = DesignTab::Columnar;
    let positions = editor.begin_columnar();
    editor.end_columnar(positions);
    let original_positions: Vec<_> = editor.diagram.tables.iter().map(|table| (table.id, table.x, table.y)).collect();
    editor.apply_selection(HashSet::from([ids[0], ids[1]]));
    let text = editor.copy_selected_tables().unwrap().unwrap();
    editor.paste_tables(&text).unwrap();
    assert!(editor.selected_tables.iter().all(|id| editor.diagram.columnar_positions.contains_key(id)));
    for (id, x, y) in original_positions {
        let table = editor.diagram.tables.iter().find(|table| table.id == id).unwrap();
        assert_eq!((table.x, table.y), (x, y));
    }
    editor.diagram.validate().unwrap();
}

#[test]
fn clipboard_renames_synchronized_keys_and_matching_copied_foreign_keys() {
    let (_dir, mut editor, ids) = editor();
    editor.diagram.tables[0].name = "Dbms".into();
    editor.diagram.tables[0].is_lookup = true;
    editor.diagram.tables[0].columns[0].name = "DbmsId".into();
    let fk = editor.diagram.relationships[0].from_column;
    editor.diagram.tables[1].columns.iter_mut().find(|column| column.id == fk).unwrap().name = "DbmsId".into();
    er_diagrams::test_support::editor::table_details::TableEdit::SetSyncKey(true)
        .apply(&mut editor.diagram, ids[0], "TEXT").unwrap();
    editor.apply_selection(HashSet::from([ids[0], ids[1]]));
    let text = editor.copy_selected_tables().unwrap().unwrap();
    editor.paste_tables(&text).unwrap();
    let parent = editor.diagram.tables.iter().find(|table| table.name == "Dbms_1").unwrap();
    let child = editor.diagram.tables.iter().find(|table| table.name == "table_2_1").unwrap();
    assert!(parent.sync_key);
    assert_eq!(parent.columns[0].name, "Dbms_1_Id");
    assert!(child.columns.iter().any(|column| column.name == "Dbms_1_Id"));
    let link = editor.diagram.relationships.iter().find(|link|
        link.from_table == child.id && link.to_table == parent.id).unwrap();
    assert!(child.columns.iter().any(|column| column.id == link.from_column && column.name == "Dbms_1_Id"));
    assert_eq!(editor.diagram.tables[0].columns[0].name, "Dbms_Id");
    editor.diagram.validate().unwrap();
}

#[test]
fn clipboard_shortcuts_leave_focused_text_edits_alone() {
    let (_dir, mut editor, ids) = editor();
    editor.apply_selection(HashSet::from([ids[0]]));
    let text = editor.copy_selected_tables().unwrap().unwrap();
    let ctx = egui::Context::default();
    let mut field = String::new();
    let _ = crate::editor::test_frame(&ctx, egui::RawInput::default(), |root| {
        egui::CentralPanel::default().show(root, |ui| {
            ui.text_edit_singleline(&mut field).request_focus();
        });
    });
    let before = editor.diagram.tables.len();
    let _ = crate::editor::test_frame(&ctx, egui::RawInput {
        events: vec![egui::Event::Paste(text)], ..Default::default()
    }, |root| {
        egui::CentralPanel::default().show(root, |ui| { ui.text_edit_singleline(&mut field); });
        editor.diagram_clipboard_shortcuts(root.ctx());
    });
    assert_eq!(editor.diagram.tables.len(), before);
    assert!(field.starts_with("er-diagrams:tables:v1"));
}

#[test]
fn explicitly_marked_lookups_are_selected_independently_of_connections() {
    let (_dir, mut editor, ids) = editor();
    editor.diagram.tables[0].is_lookup = true;
    editor.diagram.tables[4].is_lookup = true;
    editor.apply_selection(HashSet::from([ids[2]]));
    editor.select_marked_lookup_tables();
    assert_eq!(editor.selected_tables, HashSet::from([ids[0], ids[4]]));
    editor.select_lookup_tables(LookupDirection::Either);
    assert_eq!(editor.selected_tables, HashSet::from([ids[2], ids[3]]));
}

#[test]
fn lookup_tables_have_exactly_one_distinct_other_neighbor() {
    let (_dir, mut editor, ids) = editor();
    editor.diagram.link_tables(ids[0], ids[3]).unwrap();
    editor.diagram.link_tables(ids[3], ids[3]).unwrap();
    editor.diagram.link_tables(ids[4], ids[4]).unwrap();
    let mut duplicate = editor.diagram.relationships[0].clone();
    duplicate.id = editor.diagram.id();
    editor.diagram.relationships.push(duplicate);
    editor.set_tool(Tool::Link);
    let before = serde_json::to_string(&editor.diagram).unwrap();
    editor.select_lookup_tables(LookupDirection::Either);
    assert_eq!(editor.selected_tables, HashSet::from([ids[2], ids[3]]));
    assert!(editor.tool == Tool::Select);
    assert_eq!(serde_json::to_string(&editor.diagram).unwrap(), before);
}

#[test]
fn lookup_direction_distinguishes_parents_children_and_reciprocal_links() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let ids: Vec<_> = (0..7).map(|_| editor.diagram.add_table()).collect();
    for (child, parent) in [(1, 0), (3, 2), (2, 3), (4, 4), (5, 0)] {
        editor.diagram.link_tables(ids[child], ids[parent]).unwrap();
    }
    let mut duplicate = editor.diagram.relationships[0].clone();
    duplicate.id = editor.diagram.id();
    editor.diagram.relationships.push(duplicate);
    editor.select_lookup_tables(LookupDirection::Independent);
    assert_eq!(editor.selected_tables, HashSet::from([ids[2], ids[3]]));
    editor.select_lookup_tables(LookupDirection::Dependent);
    assert_eq!(
        editor.selected_tables,
        HashSet::from([ids[1], ids[2], ids[3], ids[5]])
    );
    editor
        .diagram
        .relationships
        .retain(|link| link.from_table != ids[5]);
    editor.select_lookup_tables(LookupDirection::Independent);
    assert_eq!(
        editor.selected_tables,
        HashSet::from([ids[0], ids[2], ids[3]])
    );
}

#[test]
fn directional_lookup_menu_items_select_expected_tables() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let parent = editor.diagram.add_table();
    let child = editor.diagram.add_table();
    editor.diagram.link_tables(child, parent).unwrap();
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| {
        crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(700.0, 500.0))),
                events,
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| editor.selection_menu(ui));
            },
        )
    };
    for (label, expected) in [
        ("Select independent lookup tables", parent),
        ("Select dependent lookup tables", child),
    ] {
        let output = frame(&mut editor, vec![]);
        let pos = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == label => {
                    Some(text.pos + text.galley.size() / 2.0)
                }
                _ => None,
            })
            .expect("directional lookup menu item");
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let _ = frame(
            &mut editor,
            vec![egui::Event::PointerMoved(pos), button(true)],
        );
        let _ = frame(&mut editor, vec![button(false)]);
        assert_eq!(editor.selected_tables, HashSet::from([expected]));
    }
}

#[test]
fn lookup_menu_selects_both_ends_of_a_single_relationship() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let first = editor.diagram.add_table();
    let second = editor.diagram.add_table();
    editor.diagram.link_tables(first, second).unwrap();
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| {
        crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(700.0, 500.0))),
                events,
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| editor.selection_menu(ui));
            },
        )
    };
    let output = frame(&mut editor, vec![]);
    let pos = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == "Select lookup tables" => {
                Some(text.pos + text.galley.size() / 2.0)
            }
            _ => None,
        })
        .expect("lookup selection menu item");
    let button = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let _ = frame(
        &mut editor,
        vec![egui::Event::PointerMoved(pos), button(true)],
    );
    let _ = frame(&mut editor, vec![button(false)]);
    assert_eq!(editor.selected_tables, HashSet::from([first, second]));
}

#[test]
fn disconnected_means_no_relationships_not_no_key_columns() {
    let (_dir, mut editor, ids) = editor();
    editor.click_table(ids[0]);
    editor.select_disconnected();
    assert_eq!(editor.selected_tables, HashSet::from([ids[4]]));
    assert_eq!(editor.selected, Some(ids[4]));
    editor.diagram.link_tables(ids[4], ids[4]).unwrap();
    editor.select_disconnected();
    assert!(editor.selected_tables.is_empty());
    assert_eq!(editor.selected, None);
}

#[test]
fn no_foreign_keys_selects_only_referenced_roots() {
    let (_dir, mut editor, ids) = editor();
    editor.click_table(ids[2]);
    let before = serde_json::to_string(&editor.diagram).unwrap();
    editor.select_no_foreign_keys();
    assert_eq!(editor.selected_tables, HashSet::from([ids[0]]));
    assert_eq!(editor.selected, Some(ids[0]));
    assert_eq!(serde_json::to_string(&editor.diagram).unwrap(), before);
    editor.diagram.link_tables(ids[4], ids[4]).unwrap();
    editor.select_no_foreign_keys();
    assert_eq!(editor.selected_tables, HashSet::from([ids[0]]));
    assert_eq!(editor.selected, Some(ids[0]));
    editor.diagram.link_tables(ids[0], ids[2]).unwrap();
    editor.select_no_foreign_keys();
    assert!(editor.selected_tables.is_empty());
    assert_eq!(editor.selected, None);
}

#[test]
fn no_foreign_keys_handles_empty_diagrams() {
    let (_dir, mut editor, _) = editor();
    editor.diagram = Diagram::new();
    editor.select_no_foreign_keys();
    assert!(editor.selected_tables.is_empty());
    assert_eq!(editor.selected, None);
}

#[test]
fn connected_expands_both_directions_but_excludes_other_components() {
    let (_dir, mut editor, ids) = editor();
    editor.diagram.link_tables(ids[4], ids[4]).unwrap();
    editor.diagram.link_tables(ids[0], ids[2]).unwrap();
    editor.click_table(ids[1]);
    let before = serde_json::to_string(&editor.diagram).unwrap();
    editor.select_connected();
    assert_eq!(
        editor.selected_tables,
        HashSet::from([ids[0], ids[1], ids[2], ids[3]])
    );
    assert_eq!(editor.selected, None);
    assert_eq!(serde_json::to_string(&editor.diagram).unwrap(), before);
    editor.selected_tables.insert(ids[4]);
    editor.select_connected();
    assert_eq!(editor.selected_tables, HashSet::from(ids));
}

#[test]
fn connected_without_selection_selects_all_non_disconnected_tables() {
    let (_dir, mut editor, ids) = editor();
    editor.select_connected();
    assert_eq!(
        editor.selected_tables,
        HashSet::from([ids[0], ids[1], ids[2], ids[3]])
    );
    editor.apply_selection(HashSet::new());
    editor.diagram.link_tables(ids[4], ids[4]).unwrap();
    editor.select_connected();
    assert_eq!(editor.selected_tables, HashSet::from(ids));
}

#[test]
fn connected_keeps_selected_isolated_tables_and_handles_empty_diagrams() {
    let (_dir, mut editor, ids) = editor();
    editor.click_table(ids[4]);
    editor.select_connected();
    assert_eq!(editor.selected_tables, HashSet::from([ids[4]]));
    assert_eq!(editor.selected, Some(ids[4]));
    editor.apply_selection(HashSet::from([ids[1], ids[4]]));
    editor.select_connected();
    assert_eq!(editor.selected_tables, HashSet::from(ids));
    editor.apply_selection(HashSet::new());
    editor.diagram = Diagram::new();
    editor.select_connected();
    assert!(editor.selected_tables.is_empty());
    assert_eq!(editor.selected, None);
}

#[test]
fn color_selection_replaces_selection_and_supports_custom_colors() {
    let (_dir, mut editor, ids) = editor();
    editor.diagram.tables[1].header_color = [1, 2, 3];
    editor.diagram.tables[4].header_color = [1, 2, 3];
    editor.click_table(ids[0]);
    editor.select_color([1, 2, 3]);
    assert_eq!(editor.selected_tables, HashSet::from([ids[1], ids[4]]));
    assert_eq!(editor.selected, None);
    editor.select_color([9, 8, 7]);
    assert!(editor.selected_tables.is_empty());
}

#[test]
fn direct_children_keep_roots_without_grandchildren_or_parents() {
    let (_dir, mut editor, ids) = editor();
    editor.click_table(ids[0]);
    editor.select_children(false);
    assert_eq!(
        editor.selected_tables,
        HashSet::from([ids[0], ids[1], ids[3]])
    );
    editor.click_table(ids[1]);
    editor.select_children(false);
    assert_eq!(editor.selected_tables, HashSet::from([ids[1], ids[2]]));
}

#[test]
fn descendants_handle_multiple_roots_cycles_and_duplicate_links() {
    let (_dir, mut editor, ids) = editor();
    editor.diagram.link_tables(ids[0], ids[2]).unwrap();
    editor.diagram.link_tables(ids[1], ids[1]).unwrap();
    let mut duplicate = editor.diagram.relationships[0].clone();
    duplicate.id = editor.diagram.id();
    editor.diagram.relationships.push(duplicate);
    editor.selected_tables = HashSet::from([ids[0], ids[4]]);
    let before = serde_json::to_string(&editor.diagram).unwrap();
    editor.select_children(true);
    assert_eq!(editor.selected_tables, HashSet::from(ids));
    assert_eq!(serde_json::to_string(&editor.diagram).unwrap(), before);
}

#[test]
fn selection_actions_reset_pending_interactions_and_handle_empty_selection() {
    let (_dir, mut editor, ids) = editor();
    editor.set_tool(Tool::Link);
    editor.click_table(ids[0]);
    editor.selection_start = Some(Pos2::ZERO);
    editor.hand_dragging = true;
    editor.relationship_source = Some(ids[0]);
    editor.select_color(DEFAULT_HEADER_COLOR);
    assert!(editor.tool == Tool::Select);
    assert!(editor.link_source.is_none());
    assert!(editor.selection_start.is_none());
    assert!(!editor.hand_dragging);
    assert!(editor.relationship_source.is_none());
    editor.apply_selection(HashSet::new());
    editor.select_children(true);
    assert!(editor.selected_tables.is_empty());
}

#[test]
fn selection_menu_executes_disconnected_command() {
    let (_dir, mut editor, ids) = editor();
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| {
        crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(700.0, 500.0))),
                events,
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| editor.selection_menu(ui));
            },
        )
    };
    let output = frame(&mut editor, vec![]);
    let pos = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == "Select disconnected" => {
                Some(text.pos + text.galley.size() / 2.0)
            }
            _ => None,
        })
        .unwrap();
    let button = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    frame(
        &mut editor,
        vec![egui::Event::PointerMoved(pos), button(true)],
    );
    frame(&mut editor, vec![button(false)]);
    assert_eq!(editor.selected_tables, HashSet::from([ids[4]]));
}
