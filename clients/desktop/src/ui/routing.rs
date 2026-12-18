use super::canvas_pane::{Diagram, PositionedNode};

pub type Point = (f32, f32);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UmlLineStyle {
    Solid,
    Dashed,
    Dotted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UmlMarker {
    HollowTriangle,
    SolidDiamond,
    HollowDiamond,
    SolidArrow,
    OpenArrow,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UmlEdgeStyle {
    pub line: UmlLineStyle,
    pub marker: UmlMarker,
    pub legend_label: Option<&'static str>,
}

/// Map backend edge kind to standard UML class diagram line style & marker
/// (aligned with uml.md and Web canvasMeta.ts).
pub fn uml_edge_style(kind: &str) -> UmlEdgeStyle {
    match kind {
        "extends" => UmlEdgeStyle {
            line: UmlLineStyle::Solid,
            marker: UmlMarker::HollowTriangle,
            legend_label: Some("继承"),
        },
        "implements" => UmlEdgeStyle {
            line: UmlLineStyle::Dashed,
            marker: UmlMarker::HollowTriangle,
            legend_label: Some("实现"),
        },
        "composition" => UmlEdgeStyle {
            line: UmlLineStyle::Solid,
            marker: UmlMarker::SolidDiamond,
            legend_label: Some("组合"),
        },
        "aggregation" => UmlEdgeStyle {
            line: UmlLineStyle::Solid,
            marker: UmlMarker::HollowDiamond,
            legend_label: Some("聚合"),
        },
        "association" => UmlEdgeStyle {
            line: UmlLineStyle::Solid,
            marker: UmlMarker::SolidArrow,
            legend_label: Some("关联"),
        },
        "http" | "calls" => UmlEdgeStyle {
            line: UmlLineStyle::Solid,
            marker: UmlMarker::SolidArrow,
            legend_label: None,
        },
        "code" | "uses" | "depends" => UmlEdgeStyle {
            line: UmlLineStyle::Dashed,
            marker: UmlMarker::OpenArrow,
            legend_label: Some("依赖"),
        },
        "data" | "table" => UmlEdgeStyle {
            line: UmlLineStyle::Dashed,
            marker: UmlMarker::None,
            legend_label: None,
        },
        "mount" => UmlEdgeStyle {
            line: UmlLineStyle::Dotted,
            marker: UmlMarker::None,
            legend_label: None,
        },
        _ => UmlEdgeStyle {
            line: UmlLineStyle::Dashed,
            marker: UmlMarker::OpenArrow,
            legend_label: None,
        },
    }
}

/// Edge color follows the outgoing (source) layer; if the source is a passive
/// layer (data/support/unclassified) pointing into a trunk layer, adopt the
/// trunk layer color so primary chain ownership stays clear.
pub fn edge_semantic_layer(source_layer: &'static str, target_layer: &'static str) -> &'static str {
    let is_passive = |l: &str| matches!(l, "data" | "support" | "unclassified");
    if is_passive(source_layer) && !is_passive(target_layer) {
        target_layer
    } else {
        source_layer
    }
}

pub fn point_to_polyline_dist(p: Point, pts: &[Point]) -> f32 {
    let mut best = f32::INFINITY;
    for pair in pts.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let dx = b.0 - a.0;
        let dy = b.1 - a.1;
        let len_sq = dx * dx + dy * dy;
        let t = if len_sq <= 1e-6 {
            0.0
        } else {
            (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len_sq).clamp(0.0, 1.0)
        };
        let proj_x = a.0 + t * dx;
        let proj_y = a.1 + t * dy;
        let d = (p.0 - proj_x).hypot(p.1 - proj_y);
        if d < best {
            best = d;
        }
    }
    best
}

pub fn hit_test_edge<T>(items: &[(T, Vec<Point>)], p: Point, threshold: f32) -> Option<usize> {
    let mut best_idx = None;
    let mut best_dist = threshold;
    for (i, (_, pts)) in items.iter().enumerate() {
        let d = point_to_polyline_dist(p, pts);
        if d <= best_dist {
            best_dist = d;
            best_idx = Some(i);
        }
    }
    best_idx
}

