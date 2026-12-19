use super::*;
use crate::api::types::{BoardModule, Workbench};
use std::collections::BTreeMap;

const LANE: f32 = 340.;
const CARD: f32 = 264.;
const HEAD: f32 = 60.;
const ROW: f32 = 28.;
type Pt = (f32, f32);

#[derive(Default)]
pub(super) struct State {
    pub(super) expanded: HashSet<String>,
    pub(super) focus: Option<(String, Option<String>)>,
    only_related: bool,
    hide_candidates: bool,
    hover: Option<String>,
}
impl State {
    pub fn sync(&mut self, g: Option<&Workbench>) {
        let Some(g) = g else {
            *self = Self::default();
            return;
        };
        let ids: HashSet<_> = g.modules.iter().map(|m| m.id.as_str()).collect();
        self.expanded.retain(|m| ids.contains(m.as_str()));
        if let Some((id, f)) = &self.focus {
            if !g.modules.iter().any(|m| {
                m.id == *id
                    && f.as_ref()
                        .is_none_or(|k| m.features.iter().any(|x| &x.id == k))
            }) {
                self.focus = None;
            }
        }
        self.hover = None;
    }
}

struct Wire {
    points: Vec<Pt>,
    candidate: bool,
    active: bool,
    hint: String,
    count: usize,
}
struct Scene {
    cards: Vec<Pt>,
    counts: Vec<usize>,
    w: f32,
    h: f32,
    wires: Vec<Wire>,
    lit: HashSet<usize>,
    features: HashSet<String>,
}

fn layout(g: &Workbench, state: &State) -> Scene {
    let mut heights = vec![64.; g.projects.len()];
    let mut counts = vec![0; g.projects.len()];
    let mut cards = vec![(0., 0.); g.modules.len()];
    let mut ports = HashMap::new();
    let mut lit = HashSet::new();
    let mut features = HashSet::new();
    let lanes: HashMap<_, _> = g
        .projects
        .iter()
        .enumerate()
        .map(|(i, p)| (&p.id, i))
        .collect();
    for (i, m) in g.modules.iter().enumerate() {
        let Some(&lane) = lanes.get(&m.project_id) else {
            continue;
        };
        let open = state.expanded.contains(&m.id);
        counts[lane] += 1;
        cards[i] = (lane as f32 * LANE + (LANE - CARD) / 2., heights[lane]);
        heights[lane] += HEAD
            + if m.progress.is_null() { 0. } else { 36. }
            + 20.
            + if open {
                ROW * m.features.len() as f32
            } else {
                0.
            };
        for (j, f) in m.features.iter().enumerate() {
            ports.insert(&f.id, (i, if open { j + 1 } else { 0 }, &f.name));
        }
        if state.focus.as_ref().is_some_and(|(id, _)| id == &m.id) {
            lit.insert(i);
        }
    }
    let mut groups = BTreeMap::new();
    for edge in &g.edges {
        if state.hide_candidates && edge.candidate {
            continue;
        }
        let (Some(&(a, r, from)), Some(&(b, t, to))) = (ports.get(&edge.from), ports.get(&edge.to))
        else {
            continue;
        };
        if a == b && r == t {
            continue;
        }
        let active = state.focus.as_ref().is_some_and(|(id, f)| match f {
            Some(id) => id == &edge.from || id == &edge.to,
            None => id == &g.modules[a].id || id == &g.modules[b].id,
        });
        if active {
            lit.extend([a, b]);
            features.extend([edge.from.clone(), edge.to.clone()]);
        } else if state.only_related && state.focus.is_some() {
            continue;
        }
        let item = groups
            .entry((a, r, b, t, edge.candidate))
            .or_insert((false, Vec::new()));
        item.0 |= active;
        item.1.push(format!("{} → {}  ·  {}", from, to, edge.label));
    }
    let mut wires = vec![];
    let mut tracks = 0;
    for ((a, r, b, t, candidate), (active, labels)) in groups {
        let port = |i: usize, row: usize| {
            let (x, y) = cards[i];
            (
                x,
                y + if row == 0 {
                    HEAD / 2.
                } else {
                    HEAD + (row as f32 - 0.5) * ROW
                },
            )
        };
        let (x, y) = port(a, r);
        let (u, v) = port(b, t);
        // Route long links above the cards so intermediary lanes stay readable.
        let dir = if x <= u { 1. } else { -1. };
        let start = if dir > 0. { x + CARD } else { x };
        let end = if x == u || dir < 0. { u + CARD } else { u };
        let gap = 14. + (wires.len() % 5) as f32 * 5.;
        let bend = start + dir * gap;
        let mut points = vec![(start, y), (bend, y)];
        if (x - u).abs() > LANE + 1. {
            let top = 44. + (tracks % 5) as f32 * 3.;
            tracks += 1;
            points.extend([(bend, top), (end - dir * gap, top), (end - dir * gap, v)]);
        } else {
            points.push((bend, v));
        }
        points.push((end, v));
        wires.push(Wire {
            points,
            candidate,
            active,
            count: labels.len(),
            hint: labels.join("   /   "),
        });
    }
    wires.sort_by_key(|w| w.active);
    Scene {
        w: LANE * g.projects.len() as f32,
        h: heights.into_iter().fold(170., f32::max),
        cards,
        counts,
        wires,
        lit,
        features,
    }
}

