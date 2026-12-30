use super::*;

fn draw_link(
    painter: &egui::Painter,
    diagram: &Diagram,
    link: &Relationship,
    from: Pos2,
    to: Pos2,
    scale: f32,
) {
    let middle = if link.from_table == link.to_table {
        from.x + 35.0 * scale
    } else {
        (from.x + to.x) / 2.0
    };
    let points = [from, Pos2::new(middle, from.y), Pos2::new(middle, to.y), to];
    draw_route(painter, diagram, link, &points, scale, false);
}

#[test]
fn connection_dropdown_selects_curved() {
    let ctx = egui::Context::default();
    let mut style = crate::diagram::ConnectionStyle::Orthogonal;
    let mut rect = Rect::NOTHING;
    let run = |style: &mut crate::diagram::ConnectionStyle, rect: &mut Rect, events| {
        crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))),
                events,
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    *rect = connection_style_selector(ui, style).rect;
                });
            },
        )
    };
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let _ = run(&mut style, &mut rect, vec![]);
    let pos = rect.center();
    let _ = run(
        &mut style,
        &mut rect,
        vec![egui::Event::PointerMoved(pos), button(pos, true)],
    );
    let _ = run(&mut style, &mut rect, vec![button(pos, false)]);
    let output = run(&mut style, &mut rect, vec![]);
    let pos = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == "Curved" => {
                Some(text.pos + text.galley.size() / 2.0)
            }
            _ => None,
        })
        .expect("Curved dropdown option");
    let _ = run(
        &mut style,
        &mut rect,
        vec![egui::Event::PointerMoved(pos), button(pos, true)],
    );
    let _ = run(&mut style, &mut rect, vec![button(pos, false)]);
    assert!(style == crate::diagram::ConnectionStyle::Curved);
}

#[test]
fn diagonal_notation_markers_follow_line_direction() {
    let mut diagram = Diagram::new();
    let parent = diagram.add_table();
    let child = diagram.add_table();
    diagram.link_tables(child, parent).unwrap();
    let link = &diagram.relationships[0];
    let ctx = egui::Context::default();
    let from = Pos2::new(100.0, 100.0);
    let to = Pos2::new(200.0, 200.0);
    let output = crate::editor::test_frame(&ctx, egui::RawInput::default(), |root| {
        egui::CentralPanel::default().show(root, |ui| {
            draw_route(ui.painter(), &diagram, link, &[from, to], 1.0, false);
        });
    });
    let diagonal_marker = from + Vec2::splat(10.0 / 2.0_f32.sqrt());
    assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::LineSegment { points, .. }
                if points[1].distance(diagonal_marker) < 0.01)));
    diagram.connection_style = crate::diagram::ConnectionStyle::Curved;
    let mut json = serde_json::to_value(&diagram).unwrap();
    let restored: Diagram = serde_json::from_value(json.clone()).unwrap();
    assert!(restored.connection_style == crate::diagram::ConnectionStyle::Curved);
    json.as_object_mut().unwrap().remove("connection_style");
    let legacy: Diagram = serde_json::from_value(json).unwrap();
    assert!(legacy.connection_style == crate::diagram::ConnectionStyle::Orthogonal);
}

#[test]
fn subtype_composite_key_uses_one_connector_representative() {
    let mut diagram = Diagram::new();
    let parent = diagram.add_table();
    let child = diagram.add_table();
    for table_id in [parent, child] {
        let column_id = diagram.id();
        let table = diagram.tables.iter_mut().find(|table| table.id == table_id).unwrap();
        table.is_subtype = table_id == child;
        let mut column = table.columns[0].clone();
        column.id = column_id;
        column.name = "tenant_id".into();
        table.columns.push(column);
    }

    let group = "subtype_fk";
    let key_pairs: Vec<_> = diagram.tables[1].columns.iter().map(|column| column.id)
        .zip(diagram.tables[0].columns.iter().map(|column| column.id)).collect();
    for (ordinal, (from_column, to_column)) in key_pairs.into_iter().enumerate() {
        let id = diagram.id();
        diagram.relationships.push(Relationship {
            id,
            from_table: child,
            from_column,
            to_table: parent,
            to_column,
            foreign_key: Some(crate::diagram::ForeignKeyPart {
                group: group.into(),
                ordinal,
                count: 2,
                from_table: child,
                from_column,
                to_table: parent,
                to_column,
                show_multiple_connectors: false,
            }),
        });
    }

    let representatives = composite_connector_representatives(&diagram, &HashSet::new());
    assert_eq!(representatives.len(), 2);
    assert_eq!(representatives.values().collect::<HashSet<_>>().len(), 1);
}

