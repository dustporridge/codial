use super::canvas_pane::{Diagram, PositionedNode};
type Point = (f32, f32);

fn auxiliary(n: &PositionedNode) -> bool {
    matches!(
        n.node.effective_layer(),
        "support" | "data" | "unclassified"
    )
}

// Work in (along flow, across flow) coordinates. Each lane has a clear
// margin on both sides; the gap between the two bands is another corridor.
pub struct Corridors {
    vertical: bool,
    divider: f32,
}
impl Corridors {
    pub fn new(graph: &Diagram, vertical: bool) -> Self {
        let end = graph
            .nodes
            .iter()
            .filter(|n| !auxiliary(n))
            .map(|n| {
                if vertical {
                    n.x + n.width
                } else {
                    n.y + n.height
                }
            })
            .fold(0., f32::max);
        Self {
            vertical,
            divider: if end == 0. { -12. } else { end + 32. },
        }
    }
    pub fn path(&self, a: &PositionedNode, b: &PositionedNode) -> Vec<Point> {
        let coords = |n: &PositionedNode| {
            if self.vertical {
                (n.y, n.x, n.height, n.width)
            } else {
                (n.x, n.y, n.width, n.height)
            }
        };
        let (ax, ay, aw, ah) = coords(a);
        let (bx, by, bw, bh) = coords(b);
        let (am, bm) = (ay + ah / 2., by + bh / 2.);
        let dir = if bx > ax { 1. } else { -1. };
        let start = if dir > 0. { ax + aw } else { ax };
        let end = if dir > 0. { bx } else { bx + bw };
        let cross = auxiliary(a) != auxiliary(b);
        let points = if !cross && ax == bx {
            let rail = ax - 18.;
            vec![(ax, am), (rail, am), (rail, bm), (bx, bm)]
        } else if !cross && (end - start).abs() <= 90. {
            let rail = (start + end) * 0.5;
            vec![(start, am), (rail, am), (rail, bm), (end, bm)]
        } else {
            let y = if cross || auxiliary(a) {
                self.divider
            } else {
                -12.
            };
            let (exit, enter) = if cross { (ax, bx) } else { (start, end) };
            let (r1, r2) = if cross {
                (ax - 16., bx - 16.)
            } else {
                (start + dir * 16., end - dir * 16.)
            };
            vec![
                (exit, am),
                (r1, am),
                (r1, y),
                (r2, y),
                (r2, bm),
                (enter, bm),
            ]
        };
        let mut out = Vec::new();
        for (x, y) in points {
            let point = if self.vertical { (y, x) } else { (x, y) };
            if out.last() != Some(&point) {
                out.push(point);
            }
        }
        out
    }
}

#[test]
fn distant_edges_avoid_intermediate_cards_in_both_directions() {
    use crate::ui::canvas_pane::layout_relation_view;
    let view = serde_json::from_value(serde_json::json!({"nodes":[
        {"id":"ctrl","layer":"entry"},{"id":"service","layer":"function"},
        {"id":"repo","layer":"foundation"},{"id":"dto","role":{"category":"data"}}]}))
    .unwrap();
    for vertical in [true, false] {
        let graph = layout_relation_view(&view, vertical);
        let lanes = Corridors::new(&graph, vertical);
        for a in &graph.nodes {
            for b in &graph.nodes {
                if a.node.id == b.node.id {
                    continue;
                }
                for pair in lanes.path(a, b).windows(2) {
                    let ((x, y), (u, v)) = (pair[0], pair[1]);
                    assert!(x == u || y == v);
                    for n in &graph.nodes {
                        assert!(
                            x.max(u) <= n.x
                                || x.min(u) >= n.x + n.width
                                || y.max(v) <= n.y
                                || y.min(v) >= n.y + n.height
                        );
                    }
                }
            }
        }
    }
}