#[derive(Clone, Copy)]
struct Rect {
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
}

impl Rect {
    fn from_node(n: &PositionedNode) -> Self {
        Self {
            x1: n.x,
            y1: n.y,
            x2: n.x + n.width,
            y2: n.y + n.height,
        }
    }

    fn hits_segment(&self, p1: Point, p2: Point) -> bool {
        let min_x = p1.0.min(p2.0);
        let max_x = p1.0.max(p2.0);
        let min_y = p1.1.min(p2.1);
        let max_y = p1.1.max(p2.1);
        // Strict interior intersection (touching the boundary at an endpoint is allowed).
        !(max_x <= self.x1 || min_x >= self.x2 || max_y <= self.y1 || min_y >= self.y2)
    }
}

pub struct Corridors {
    rects: Vec<Rect>,
    min_y: f32,
    h_rails: Vec<f32>,
    v_rails: Vec<f32>,
}

impl Corridors {
    pub fn new(graph: &Diagram, _vertical: bool) -> Self {
        let rects: Vec<Rect> = graph.nodes.iter().map(Rect::from_node).collect();
        let min_x = rects.iter().map(|r| r.x1).fold(f32::INFINITY, f32::min);
        let max_x = rects.iter().map(|r| r.x2).fold(f32::NEG_INFINITY, f32::max);
        let min_y = rects.iter().map(|r| r.y1).fold(f32::INFINITY, f32::min);
        let max_y = rects.iter().map(|r| r.y2).fold(f32::NEG_INFINITY, f32::max);

        let (min_x, max_x, min_y, max_y) = if rects.is_empty() {
            (0.0, 0.0, 0.0, 0.0)
        } else {
            (min_x, max_x, min_y, max_y)
        };

        // Collect horizontal & vertical gap midpoints plus outer perimeter rails.
        let mut h_rails = vec![min_y - 18.0, max_y + 18.0];
        let mut v_rails = vec![min_x - 18.0, max_x + 18.0];

        let mut y_edges: Vec<f32> = rects.iter().flat_map(|r| [r.y1, r.y2]).collect();
        y_edges.sort_by(|a, b| a.total_cmp(b));
        for pair in y_edges.windows(2) {
            if pair[1] - pair[0] >= 12.0 {
                let mid = (pair[0] + pair[1]) * 0.5;
                if rects.iter().all(|r| mid <= r.y1 || mid >= r.y2) {
                    h_rails.push(mid);
                }
            }
        }

        let mut x_edges: Vec<f32> = rects.iter().flat_map(|r| [r.x1, r.x2]).collect();
        x_edges.sort_by(|a, b| a.total_cmp(b));
        for pair in x_edges.windows(2) {
            if pair[1] - pair[0] >= 12.0 {
                let mid = (pair[0] + pair[1]) * 0.5;
                if rects.iter().all(|r| mid <= r.x1 || mid >= r.x2) {
                    v_rails.push(mid);
                }
            }
        }

        Self {
            rects,
            min_y,
            h_rails,
            v_rails,
        }
    }

    fn path_clear(&self, pts: &[Point]) -> bool {
        pts.windows(2).all(|pair| {
            let (p1, p2) = (pair[0], pair[1]);
            (p1.0 == p2.0 || p1.1 == p2.1) && self.rects.iter().all(|r| !r.hits_segment(p1, p2))
        })
    }

    fn path_len(pts: &[Point]) -> f32 {
        pts.windows(2)
            .map(|p| (p[1].0 - p[0].0).abs() + (p[1].1 - p[0].1).abs())
            .sum()
    }

    fn simplify(points: Vec<Point>) -> Vec<Point> {
        let mut dedup: Vec<Point> = Vec::with_capacity(points.len());
        for pt in points {
            if dedup.last() != Some(&pt) {
                dedup.push(pt);
            }
        }
        let mut out: Vec<Point> = Vec::with_capacity(dedup.len());
        for pt in dedup {
            if out.len() >= 2 {
                let a = out[out.len() - 2];
                let b = out[out.len() - 1];
                if (a.0 == b.0 && b.0 == pt.0) || (a.1 == b.1 && b.1 == pt.1) {
                    out.pop();
                }
            }
            out.push(pt);
        }
        out
    }

