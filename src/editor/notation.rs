use super::*;
use crate::diagram::Notation;

pub fn connection_style_selector(
    ui: &mut egui::Ui,
    style: &mut crate::diagram::ConnectionStyle,
) -> egui::Response {
    use crate::diagram::ConnectionStyle;
    egui::ComboBox::from_id_salt("connection_style")
        .selected_text(match style {
            ConnectionStyle::Orthogonal => "Orthogonal",
            ConnectionStyle::Straight => "Straight",
            ConnectionStyle::Curved => "Curved",
        })
        .show_ui(ui, |ui| {
            ui.selectable_value(style, ConnectionStyle::Orthogonal, "Orthogonal");
            ui.selectable_value(style, ConnectionStyle::Straight, "Straight");
            ui.selectable_value(style, ConnectionStyle::Curved, "Curved");
        })
        .response
        .on_hover_text("Connections detour around tables when needed; self-links remain orthogonal.")
}

pub struct LinkStyle {
    pub identifying: bool,
    pub optional_parent: bool,
    pub many_children: bool,
}

pub fn link_style(diagram: &Diagram, link: &Relationship) -> Option<LinkStyle> {
    let table = diagram.tables.iter().find(|t| t.id == link.from_table)?;
    let column = table.columns.iter().find(|c| c.id == link.from_column)?;
    Some(LinkStyle {
        identifying: column.primary_key,
        optional_parent: column.nullable && !column.primary_key,
        // Only a single-column primary key proves uniqueness in the current model.
        many_children: !column.primary_key
            || table.columns.iter().filter(|c| c.primary_key).count() != 1,
    })
}

pub fn dependent_tables(diagram: &Diagram) -> HashSet<u64> {
    diagram
        .relationships
        .iter()
        .filter(|link| link_style(diagram, link).is_some_and(|style| style.identifying))
        .map(|link| link.from_table)
        .collect()
}

pub fn subtype_connector_representatives(diagram: &Diagram) -> HashMap<u64, u64> {
    let mut groups: HashMap<(u64, u64, String), Vec<&Relationship>> = HashMap::new();
    for link in &diagram.relationships {
        let Some(part) = &link.foreign_key else { continue };
        let Some(child) = diagram.tables.iter().find(|table| table.id == link.from_table) else {
            continue;
        };
        if child.is_subtype && part.count > 1 {
            groups
                .entry((link.from_table, link.to_table, part.group.clone()))
                .or_default()
                .push(link);
        }
    }

    let mut representatives = HashMap::new();
    for ((child_id, parent_id, _), links) in groups {
        let Some(child) = diagram.tables.iter().find(|table| table.id == child_id) else {
            continue;
        };
        let Some(parent) = diagram.tables.iter().find(|table| table.id == parent_id) else {
            continue;
        };
        let child_keys: HashSet<_> = child.columns.iter()
            .filter(|column| column.primary_key).map(|column| column.id).collect();
        let parent_keys: HashSet<_> = parent.columns.iter()
            .filter(|column| column.primary_key).map(|column| column.id).collect();
        let Some(first) = links.first().and_then(|link| link.foreign_key.as_ref()) else {
            continue;
        };
        let count = first.count;
        if count <= 1 || links.len() != count || child_keys.len() != count || parent_keys.len() != count {
            continue;
        }

        let mut from_columns = HashSet::new();
        let mut to_columns = HashSet::new();
        let mut ordinals = HashSet::new();
        let complete = links.iter().all(|link| {
            let Some(part) = &link.foreign_key else { return false };
            part.group == first.group
                && part.count == count
                && part.ordinal < count
                && ordinals.insert(part.ordinal)
                && part.from_table == child_id
                && part.to_table == parent_id
                && part.from_column == link.from_column
                && part.to_column == link.to_column
                && child_keys.contains(&link.from_column)
                && parent_keys.contains(&link.to_column)
                && from_columns.insert(link.from_column)
                && to_columns.insert(link.to_column)
        });
        if !complete || from_columns != child_keys || to_columns != parent_keys {
            continue;
        }

        let mut ordered = links;
        ordered.sort_by_key(|link| link.foreign_key.as_ref().map(|part| part.ordinal));
        let representative = ordered[count / 2].id;
        representatives.extend(ordered.into_iter().map(|link| (link.id, representative)));
    }
    representatives
}

