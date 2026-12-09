use super::query_session::ResultSet;
use eframe::egui;
use std::sync::Arc;

pub struct QueryResultLayout {
    sets: Vec<ResultSet>,
    pub records: Vec<(usize, usize)>,
    line_offsets: Vec<usize>,
}

impl QueryResultLayout {
    pub fn get(ctx: &egui::Context, id: egui::Id, sets: &[ResultSet]) -> Arc<Self> {
        let cached = ctx.data_mut(|data| data.get_temp::<Arc<Self>>(id));
        if let Some(cached) = cached.filter(|cached| cached.sets == sets) {
            return cached;
        }
        let mut records = Vec::new();
        let mut line_offsets = vec![0];
        for (index, set) in sets.iter().enumerate() {
            for row in 0..set.rows.len() + 2 {
                let values = match row {
                    0 => &[][..],
                    1 => &set.columns,
                    _ => &set.rows[row - 2],
                };
                let lines = values
                    .iter()
                    .map(|value| value.bytes().filter(|byte| *byte == b'\n').count() + 1)
                    .max()
                    .unwrap_or(1);
                records.push((index, row));
                line_offsets.push(line_offsets.last().copied().unwrap_or(0) + lines);
            }
        }
        let layout = Arc::new(Self {
            sets: sets.to_vec(),
            records,
            line_offsets,
        });
        ctx.data_mut(|data| data.insert_temp(id, layout.clone()));
        layout
    }

    pub fn offset(&self, index: usize, line_height: f32, spacing: f32) -> f32 {
        self.line_offsets[index] as f32 * line_height + index as f32 * spacing
    }

    pub fn visible(
        &self,
        viewport: egui::Rect,
        line_height: f32,
        spacing: f32,
    ) -> std::ops::Range<usize> {
        let boundary = |limit: f32, inclusive: bool| {
            let (mut low, mut high) = (0, self.records.len());
            while low < high {
                let mid = low + (high - low) / 2;
                let offset = self.offset(mid, line_height, spacing);
                if offset < limit || (inclusive && offset == limit) {
                    low = mid + 1;
                } else {
                    high = mid;
                }
            }
            low
        };
        let start = boundary(viewport.top(), false).saturating_sub(1);
        let end = boundary(viewport.bottom(), true);
        start..end
    }
}
