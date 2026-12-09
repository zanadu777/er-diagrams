pub fn strong_components(count: usize, edges: &[(usize, usize)]) -> (Vec<usize>, usize) {
    let mut children = vec![Vec::new(); count];
    let mut parents = vec![Vec::new(); count];
    for &(parent, child) in edges {
        children[parent].push(child);
        parents[child].push(parent);
    }
    let mut visited = vec![false; count];
    let mut order = Vec::with_capacity(count);
    for root in 0..count {
        if visited[root] {
            continue;
        }
        visited[root] = true;
        let mut pending = vec![(root, 0)];
        while let Some((node, next)) = pending.last_mut() {
            if let Some(&child) = children[*node].get(*next) {
                *next += 1;
                if !visited[child] {
                    visited[child] = true;
                    pending.push((child, 0));
                }
            } else {
                order.push(*node);
                pending.pop();
            }
        }
    }
    let mut component = vec![usize::MAX; count];
    let mut components = 0;
    for root in order.into_iter().rev() {
        if component[root] != usize::MAX {
            continue;
        }
        component[root] = components;
        let mut pending = vec![root];
        while let Some(node) = pending.pop() {
            for &parent in &parents[node] {
                if component[parent] == usize::MAX {
                    component[parent] = components;
                    pending.push(parent);
                }
            }
        }
        components += 1;
    }
    (component, components)
}