    pub fn path(&self, a: &PositionedNode, b: &PositionedNode) -> Vec<Point> {
        let (ax, ay, aw, ah) = (a.x, a.y, a.width, a.height);
        let (bx, by, bw, bh) = (b.x, b.y, b.width, b.height);
        let (acx, acy) = (ax + aw * 0.5, ay + ah * 0.5);
        let (bcx, bcy) = (bx + bw * 0.5, by + bh * 0.5);

        let mut candidates: Vec<Vec<Point>> = Vec::new();

        // 1. Direct horizontal Z (left -> right or right -> left).
        if ax + aw < bx {
            let mid_x = (ax + aw + bx) * 0.5;
            candidates.push(vec![(ax + aw, acy), (mid_x, acy), (mid_x, bcy), (bx, bcy)]);
        } else if bx + bw < ax {
            let mid_x = (bx + bw + ax) * 0.5;
            candidates.push(vec![(ax, acy), (mid_x, acy), (mid_x, bcy), (bx + bw, bcy)]);
        }

        // 2. Direct vertical Z (top -> bottom or bottom -> top).
        if ay + ah < by {
            let mid_y = (ay + ah + by) * 0.5;
            candidates.push(vec![(acx, ay + ah), (acx, mid_y), (bcx, mid_y), (bcx, by)]);
        } else if by + bh < ay {
            let mid_y = (by + bh + ay) * 0.5;
            candidates.push(vec![(acx, ay), (acx, mid_y), (bcx, mid_y), (bcx, by + bh)]);
        }

        // 3. Same-column or same-row local gutter rails.
        for rail_x in [ax - 14.0, ax + aw + 14.0, bx - 14.0, bx + bw + 14.0] {
            let exit_a = if rail_x < acx { ax } else { ax + aw };
            let enter_b = if rail_x < bcx { bx } else { bx + bw };
            candidates.push(vec![
                (exit_a, acy),
                (rail_x, acy),
                (rail_x, bcy),
                (enter_b, bcy),
            ]);
        }
        for rail_y in [ay - 12.0, ay + ah + 12.0, by - 12.0, by + bh + 12.0] {
            let exit_a = if rail_y < acy { ay } else { ay + ah };
            let enter_b = if rail_y < bcy { by } else { by + bh };
            candidates.push(vec![
                (acx, exit_a),
                (acx, rail_y),
                (bcx, rail_y),
                (bcx, enter_b),
            ]);
        }

        // 4. Horizontal corridor rails (exit via left/right gutter of a, travel along y_rail, enter via left/right gutter of b).
        let a_gutters_x = [ax - 14.0, ax + aw + 14.0];
        let b_gutters_x = [bx - 14.0, bx + bw + 14.0];
        for &y_rail in &self.h_rails {
            for &rx_a in &a_gutters_x {
                let exit_a = if rx_a < acx { ax } else { ax + aw };
                for &rx_b in &b_gutters_x {
                    let enter_b = if rx_b < bcx { bx } else { bx + bw };
                    candidates.push(vec![
                        (exit_a, acy),
                        (rx_a, acy),
                        (rx_a, y_rail),
                        (rx_b, y_rail),
                        (rx_b, bcy),
                        (enter_b, bcy),
                    ]);
                }
            }
        }

        // 5. Vertical corridor rails (exit via top/bottom gutter of a, travel along x_rail, enter via top/bottom gutter of b).
        let a_gutters_y = [ay - 10.0, ay + ah + 10.0];
        let b_gutters_y = [by - 10.0, by + bh + 10.0];
        for &x_rail in &self.v_rails {
            for &ry_a in &a_gutters_y {
                let exit_a = if ry_a < acy { ay } else { ay + ah };
                for &ry_b in &b_gutters_y {
                    let enter_b = if ry_b < bcy { by } else { by + bh };
                    candidates.push(vec![
                        (acx, exit_a),
                        (acx, ry_a),
                        (x_rail, ry_a),
                        (x_rail, ry_b),
                        (bcx, ry_b),
                        (bcx, enter_b),
                    ]);
                }
            }
        }

        // Choose the shortest completely obstacle-free orthogonal path.
        if let Some(best) = candidates
            .into_iter()
            .filter(|c| self.path_clear(c))
            .min_by(|p, q| Self::path_len(p).total_cmp(&Self::path_len(q)))
        {
            return Self::simplify(best);
        }

        // Guaranteed outer-perimeter fallback.
        let outer_y = self.min_y - 24.0;
        Self::simplify(vec![
            (ax, acy),
            (ax - 14.0, acy),
            (ax - 14.0, outer_y),
            (bx - 14.0, outer_y),
            (bx - 14.0, bcy),
            (bx, bcy),
        ])
    }
}