pub fn draw_route(
    painter: &egui::Painter,
    diagram: &Diagram,
    link: &Relationship,
    points: &[Pos2],
    scale: f32,
    selected: bool,
) {
    let Some(style) = link_style(diagram, link) else {
        return;
    };
    let Some(&from) = points.first() else {
        return;
    };
    let Some(&to) = points.last() else {
        return;
    };
    let stroke = if selected {
        Stroke::new(3.5 * scale, Color32::from_rgb(35, 95, 155))
    } else {
        Stroke::new(1.5 * scale, Color32::from_gray(85))
    };
    if style.identifying {
        painter.add(egui::Shape::line(points.to_vec(), stroke));
    } else {
        dashed_path(painter, points, scale, stroke);
    }
    let from_direction = points.iter().skip(1).map(|p| *p - from)
        .find(|delta| delta.length_sq() > 0.0).unwrap_or(Vec2::X).normalized();
    let to_direction = points.iter().rev().skip(1).map(|p| *p - to)
        .find(|delta| delta.length_sq() > 0.0).unwrap_or(-Vec2::X).normalized();
    match diagram.notation {
        Notation::CrowsFoot => {
            crow_end(
                painter,
                from,
                from_direction,
                style.many_children,
                true,
                scale,
                stroke,
            );
            crow_end(
                painter,
                to,
                to_direction,
                false,
                style.optional_parent,
                scale,
                stroke,
            );
        }
        Notation::Idef1x => {
            painter.circle_filled(
                from + from_direction * 4.0 * scale,
                3.5 * scale,
                stroke.color,
            );
            if !style.many_children {
                painter.text(
                    from + (from_direction * 15.0 + Vec2::new(0.0, -9.0)) * scale,
                    egui::Align2::CENTER_BOTTOM,
                    "Z",
                    egui::FontId::proportional(11.0 * scale),
                    stroke.color,
                );
            }
            if style.optional_parent {
                let center = to + to_direction * 5.0 * scale;
                painter.add(egui::Shape::convex_polygon(
                    vec![
                        center + Vec2::new(-4.0, 0.0) * scale,
                        center + Vec2::new(0.0, -4.0) * scale,
                        center + Vec2::new(4.0, 0.0) * scale,
                        center + Vec2::new(0.0, 4.0) * scale,
                    ],
                    Color32::from_rgb(250, 251, 252),
                    stroke,
                ));
            }
        }
    }
}

pub fn dashed_path(painter: &egui::Painter, points: &[Pos2], scale: f32, stroke: Stroke) {
    let step = 12.0 * scale;
    let dash = 7.0 * scale;
    let mut distance = 0.0;
    for pair in points.windows(2) {
        let from = pair[0];
        let to = pair[1];
        let length = from.distance(to);
        if length == 0.0 { continue; }
        let direction = (to - from) / length;
        if let Some((start, end)) = visible_segment_offsets(from, to, painter.clip_rect().expand(stroke.width)) {
            let mut offset = ((distance + start) / step).floor() * step - distance;
            while offset < end {
                let begin = offset.max(start);
                let finish = (offset + dash).min(end);
                if finish > begin {
                    painter.line_segment([from + direction * begin, from + direction * finish], stroke);
                }
                offset += step;
            }
        }
        distance += length;
    }
}

pub fn visible_segment_offsets(from: Pos2, to: Pos2, clip: Rect) -> Option<(f32, f32)> {
    let length = from.distance(to);
    if length == 0.0 {
        return None;
    }
    let direction = (to - from) / length;
    let mut low = 0.0_f32;
    let mut high = length;
    for (origin, delta, min, max) in [
        (from.x, direction.x, clip.left(), clip.right()),
        (from.y, direction.y, clip.top(), clip.bottom()),
    ] {
        if delta == 0.0 {
            if origin < min || origin > max {
                return None;
            }
        } else {
            let a = (min - origin) / delta;
            let b = (max - origin) / delta;
            low = low.max(a.min(b));
            high = high.min(a.max(b));
        }
    }
    (low < high).then_some((low, high))
}

pub fn crow_end(
    painter: &egui::Painter,
    tip: Pos2,
    direction: Vec2,
    many: bool,
    optional: bool,
    scale: f32,
    stroke: Stroke,
) {
    let perpendicular = Vec2::new(-direction.y, direction.x);
    let point = |x, y| tip + (direction * x + perpendicular * y) * scale;
    if many {
        for y in [-5.0, 0.0, 5.0] {
            painter.line_segment([point(0.0, y), point(10.0, 0.0)], stroke);
        }
    } else {
        painter.line_segment([point(5.0, -5.0), point(5.0, 5.0)], stroke);
    }
    if optional {
        painter.circle(
            point(17.0, 0.0),
            4.0 * scale,
            Color32::from_rgb(250, 251, 252),
            stroke,
        );
    } else {
        painter.line_segment([point(13.0, -5.0), point(13.0, 5.0)], stroke);
    }
}
