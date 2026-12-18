use crate::api::types::{RelationNode, RelationView};
use std::collections::HashMap;

#[derive(Debug, Clone)]
pub struct PositionedNode {
    pub node: RelationNode,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone)]
pub struct CanvasViewport {
    pub pan_x: f32,
    pub pan_y: f32,
    pub zoom: f32,
    pub vertical: bool,
    pub initialized: bool,
    pub feature: Option<String>,
}

impl Default for CanvasViewport {
    fn default() -> Self {
        Self {
            pan_x: 32.0,
            pan_y: 56.0,
            zoom: 1.0,
            vertical: false,
            initialized: false,
            feature: None,
        }
    }
}

impl CanvasViewport {
    pub fn zoom_at(&mut self, x: f32, y: f32, scale: f32) {
        let next = scale.clamp(0.2, 2.0);
        self.pan_x = x - (x - self.pan_x) * next / self.zoom;
        self.pan_y = y - (y - self.pan_y) * next / self.zoom;
        self.zoom = next;
    }
    pub fn fit(&mut self, width: f32, height: f32, graph_w: f32, graph_h: f32) {
        self.zoom = ((width - 48.) / graph_w)
            .min((height - 96.) / graph_h)
            .clamp(0.2, 1.15);
        self.pan_x = ((width - graph_w * self.zoom) / 2.).max(12.);
        self.pan_y = ((height - graph_h * self.zoom) / 2.).max(40.);
    }
}

pub struct Lane {
    pub layer: &'static str,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub count: usize,
}

#[derive(Default)]
pub struct Diagram {
    pub nodes: Vec<PositionedNode>,
    pub lanes: Vec<Lane>,
    pub width: f32,
    pub height: f32,
}

pub fn layout_relation_view(view: &RelationView, vertical: bool) -> Diagram {
    let mut nodes = HashMap::new();
    for n in view.center.iter().chain(&view.nodes) {
        nodes.insert(n.id.as_str(), n);
    }
    let mut diagram = Diagram::default();
    let mut offset = 0.;
    let mut band = 0.;
    for layer in [
        "entry",
        "function",
        "foundation",
        "support",
        "data",
        "unclassified",
    ] {
        // Keep support and data off the main entry → implementation → storage axis.
        if layer == "support" && offset > 0. {
            band = if vertical {
                diagram.width
            } else {
                diagram.height
            } + 48.;
            offset = 0.;
        }
        let mut buckets = [Vec::new(), Vec::new()];
        for &node in nodes.values().filter(|n| n.effective_layer() == layer) {
            let contract = node.is_contract()
                && view
                    .edges
                    .iter()
                    .any(|e| e.kind == "implements" && e.to == node.id);
            buckets[usize::from(!contract)].push(node);
        }
        for (index, mut bucket) in buckets.into_iter().enumerate() {
            if bucket.is_empty() {
                continue;
            }
            bucket.sort_by_key(|n| (n.depth, &n.label, &n.id));
            let count = bucket.len();
            let width = if index == 0 { 204. } else { 242. };
            let mut cursor = 0.;
            let mut cross: f32 = 0.;
            let (x, y) = if vertical {
                (band, offset)
            } else {
                (offset, band)
            };
            for n in bucket {
                let rows = n
                    .siblings
                    .iter()
                    .filter(|m| !m.helper || m.on_chain || m.active)
                    .count();
                let height = 44. + rows as f32 * 22. + if n.is_contract() { 15. } else { 0. };
                diagram.nodes.push(PositionedNode {
                    node: n.clone(),
                    x: x + 12. + if vertical { cursor } else { 0. },
                    y: y + 38. + if vertical { 0. } else { cursor },
                    width,
                    height,
                });
                cursor += if vertical { width } else { height } + 22.;
                cross = cross.max(if vertical { height } else { width });
            }
            let w = if vertical { cursor + 2. } else { cross + 24. };
            let h = if vertical { cross + 50. } else { cursor + 28. };
            if index == 1 {
                diagram.lanes.push(Lane {
                    layer,
                    x,
                    y,
                    width: w,
                    height: h,
                    count,
                });
            }
            diagram.width = diagram.width.max(x + w);
            diagram.height = diagram.height.max(y + h);
            offset += if vertical { h } else { w } + 44.;
        }
    }
    diagram
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interfaces_precede_owners_and_cards_do_not_overlap() {
        let view: RelationView = serde_json::from_value(serde_json::json!({
            "nodes":[{"id":"A","layer":"foundation"},{"id":"B","layer":"foundation"},
              {"id":"I","unitKind":"contract","layer":"foundation"},
              {"id":"D","role":{"category":"data"}},{"id":"S","role":{"category":"support"}}],
            "edges":[{"from":"A","to":"I","kind":"implements"}]
        }))
        .unwrap();
        for vertical in [false, true] {
            let diagram = layout_relation_view(&view, vertical);
            assert_eq!(diagram.lanes.len(), 3);
            assert_eq!(diagram.nodes[0].node.id, "I");
            for (i, a) in diagram.nodes.iter().enumerate() {
                for b in &diagram.nodes[i + 1..] {
                    assert!(
                        a.x + a.width <= b.x
                            || b.x + b.width <= a.x
                            || a.y + a.height <= b.y
                            || b.y + b.height <= a.y
                    );
                }
            }
        }
    }
    #[test]
    fn zoom_preserves_pointer_anchor() {
        let mut v = CanvasViewport::default();
        v.zoom_at(132., 156., 1.5);
        assert_eq!(v.pan_x + 100. * v.zoom, 132.);
        assert_eq!(v.pan_y + 100. * v.zoom, 156.);
    }
}