#[test]
fn distant_edges_avoid_intermediate_cards_in_both_directions() {
    use crate::ui::canvas_pane::layout_relation_view;
    let view = serde_json::from_value(serde_json::json!({
        "nodes":[
            {"id":"ctrl","layer":"entry"},
            {"id":"dto","role":{"category":"data"}},
            {"id":"conv","role":{"category":"support"}},
            {"id":"service","layer":"function"},
            {"id":"repo","layer":"foundation"},
            {"id":"global","role":{"category":"support"}}
        ],
        "edges":[
            {"from":"ctrl","to":"dto","kind":"uses"},
            {"from":"dto","to":"conv","kind":"uses"},
            {"from":"conv","to":"service","kind":"uses"},
            {"from":"ctrl","to":"global","kind":"uses"},
            {"from":"service","to":"global","kind":"uses"},
            {"from":"repo","to":"global","kind":"uses"}
        ]
    }))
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
                                || y.min(v) >= n.y + n.height,
                            "edge {} -> {} hit card {}",
                            a.node.id,
                            b.node.id,
                            n.node.id
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn uml_styles_semantics_and_hit_testing() {
    assert_eq!(uml_edge_style("extends").line, UmlLineStyle::Solid);
    assert_eq!(uml_edge_style("extends").marker, UmlMarker::HollowTriangle);
    assert_eq!(uml_edge_style("implements").line, UmlLineStyle::Dashed);
    assert_eq!(uml_edge_style("implements").marker, UmlMarker::HollowTriangle);
    assert_eq!(uml_edge_style("composition").marker, UmlMarker::SolidDiamond);
    assert_eq!(uml_edge_style("aggregation").marker, UmlMarker::HollowDiamond);
    assert_eq!(uml_edge_style("association").marker, UmlMarker::SolidArrow);
    assert_eq!(uml_edge_style("code").line, UmlLineStyle::Dashed);
    assert_eq!(uml_edge_style("code").marker, UmlMarker::OpenArrow);
    assert_eq!(uml_edge_style("mount").line, UmlLineStyle::Dotted);
    assert_eq!(uml_edge_style("mount").marker, UmlMarker::None);

    // Outgoing trunk layer owns edge color; passive -> trunk adopts trunk color.
    assert_eq!(edge_semantic_layer("entry", "function"), "entry");
    assert_eq!(edge_semantic_layer("function", "foundation"), "function");
    assert_eq!(edge_semantic_layer("data", "function"), "function");
    assert_eq!(edge_semantic_layer("data", "support"), "data");

    let edges = vec![
        ("e1", vec![(0.0, 0.0), (100.0, 0.0)]),
        ("e2", vec![(0.0, 50.0), (100.0, 50.0)]),
    ];
    assert_eq!(hit_test_edge(&edges, (40.0, 4.0), 7.0), Some(0));
    assert_eq!(hit_test_edge(&edges, (40.0, 47.0), 7.0), Some(1));
    assert_eq!(hit_test_edge(&edges, (40.0, 25.0), 7.0), None);
}
