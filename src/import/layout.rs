use super::plan::ImportPlan;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Layout {
    #[default]
    Vertical,
    Horizontal,
}

pub fn positions(plan: &ImportPlan, sizes: &[[f32; 2]], layout: Layout) -> Vec<[f32; 2]> {
    const GAP: f32 = 60.0;
    let mut depths = vec![0; sizes.len()];
    for link in &plan.links {
        depths[link.child] = depths[link.child].max(depths[link.parent] + 1);
    }
    let mut result = vec![[0.0; 2]; sizes.len()];
    let mut x = 0.0;
    for depth in 0..=depths.iter().copied().max().unwrap_or(0) {
        let mut y = 0.0;
        let mut width = 0.0_f32;
        for (index, size) in sizes.iter().enumerate() {
            if depths[index] != depth {
                continue;
            }
            result[index] = [x, y];
            width = width.max(size[0]);
            match layout {
                Layout::Vertical => y += size[1] + GAP,
                Layout::Horizontal => x += size[0] + GAP,
            }
        }
        if layout == Layout::Vertical {
            x += width + GAP;
        }
    }
    result
}