#[test]
fn composite_connector_groups_are_independent_validated_and_use_relationship_style() {
    let mut diagram = Diagram::new();
    let parent = diagram.add_table();
    let child = diagram.add_table();
    let id = diagram.id();
    let mut key = diagram.tables[0].columns[0].clone();
    key.id = id;
    key.name = "tenant_id".into();
    diagram.tables[0].columns.push(key);
    diagram.link_tables(child, parent).unwrap();
    assert!(!diagram.tables[1].is_subtype);
    let first = diagram.relationships[0].clone();
    let second = diagram.relationships[1].clone();
    let groups = composite_connector_representatives(&diagram, &HashSet::new());
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[&first.id], second.id);
    assert!(!first.foreign_key.as_ref().unwrap().show_multiple_connectors);

    let source = diagram.tables[1].columns.iter_mut().find(|c| c.id == first.from_column).unwrap();
    source.nullable = true;
    let links: Vec<_> = diagram.relationships.iter().collect();
    let style = composite_link_style(&diagram, &links).unwrap();
    assert!(!style.identifying && style.optional_parent && style.many_children);

    for link in &mut diagram.relationships {
        link.foreign_key.as_mut().unwrap().show_multiple_connectors = true;
    }
    assert!(composite_connector_representatives(&diagram, &HashSet::new()).is_empty());
    let json = serde_json::to_string(&diagram).unwrap();
    let restored: Diagram = serde_json::from_str(&json).unwrap();
    assert!(restored.relationships.iter().all(|link| link.foreign_key.as_ref().unwrap().show_multiple_connectors));
    let mut old = serde_json::to_value(&diagram).unwrap();
    for link in old["relationships"].as_array_mut().unwrap() {
        link["foreign_key"].as_object_mut().unwrap().remove("show_multiple_connectors");
    }
    let old: Diagram = serde_json::from_value(old).unwrap();
    assert_eq!(composite_connector_representatives(&old, &HashSet::new()).len(), 2);
    assert!(composite_connector_representatives(&old, &HashSet::from([first.id])).is_empty());

    let mut broken = old.clone();
    broken.relationships[1].foreign_key.as_mut().unwrap().ordinal = 0;
    assert!(composite_connector_representatives(&broken, &HashSet::new()).is_empty());
    broken.relationships[1].foreign_key.as_mut().unwrap().ordinal = 1;
    broken.relationships[1].foreign_key.as_mut().unwrap().to_column = 0;
    assert!(composite_connector_representatives(&broken, &HashSet::new()).is_empty());

    let other = diagram.add_table();
    diagram.link_tables(other, parent).unwrap();
    let groups = composite_connector_representatives(&diagram, &HashSet::new());
    assert_eq!(groups.len(), 2);
    assert!(!groups.contains_key(&first.id));

    for mut link in [first.clone(), second.clone()] {
        let mut column = diagram.tables[1].columns.iter().find(|column| column.id == link.from_column).unwrap().clone();
        column.id = diagram.id();
        column.name.push_str("_other");
        diagram.tables[1].columns.push(column.clone());
        link.id = diagram.id();
        link.from_column = column.id;
        let part = link.foreign_key.as_mut().unwrap();
        part.group = "another_fk".into();
        part.from_column = column.id;
        diagram.relationships.push(link);
    }
    let independent_id = diagram.id();
    diagram.relationships.push(Relationship {
        id: independent_id, foreign_key: None, ..first
    });
    let groups = composite_connector_representatives(&diagram, &HashSet::new());
    assert_eq!(groups.len(), 4);
    assert!(!groups.contains_key(&independent_id));

    let mut self_link = Diagram::new();
    let table = self_link.add_table();
    let id = self_link.id();
    let mut key = self_link.tables[0].columns[0].clone();
    key.id = id;
    key.name = "tenant_id".into();
    self_link.tables[0].columns.push(key);
    self_link.link_tables(table, table).unwrap();
    assert_eq!(composite_connector_representatives(&self_link, &HashSet::new()).len(), 2);
}