fn button(label: &'static str, on: bool) -> gpui::Stateful<gpui::Div> {
    div()
        .id(label)
        .px(px(9.))
        .py(px(5.))
        .rounded(px(5.))
        .cursor_pointer()
        .text_size(px(12.))
        .text_color(if on {
            Theme::accent_blue()
        } else {
            Theme::text_secondary()
        })
        .when(on, |d| d.bg(Theme::bg_selected()))
        .hover(|s| s.bg(Theme::bg_hover()))
        .child(label)
}

impl CodialApp {
    fn board_row(
        &self,
        m: &BoardModule,
        feature: Option<String>,
        lit: bool,
        z: f32,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let id = m.id.clone();
        let name = m.name.clone();
        let key = SharedString::from(format!("board-row-{:?}-{:?}", id, feature));
        let selected = self
            .board
            .focus
            .as_ref()
            .is_some_and(|(a, b)| a == &id && b == &feature);
        div()
            .id(key)
            .flex()
            .items_center()
            .flex_none()
            .gap(px(7. * z))
            .px(px(10. * z))
            .cursor_pointer()
            .text_size(px(12. * z))
            .text_color(if selected || lit {
                Theme::accent_blue()
            } else {
                Theme::text_primary()
            })
            .when(selected, |d| d.bg(Theme::bg_selected()))
            .hover(|s| s.bg(Theme::bg_hover()))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, e: &gpui::ClickEvent, _, cx| {
                cx.stop_propagation();
                this.board.focus = Some((id.clone(), feature.clone()));
                if this.layout.docs_active() && this.spec.id != id {
                    this.show_docs(&id, "module");
                }
                this.selected_node_id = Some(format!("module:{id}"));
                this.selected_feature = feature.clone();
                this.inspected = None;
                if e.click_count() > 1 {
                    this.open_module(&id, &name, feature.clone());
                }
                cx.notify();
            }))
    }

    pub(super) fn render_board(
        &self,
        mut surface: gpui::Stateful<gpui::Div>,
        tab: u64,
        vp: CanvasViewport,
        bounds: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let Some(g) = self.facts.workbench.as_ref() else {
            return surface.child(
                div()
                    .p(px(36.))
                    .text_color(Theme::text_secondary())
                    .child("未收到工作台数据，请连接支持工作台的新版服务端并刷新。"),
            );
        };
        if !self.domains.canvas() {
            return self.domain_page(g, tab, cx);
        }
        let source = g;
        let domain = self.domains.selected(g);
        let filtered = self.domains.project(g);
        let g = filtered.as_ref().unwrap_or(g);
        let state = &self.board;
        let scene = layout(g, state);
        let (z, dx, dy) = (vp.zoom, vp.pan_x, vp.pan_y);
        let x = |v: f32| px(dx + v * z);
        let y = |v: f32| px(dy + v * z);
        for (i, p) in g.projects.iter().enumerate() {
            let n = scene.counts[i];
            surface = surface.child(
                div()
                    .absolute()
                    .left(x(i as f32 * LANE + 3.))
                    .top(y(0.))
                    .w(px((LANE - 6.) * z))
                    .h(px(scene.h * z))
                    .rounded(px(9. * z))
                    .border_1()
                    .border_color(Theme::border())
                    .bg(Theme::bg_app())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(9. * z))
                            .px(px(14. * z))
                            .h(px(39. * z))
                            .bg(Theme::bg_panel_header())
                            .text_size(px(13. * z))
                            .text_color(Theme::accent_blue())
                            .child("◇")
                            .child(
                                div()
                                    .flex_1()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(Theme::text_primary())
                                    .child(p.name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(11. * z))
                                    .text_color(Theme::text_muted())
                                    .child(format!("{n} 个模块")),
                            ),
                    )
                    .when(n == 0, |d| {
                        d.child(
                            div()
                                .p(px(26. * z))
                                .text_size(px(12. * z))
                                .text_color(Theme::text_muted())
                                .child("当前范围内暂无模块"),
                        )
                    }),
            );
        }
        let focus = state.focus.is_some();
        let wires = std::rc::Rc::new(scene.wires);
        let lines = wires.clone();
        surface = surface.child(
            canvas(
                move |_, _, _| lines,
                move |b, lines, window, _| {
                    let pos = |(x, y): Pt| b.origin + point(px(dx + x * z), px(dy + y * z));
                    for w in lines.iter() {
                        let mut color = if w.candidate {
                            Theme::accent_amber()
                        } else if w.active {
                            Theme::accent_blue()
                        } else {
                            Theme::text_muted()
                        };
                        if focus && !w.active {
                            color.a = 0.16;
                        }
                        let mut path = PathBuilder::stroke(px(if w.active { 2.3 } else { 1.35 }));
                        for pair in w.points.windows(2) {
                            let [(x, y), (a, b)] = [pair[0], pair[1]];
                            let len = (x - a).hypot(y - b);
                            if len < 0.1 {
                                continue;
                            }
                            if w.candidate {
                                let mut k = 0.;
                                let at =
                                    |f: f32| pos((x + (a - x) * f / len, y + (b - y) * f / len));
                                while k < len {
                                    path.move_to(at(k));
                                    path.line_to(at((k + 5.).min(len)));
                                    k += 9.;
                                }
                            } else {
                                path.move_to(pos((x, y)));
                                path.line_to(pos((a, b)));
                            }
                        }
                        let &(x, y) = w.points.last().unwrap();
                        let sign = (w.points[w.points.len() - 2].0 - x).signum();
                        path.move_to(pos((x + sign * 7., y - 4.)));
                        path.line_to(pos((x, y)));
                        path.line_to(pos((x + sign * 7., y + 4.)));
                        if let Ok(p) = path.build() {
                            window.paint_path(p, color);
                        }
                    }
                },
            )
            .absolute()
            .size_full(),
        );
        for w in wires.iter().filter(|w| w.count > 1) {
            let (a, b) = w.points[1];
            surface = surface.child(
                div()
                    .absolute()
                    .left(x(a - 6.))
                    .top(y(b - 9.))
                    .px(px(3. * z))
                    .bg(Theme::bg_panel())
                    .text_size(px(10. * z))
                    .text_color(Theme::text_secondary())
                    .child(w.count.to_string()),
            );
        }
        for (i, m) in g.modules.iter().enumerate() {
            let (a, b) = scene.cards[i];
            if b == 0. {
                continue;
            }
            let open = state.expanded.contains(&m.id);
            let lit = scene.lit.contains(&i);
            let chosen = state.focus.as_ref().is_some_and(|(id, _)| *id == m.id);
            let key = m.id.clone();
            let member = domain.and_then(|d| d.members.iter().find(|v| v.module_id == m.id));
            let total = source
                .modules
                .iter()
                .find(|original| original.id == m.id)
                .map_or(m.features.len(), |original| original.features.len());
            let external = domain.is_some() && member.is_none();
            let more = self.domains.extra.contains(&m.id);
            let label = if domain.is_none() {
                format!(
                    "{} 功能    {} 入口    {} 出口",
                    m.features.len(),
                    m.entries,
                    m.exits
                )
            } else if external {
                format!("域外依赖  ·  {} / {} 功能", m.features.len(), total)
            } else {
                format!("{} / {} 功能", m.features.len(), total)
            };
            let docs_id = m.id.clone();
            let changed = self.facts.impact["affectedModules"]
                .as_array()
                .is_some_and(|v| v.iter().any(|id| id == &m.id));
            let mut card = div()
                .absolute()
                .left(x(a))
                .top(y(b))
                .w(px(CARD * z))
                .rounded(px(9. * z))
                .shadow_sm()
                .border_1()
                .border_color(if chosen {
                    Theme::accent_blue()
                } else if lit {
                    Theme::accent_cyan()
                } else {
                    Theme::border_strong()
                })
                .when(focus && !lit, |d| d.opacity(0.53))
                .bg(Theme::bg_card())
                .overflow_hidden()
                .flex()
                .flex_col()
                .child(
                    self.board_row(m, None, lit, z, cx)
                        .h(px(HEAD * z))
                        .when(!chosen, |v| v.bg(Theme::bg_card_header()))
                        .child(
                            div()
                                .id(SharedString::from(format!("expand-{key}")))
                                .px(px(5. * z))
                                .py(px(9. * z))
                                .rounded(px(4.))
                                .text_color(Theme::accent_blue())
                                .hover(|s| s.bg(Theme::bg_selected()))
                                .child(if open { "▾" } else { "▸" })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    if !this.board.expanded.remove(&key) {
                                        this.board.expanded.insert(key.clone());
                                    }
                                    cx.notify();
                                })),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(4. * z))
                                .child(
                                    div()
                                        .truncate()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_size(px(13. * z))
                                        .child(if changed {
                                            format!("•  {}", m.name)
                                        } else {
                                            m.name.clone()
                                        }),
                                )
                                .child(
                                    div()
                                        .text_size(px(11. * z))
                                        .text_color(Theme::text_muted())
                                        .when(external, |s| s.text_color(Theme::accent_amber()))
                                        .child(label),
                                ),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("spec-{docs_id}")))
                                .py(px(5. * z))
                                .px(px(5. * z))
                                .rounded(px(5. * z))
                                .bg(Theme::bg_selected())
                                .text_color(Theme::accent_blue())
                                .text_size(px(11. * z))
                                .child("文档")
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    cx.stop_propagation();
                                    s.show_docs(&docs_id, "module");
                                    cx.notify();
                                })),
                        )
                        .when(
                            member.is_some_and(|v| v.scope == "selected")
                                && (more || total > m.features.len()),
                            |row| {
                                let id = m.id.clone();
                                row.child(
                                    div()
                                        .id(SharedString::from(format!("extra-{id}")))
                                        .px(px(5. * z))
                                        .py(px(6. * z))
                                        .rounded(px(4.))
                                        .text_size(px(11. * z))
                                        .text_color(Theme::accent_blue())
                                        .hover(|s| s.bg(Theme::bg_selected()))
                                        .child(if more {
                                            "收起其他".to_owned()
                                        } else {
                                            format!("+{} 功能", total - m.features.len())
                                        })
                                        .on_click(cx.listener(move |s, _, _, cx| {
                                            cx.stop_propagation();
                                            if !s.domains.extra.remove(&id) {
                                                s.domains.extra.insert(id.clone());
                                            }
                                            s.board.expanded.insert(id.clone());
                                            s.board.focus = None;
                                            s.sync_selection();
                                            cx.notify();
                                        })),
                                )
                            },
                        ),
                );
            if open {
                for f in &m.features {
                    let hot = scene.features.contains(&f.id);
                    card = card.child(
                        self.board_row(m, Some(f.id.clone()), hot, z, cx)
                            .h(px(ROW * z))
                            .border_t_1()
                            .border_color(Theme::border())
                            .child(
                                div()
                                    .text_color(if hot {
                                        Theme::accent_blue()
                                    } else {
                                        Theme::text_muted()
                                    })
                                    .child("ƒ"),
                            )
                            .child(div().flex_1().truncate().child(f.name.clone())),
                    );
                }
            }
            if !m.progress.is_null() {
                let p = &m.progress;
                let done = p["done"].as_u64().unwrap_or(0);
                let total = p["total"].as_u64().unwrap_or(0);
                let color = if p["status"] == "review" {
                    Theme::accent_amber()
                } else {
                    Theme::accent_green()
                };
                let id = m.id.clone();
                let dev = id.clone();
                card = card.child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_none()
                        .h(px(36. * z))
                        .bg(Theme::bg_card_header())
                        .border_t_1()
                        .border_color(Theme::border())
                        .child(
                            div()
                                .flex()
                                .flex_1()
                                .items_center()
                                .text_size(px(11. * z))
                                .text_color(color)
                                .px(px(10. * z))
                                .gap(px(6. * z))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .child(
                                    div()
                                        .id(SharedString::from(format!("req-{id}")))
                                        .flex_1()
                                        .truncate()
                                        .cursor_pointer()
                                        .child(format!(
                                            "{}  {}",
                                            if p["status"] == "review" {
                                                "待验收"
                                            } else {
                                                "进行中"
                                            },
                                            p["title"].as_str().unwrap_or("")
                                        ))
                                        .on_click(cx.listener(move |s, _, _, cx| {
                                            cx.stop_propagation();
                                            s.show_docs(&id, "spec");
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    div()
                                        .id(SharedString::from(format!("dev-{dev}")))
                                        .cursor_pointer()
                                        .child(format!("{done} / {total}"))
                                        .on_click(cx.listener(move |s, _, _, cx| {
                                            cx.stop_propagation();
                                            s.show_docs(&dev, "dev");
                                            cx.notify();
                                        })),
                                ),
                        )
                        .child(
                            div()
                                .h(px(3. * z))
                                .w(px((CARD - 2.) * z * done as f32 / total.max(1) as f32))
                                .bg(color),
                        ),
                );
            }
            surface = surface.child(card);
        }
        let (width, height) = (scene.w, scene.h);
        let hover_bounds = bounds.clone();
        surface = surface
            .on_mouse_move(cx.listener(move |this, e: &MouseMoveEvent, _, cx| {
                if this.dragging_canvas.is_some() {
                    return;
                }
                let origin = hover_bounds.get().origin;
                let x = (f32::from(e.position.x - origin.x) - dx) / z;
                let y = (f32::from(e.position.y - origin.y) - dy) / z;
                let pad = 4. / z;
                let hover = wires
                    .iter()
                    .rev()
                    .find(|w| {
                        w.points.windows(2).any(|p| {
                            let (a, b) = p[0];
                            let (u, v) = p[1];
                            x >= a.min(u) - pad
                                && x <= a.max(u) + pad
                                && y >= b.min(v) - pad
                                && y <= b.max(v) + pad
                        })
                    })
                    .map(|w| format!("{}{}", if w.candidate { "待确认 · " } else { "" }, w.hint));
                if this.board.hover != hover {
                    this.board.hover = hover;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(|this, _, _, cx| {
                this.board.focus = None;
                this.selected_feature = None;
                this.selected_node_id = None;
                this.inspected = None;
                cx.notify();
            }));
        let all = !g.modules.is_empty() && g.modules.iter().all(|m| state.expanded.contains(&m.id));
        let visible: Vec<_> = g.modules.iter().map(|m| m.id.clone()).collect();
        let mut tools =
            div()
                .id("board-tools")
                .absolute()
                .left(px(10.))
                .top(px(8.))
                .right(px(10.))
                .flex()
                .items_center()
                .gap(px(4.))
                .p(px(4.))
                .rounded(px(7.))
                .border_1()
                .border_color(Theme::border())
                .bg(Theme::bg_panel())
                .overflow_x_scroll()
                .child(button("‹ 业务域", false).flex_none().on_click(cx.listener(
                    |this, _, _, cx| {
                        this.open_domain_home();
                        cx.notify();
                    },
                )))
                .when_some(domain, |v, d| {
                    v.child(
                        div()
                            .flex_none()
                            .text_color(Theme::accent_blue())
                            .text_size(px(12.))
                            .child(d.name.clone()),
                    )
                    .child(
                        button("域外关联", self.domains.outside)
                            .flex_none()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.domains.outside ^= true;
                                this.board.focus = None;
                                this.sync_selection();
                                cx.notify();
                            })),
                    )
                })
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .flex_none()
                        .px(px(8.))
                        .text_size(px(12.))
                        .text_color(Theme::text_secondary())
                        .child(format!(
                            "{} 工程 · {} 模块",
                            g.projects.len(),
                            g.modules.len()
                        )),
                );
        tools = tools
            .child(
                button(if all { "全部折叠" } else { "全部展开" }, false)
                    .flex_none()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.board.expanded.clear();
                        if !all {
                            this.board.expanded.extend(visible.iter().cloned());
                        }
                        cx.notify();
                    })),
            )
            .child(
                button("仅选中关联", state.only_related)
                    .flex_none()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.board.only_related ^= true;
                        cx.notify();
                    })),
            )
            .child(
                button("候选连线", !state.hide_candidates)
                    .flex_none()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.board.hide_candidates ^= true;
                        cx.notify();
                    })),
            )
            .child(button("适应画布", false).flex_none().on_click(cx.listener(
                move |this, _, _, cx| {
                    let size = bounds.get().size;
                    let v = this.canvas_viewports.entry(tab).or_default();
                    v.fit(size.width.into(), size.height.into(), width, height);
                    v.pan_y = v.pan_y.max(56.);
                    cx.notify();
                },
            )))
            .child(button("重置", false).flex_none().on_click(cx.listener(
                move |this, _, _, cx| {
                    this.canvas_viewports.remove(&tab);
                    this.board = Default::default();
                    this.domains.extra.clear();
                    this.domains.outside = false;
                    this.sync_selection();
                    cx.notify();
                },
            )))
            .child(
                div()
                    .text_color(Theme::text_muted())
                    .text_size(px(11.))
                    .child(format!("{:.0}%", z * 100.)),
            );
        let hint = if g.projects.is_empty() {
            "请先添加工程并扫描"
        } else if state.only_related && !focus {
            "请选择模块或功能查看直接关联"
        } else {
            "单击高亮关联 · 双击进入工程画布 · 橙色虚线为候选 · 圆点表示最近扫描影响"
        };
        surface.child(tools).child(
            div()
                .absolute()
                .bottom(px(10.))
                .left(px(12.))
                .right(px(12.))
                .px(px(10.))
                .py(px(5.))
                .rounded(px(5.))
                .truncate()
                .text_size(px(11.))
                .text_color(Theme::text_secondary())
                .bg(Theme::bg_panel())
                .child(state.hover.clone().unwrap_or_else(|| hint.into())),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Workbench {
        serde_json::from_value(serde_json::json!({
 "projects":[{"id":"web","name":"frontend"},{"id":"api","name":"backend"}],
 "modules":[{"projectId":"web","id":"a","name":"登录","entries":1,"exits":2,"features":[{"id":"f","name":"login"},{"id":"g","name":"logout"}]},
 {"projectId":"api","id":"b","name":"认证","entries":1,"exits":0,"features":[{"id":"h","name":"auth"}]}],
 "edges":[{"from":"f","to":"h","label":"login","candidate":false},{"from":"g","to":"h","label":"logout","candidate":false},{"from":"f","to":"g","label":"maybe","candidate":true}]
 })).unwrap()
    }
    #[test]
    fn aggregation_focus_and_partial_expansion() {
        let g = sample();
        let mut s = State::default();
        let collapsed = layout(&g, &s);
        assert_eq!(collapsed.wires.len(), 1);
        assert_eq!(collapsed.wires[0].count, 2);
        s.expanded.insert("a".into());
        let open = layout(&g, &s);
        assert_eq!(open.wires.len(), 3);
        assert_ne!(open.wires[0].points[0], open.wires[2].points[0]);
        s.focus = Some(("a".into(), Some("f".into())));
        s.only_related = true;
        s.hide_candidates = true;
        let filtered = layout(&g, &s);
        assert_eq!(open.cards, filtered.cards);
        assert_eq!(filtered.wires.len(), 1);
        assert!(filtered.wires[0].active);
        assert!(filtered.features.contains("h") && !filtered.features.contains("g"));
        s.sync(Some(&Workbench::default()));
        assert!(s.expanded.is_empty() && s.focus.is_none());
    }
}
