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
            }),
        });
    }

    let representatives = subtype_connector_representatives(&diagram);
    assert_eq!(representatives.len(), 2);
    assert_eq!(representatives.values().collect::<HashSet<_>>().len(), 1);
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