#[test]
fn dashes_continue_across_short_curve_segments() {
    let ctx = egui::Context::default();
    let points: Vec<_> = (0..=30)
        .map(|x| Pos2::new(100.0 + x as f32, 100.0))
        .collect();
    let output = crate::editor::test_frame(&ctx, egui::RawInput::default(), |root| {
        egui::CentralPanel::default().show(root, |ui| {
            dashed_path(ui.painter(), &points, 1.0, Stroke::new(1.0, Color32::BLACK));
        });
    });
    let lines: Vec<_> = output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::LineSegment { points, .. } => Some(points),
            _ => None,
        })
        .collect();
    assert!(lines.iter().any(|line| line[0].x == 100.0));
    assert!(lines.iter().any(|line| line[0].x == 112.0));
    assert!(
        !lines
            .iter()
            .any(|line| line[0].x < 112.0 && line[1].x > 107.0)
    );
}

#[test]
fn visible_offsets_clip_long_segments_and_preserve_direction() {
    let clip = Rect::from_min_max(Pos2::new(100.0, 100.0), Pos2::new(200.0, 200.0));
    assert_eq!(
        visible_segment_offsets(Pos2::new(0.0, 150.0), Pos2::new(10000.0, 150.0), clip),
        Some((100.0, 200.0))
    );
    assert_eq!(
        visible_segment_offsets(Pos2::new(1000.0, 150.0), Pos2::new(0.0, 150.0), clip),
        Some((800.0, 900.0))
    );
    assert_eq!(
        visible_segment_offsets(Pos2::new(50.0, 0.0), Pos2::new(50.0, 1000.0), clip),
        None
    );
    assert_eq!(
        visible_segment_offsets(Pos2::new(150.0, 0.0), Pos2::new(150.0, 1000.0), clip),
        Some((100.0, 200.0))
    );
}

#[test]
fn keys_and_nullable_foreign_keys_determine_link_style_and_dependency() {
    let mut diagram = Diagram::new();
    let parent = diagram.add_table();
    let child = diagram.add_table();
    diagram.link_tables(child, parent).unwrap();
    let link = diagram.relationships[0].clone();
    let style = link_style(&diagram, &link).unwrap();
    assert!(!style.identifying && !style.optional_parent && style.many_children);
    assert!(dependent_tables(&diagram).is_empty());
    diagram.tables[1].columns[1].nullable = true;
    assert!(link_style(&diagram, &link).unwrap().optional_parent);
    diagram.tables[1].columns[1].primary_key = true;
    diagram.tables[1].columns[1].nullable = false;
    assert!(link_style(&diagram, &link).unwrap().many_children);
    assert_eq!(dependent_tables(&diagram), HashSet::from([child]));
    diagram.tables[1].columns[0].primary_key = false;
    let style = link_style(&diagram, &link).unwrap();
    assert!(style.identifying && !style.many_children);
}

#[test]
fn both_notations_render_optional_self_links_at_multiple_scales() {
    let mut diagram = Diagram::new();
    let table = diagram.add_table();
    diagram.link_tables(table, table).unwrap();
    diagram.tables[0].columns[1].nullable = true;
    let ctx = egui::Context::default();
    for notation in [Notation::Idef1x, Notation::CrowsFoot] {
        diagram.notation = notation;
        for scale in [0.125, 1.0, 8.0] {
            let output = crate::editor::test_frame(&ctx, egui::RawInput::default(), |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    draw_link(
                        ui.painter(),
                        &diagram,
                        &diagram.relationships[0],
                        Pos2::new(100.0, 100.0),
                        Pos2::new(100.0, 160.0),
                        scale,
                    );
                });
            });
            let circles = output
                .shapes
                .iter()
                .filter(|s| matches!(s.shape, egui::Shape::Circle(_)))
                .count();
            assert!(circles > 0);
            if notation == Notation::Idef1x {
                assert!(output.shapes.iter().any(|s| matches!(&s.shape,
                                egui::Shape::Path(path) if path.closed)));
            }
        }
    }
}

#[test]
fn notation_is_saved_and_legacy_files_default_to_crows_foot() {
    let mut diagram = Diagram::new();
    diagram.notation = Notation::Idef1x;
    let mut json = serde_json::to_value(&diagram).unwrap();
    let restored: Diagram = serde_json::from_value(json.clone()).unwrap();
    assert!(restored.notation == Notation::Idef1x);
    json.as_object_mut().unwrap().remove("notation");
    let legacy: Diagram = serde_json::from_value(json).unwrap();
    assert!(legacy.notation == Notation::CrowsFoot);
}
