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
