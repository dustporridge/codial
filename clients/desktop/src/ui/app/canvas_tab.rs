//! Main relation / module / project canvas tab renderer and pointer interaction handlers.
use super::*;

impl CodialApp {
    pub(super) fn render_canvas_tab(
        &self,
        tab_id: u64,
        center_id: Option<&str>,
        workbench: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let vp = self.viewport_for(tab_id);

        let view_opt = center_id.and_then(|id| self.relations_cache.get(id));
        let is_loading = center_id.is_some_and(|id| self.relations_loading.contains(id));

        let bounds = std::rc::Rc::new(std::cell::Cell::new(Bounds::<Pixels>::default()));
        let measured = bounds.clone();
        let wheel_bounds = bounds.clone();
        let mut surface = div()
            .id(ElementId::Name(SharedString::from(format!(
                "canvas-surface-{tab_id}"
            ))))
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(Theme::bg_canvas())
            .child(
                canvas(
                    move |b, _, _| measured.set(b),
                    |b, _, window, _| {
                        let dot = if Theme::dark() {
                            gpui::rgba(0xffffff0e)
                        } else {
                            gpui::rgba(0x0f172a19)
                        };
                        let w: f32 = b.size.width.into();
                        let h: f32 = b.size.height.into();
                        for x in (10..w as usize).step_by(20) {
                            for y in (10..h as usize).step_by(20) {
                                window.paint_quad(gpui::fill(
                                    Bounds::new(
                                        b.origin + point(px(x as f32), px(y as f32)),
                                        gpui::size(px(1.4), px(1.4)),
                                    ),
                                    dot,
                                ));
                            }
                        }
                    },
                )
                .absolute()
                .size_full(),
            )
            .on_scroll(cx.listener(move |this, ev: &gpui::ScrollEvent, _, cx| {
                let origin = wheel_bounds.get().origin;
                let delta: f32 = ev.delta.pixel_delta(px(18.)).y.into();
                let v = this.viewport_mut(tab_id);
                v.auto_fit = false;
                v.zoom_at(
                    (ev.position.x - origin.x).into(),
                    (ev.position.y - origin.y).into(),
                    v.zoom * (delta * 0.003).exp(),
                );
                cx.stop_propagation();
                cx.notify();
            }))
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.dragging_canvas = None),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, _, _cx| {
                    let cur = this.viewport_mut(tab_id).clone();
                    this.dragging_canvas = Some((tab_id, ev.position, cur.pan_x, cur.pan_y));
                }),
            );

        if workbench {
            return self.render_board(surface, tab_id, vp, bounds, cx);
        }
        if let Some(pid) = center_id.and_then(|id| id.strip_prefix("project:")) {
            return self.render_project_board(pid, surface, tab_id, vp, bounds, cx);
        }
        if let Some(raw_view) = view_opt {
            let enriched_view = enrich_interface_methods(raw_view, &self.facts);
            let view = &enriched_view;
            let diagram = layout_relation_view_filtered(view, vp.vertical, vp.filter);
            let focus = vp
                .feature
                .as_ref()
                .and_then(|id| view.feature_focus.get(id));
            let selected_edge = vp.selected_edge.clone();
            let hovered_edge = vp.hovered_edge.clone();
            let is_module = center_id.is_some_and(|id| id.starts_with("module:"));
            let zoom = vp.zoom;
            let pan_x = vp.pan_x;
            let pan_y = vp.pan_y;
            if hovered_edge.is_some() {
                surface = surface.cursor_pointer();
            }
            for lane in &diagram.lanes {
                let color = Theme::layer_color(lane.layer);
                surface = surface.child(
                    div()
                        .absolute()
                        .left(px(pan_x + lane.x * zoom))
                        .top(px(pan_y + lane.y * zoom))
                        .w(px(lane.width * zoom))
                        .h(px(lane.height * zoom))
                        .rounded(px(10. * zoom))
                        .bg(Theme::layer_lane_bg(lane.layer))
                        .border_1()
                        .border_color(Theme::layer_border(lane.layer))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8. * zoom))
                                .px(px(12. * zoom))
                                .h(px(34. * zoom))
                                .text_size(px(12. * zoom))
                                .text_color(color)
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(Theme::layer_label(lane.layer))
                                .child(
                                    div()
                                        .text_color(Theme::text_muted())
                                        .child(lane.count.to_string()),
                                ),
                        ),
                );
            }
            let rects: HashMap<_, _> = diagram
                .nodes
                .iter()
                .map(|n| (n.node.id.as_str(), n))
                .collect();
            let corridors = crate::ui::routing::Corridors::new(&diagram, vp.vertical);
            let mut hit_targets: Vec<((String, String, String), Vec<(f32, f32)>)> = Vec::new();
            let mut segments: Vec<_> = view
                .edges
                .iter()
                .filter_map(|edge| {
                    let a = rects.get(edge.from.as_str())?;
                    let b = rects.get(edge.to.as_str())?;
                    if edge.from == edge.to {
                        return None;
                    }
                    let path = corridors.path(a, b);
                    let edge_key = (edge.from.clone(), edge.to.clone(), edge.kind.clone());
                    hit_targets.push((edge_key.clone(), path.clone()));

                    let is_selected_edge = selected_edge.as_ref() == Some(&edge_key);
                    let is_hovered_edge = hovered_edge.as_ref() == Some(&edge_key);
                    let in_feature_focus = focus.is_some_and(|f| {
                        f.edges
                            .iter()
                            .any(|[s, t]| s == &edge.from && t == &edge.to)
                    });
                    let active = is_selected_edge || in_feature_focus;
                    let dimmed = !is_hovered_edge
                        && ((selected_edge.is_some() && !is_selected_edge)
                            || (focus.is_some() && !in_feature_focus));

                    let sem_layer = crate::ui::routing::edge_semantic_layer(
                        a.node.effective_layer(),
                        b.node.effective_layer(),
                    );
                    let mut color = Theme::layer_color(sem_layer);
                    color.a = if active || is_hovered_edge {
                        1.0
                    } else if dimmed {
                        0.20
                    } else {
                        0.66
                    };
                    let style = crate::ui::routing::uml_edge_style(&edge.kind);
                    Some((path, style, active, is_hovered_edge, color))
                })
                .collect();
            let visible_edge_count = segments.len();
            segments.sort_by_key(|(_, _, active, hovered, _)| (*active, *hovered));

            let click_bounds = bounds.clone();
            let hover_bounds = bounds.clone();
            let hit_targets = std::rc::Rc::new(hit_targets);
            let hover_targets = hit_targets.clone();
            surface = surface
                .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _, cx| {
                    if let Some((drag_tab, start_pos, orig_x, orig_y)) = this.dragging_canvas {
                        if drag_tab == tab_id {
                            let dx: f32 = (ev.position.x - start_pos.x).into();
                            let dy: f32 = (ev.position.y - start_pos.y).into();
                            let entry = this.viewport_mut(tab_id);
                            entry.auto_fit = false;
                            entry.pan_x = orig_x + dx;
                            entry.pan_y = orig_y + dy;
                            cx.notify();
                        }
                    } else {
                        let origin = hover_bounds.get().origin;
                        let sx: f32 = (ev.position.x - origin.x).into();
                        let sy: f32 = (ev.position.y - origin.y).into();
                        let v = this.viewport_mut(tab_id);
                        let gx = (sx - v.pan_x) / v.zoom;
                        let gy = (sy - v.pan_y) / v.zoom;
                        let next_hover =
                            crate::ui::routing::hit_test_edge(&hover_targets, (gx, gy), 8.0 / v.zoom)
                                .map(|idx| hover_targets[idx].0.clone());
                        if v.hovered_edge != next_hover {
                            v.hovered_edge = next_hover;
                            cx.notify();
                        }
                    }
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(move |this, ev: &MouseUpEvent, _, cx| {
                        let was_click =
                            this.dragging_canvas.is_some_and(|(drag_tab, start_pos, _, _)| {
                                drag_tab == tab_id && {
                                    let dx: f32 = (ev.position.x - start_pos.x).into();
                                    let dy: f32 = (ev.position.y - start_pos.y).into();
                                    dx.hypot(dy) < 5.0
                                }
                            });
                        this.dragging_canvas = None;
                        if was_click {
                            let origin = click_bounds.get().origin;
                            let sx: f32 = (ev.position.x - origin.x).into();
                            let sy: f32 = (ev.position.y - origin.y).into();
                            let v = this.viewport_mut(tab_id);
                            let gx = (sx - v.pan_x) / v.zoom;
                            let gy = (sy - v.pan_y) / v.zoom;
                            let hit =
                                crate::ui::routing::hit_test_edge(&hit_targets, (gx, gy), 8.0 / v.zoom);
                            if let Some(idx) = hit {
                                let key = hit_targets[idx].0.clone();
                                if v.selected_edge.as_ref() == Some(&key) {
                                    v.selected_edge = None;
                                } else {
                                    v.selected_edge = Some(key);
                                }
                            } else {
                                v.selected_edge = None;
                            }
                            cx.notify();
                        }
                    }),
                );

            surface = surface.child(
                canvas(
                    move |_, _, _| segments,
                    move |bounds, segments, window, _| {
                        use crate::ui::routing::{UmlLineStyle, UmlMarker};
                        let pos = |x: f32, y: f32| {
                            point(
                                bounds.origin.x + px(pan_x + x * zoom),
                                bounds.origin.y + px(pan_y + y * zoom),
                            )
                        };
                        for (points, style, active, hovered, color) in segments {
                            if points.len() < 2 {
                                continue;
                            }
                            if hovered || active {
                                let mut halo = PathBuilder::stroke(px(if active { 6.0 } else { 5.2 }));
                                halo.move_to(pos(points[0].0, points[0].1));
                                for &(x, y) in &points[1..] {
                                    halo.line_to(pos(x, y));
                                }
                                let mut halo_color = color;
                                halo_color.a = if active { 0.22 } else { 0.18 };
                                if let Ok(shape) = halo.build() {
                                    window.paint_path(shape, halo_color);
                                }
                            }
                            let stroke_w = if active {
                                2.4
                            } else if hovered {
                                2.15
                            } else {
                                1.45
                            };
                            let mut path = PathBuilder::stroke(px(stroke_w));
                            let (x2, y2) = points[points.len() - 1];
                            let (x1, y1) = points[points.len() - 2];
                            let seg_len = (x2 - x1).hypot(y2 - y1).max(1.0);
                            let dx = (x2 - x1) / seg_len;
                            let dy = (y2 - y1) / seg_len;

                            let trim_end: f32 = match style.marker {
                                UmlMarker::HollowTriangle => 10.0,
                                UmlMarker::SolidDiamond | UmlMarker::HollowDiamond => 12.0,
                                UmlMarker::SolidArrow => 7.0,
                                UmlMarker::OpenArrow | UmlMarker::None => 0.0,
                            };

                            match style.line {
                                UmlLineStyle::Dashed | UmlLineStyle::Dotted => {
                                    let (dash, step) = if style.line == UmlLineStyle::Dotted {
                                        (2.2, 6.0)
                                    } else {
                                        (6.0, 10.0)
                                    };
                                    for (i, pair) in points.windows(2).enumerate() {
                                        let ((x, y), (u, v)) = (pair[0], pair[1]);
                                        let length = (u - x).hypot(v - y);
                                        if length <= 0.1 {
                                            continue;
                                        }
                                        let end = if i + 2 == points.len() {
                                            (length - trim_end).max(0.0)
                                        } else {
                                            length
                                        };
                                        let at = |t: f32| {
                                            pos(
                                                x + (u - x) * t / length,
                                                y + (v - y) * t / length,
                                            )
                                        };
                                        let mut t = 0.0;
                                        while t < end {
                                            path.move_to(at(t));
                                            path.line_to(at((t + dash).min(end)));
                                            t += step;
                                        }
                                    }
                                }
                                UmlLineStyle::Solid => {
                                    path.move_to(pos(points[0].0, points[0].1));
                                    for triple in points.windows(3) {
                                        let (x, y) = triple[1];
                                        let toward = |(u, v): (f32, f32)| {
                                            let ratio = (6. / (u - x).hypot(v - y).max(1.0)).min(0.5);
                                            pos(x + (u - x) * ratio, y + (v - y) * ratio)
                                        };
                                        path.line_to(toward(triple[0]));
                                        path.cubic_bezier_to(
                                            toward(triple[2]),
                                            pos(x, y),
                                            pos(x, y),
                                        );
                                    }
                                    let ex = x2 - dx * trim_end.min(seg_len);
                                    let ey = y2 - dy * trim_end.min(seg_len);
                                    path.line_to(pos(ex, ey));
                                }
                            }

                            let tip = pos(x2, y2);
                            match style.marker {
                                UmlMarker::HollowTriangle => {
                                    let left = pos(x2 - dx * 10.0 - dy * 5.0, y2 - dy * 10.0 + dx * 5.0);
                                    let right = pos(x2 - dx * 10.0 + dy * 5.0, y2 - dy * 10.0 - dx * 5.0);
                                    path.move_to(left);
                                    path.line_to(tip);
                                    path.line_to(right);
                                    path.line_to(left);
                                }
                                UmlMarker::HollowDiamond => {
                                    let ml = pos(x2 - dx * 6.0 - dy * 4.5, y2 - dy * 6.0 + dx * 4.5);
                                    let back = pos(x2 - dx * 12.0, y2 - dy * 12.0);
                                    let mr = pos(x2 - dx * 6.0 + dy * 4.5, y2 - dy * 6.0 - dx * 4.5);
                                    path.move_to(tip);
                                    path.line_to(ml);
                                    path.line_to(back);
                                    path.line_to(mr);
                                    path.line_to(tip);
                                }
                                UmlMarker::OpenArrow => {
                                    let left = pos(x2 - dx * 8.5 - dy * 4.2, y2 - dy * 8.5 + dx * 4.2);
                                    let right = pos(x2 - dx * 8.5 + dy * 4.2, y2 - dy * 8.5 - dx * 4.2);
                                    path.move_to(left);
                                    path.line_to(tip);
                                    path.line_to(right);
                                }
                                UmlMarker::SolidArrow | UmlMarker::SolidDiamond | UmlMarker::None => {}
                            }

                            if let Ok(shape) = path.build() {
                                window.paint_path(shape, color);
                            }

                            match style.marker {
                                UmlMarker::SolidArrow => {
                                    let mut fill = PathBuilder::fill();
                                    let left = pos(x2 - dx * 9.0 - dy * 4.2, y2 - dy * 9.0 + dx * 4.2);
                                    let right = pos(x2 - dx * 9.0 + dy * 4.2, y2 - dy * 9.0 - dx * 4.2);
                                    fill.move_to(tip);
                                    fill.line_to(left);
                                    fill.line_to(right);
                                    fill.close();
                                    if let Ok(shape) = fill.build() {
                                        window.paint_path(shape, color);
                                    }
                                }
                                UmlMarker::SolidDiamond => {
                                    let mut fill = PathBuilder::fill();
                                    let ml = pos(x2 - dx * 6.0 - dy * 4.5, y2 - dy * 6.0 + dx * 4.5);
                                    let back = pos(x2 - dx * 12.0, y2 - dy * 12.0);
                                    let mr = pos(x2 - dx * 6.0 + dy * 4.5, y2 - dy * 6.0 - dx * 4.5);
                                    fill.move_to(tip);
                                    fill.line_to(ml);
                                    fill.line_to(back);
                                    fill.line_to(mr);
                                    fill.close();
                                    if let Ok(shape) = fill.build() {
                                        window.paint_path(shape, color);
                                    }
                                }
                                _ => {}
                            }
                        }
                    },
                )
                .absolute()
                .size_full(),
            );
            let (gw, gh) = (diagram.width, diagram.height);
            let center_changed = vp.last_center.as_deref() != center_id;
            if (!vp.initialized || center_changed || vp.auto_fit) && gw > 0. {
                let entity = cx.entity();
                let next_center = center_id.map(str::to_string);
                surface = surface.child(
                    canvas(
                        move |b, window, _| {
                            let width: f32 = b.size.width.into();
                            let height: f32 = b.size.height.into();
                            if width <= 10. || height <= 10. {
                                return;
                            }
                            window.on_next_frame(move |_, cx| {
                                entity.update(cx, |app, cx| {
                                    let vp = app.viewport_mut(tab_id);
                                    let changed = vp.last_center != next_center;
                                    let resized = (width - vp.last_bounds.0).abs() > 2.
                                        || (height - vp.last_bounds.1).abs() > 2.
                                        || (gw - vp.last_content.0).abs() > 2.
                                        || (gh - vp.last_content.1).abs() > 2.;
                                    if !vp.initialized || changed || (vp.auto_fit && resized) {
                                        vp.fit(width, height, gw, gh);
                                        vp.initialized = true;
                                        vp.last_bounds = (width, height);
                                        vp.last_content = (gw, gh);
                                        if changed {
                                            vp.last_center = next_center.clone();
                                            vp.selected_edge = None;
                                            vp.hovered_edge = None;
                                        }
                                        cx.notify();
                                    }
                                })
                            });
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .size_full(),
                );
            }

            // Top-left compact status & active selection pills
            let mut left_info = div()
                .absolute()
                .left(px(12.))
                .top(px(9.))
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(9.))
                .py(px(4.))
                .bg(Theme::bg_popover())
                .border_1()
                .border_color(Theme::border())
                .rounded(px(6.))
                .text_size(px(11.))
                .text_color(Theme::text_muted())
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(format!(
                    "{} 节点 · {} 关系",
                    diagram.nodes.len(),
                    visible_edge_count
                ));
            if let Some(feature) = &vp.feature {
                let label = self
                    .facts
                    .domains
                    .domains
                    .iter()
                    .find(|m| Some(format!("module:{}", m.id).as_str()) == center_id)
                    .and_then(|m| m.chain_ids.iter().find(|r| &r.chain_id == feature))
                    .and_then(|r| r.name.clone())
                    .or_else(|| {
                        self.facts
                            .functional_chains
                            .iter()
                            .find(|f| &f.id == feature)
                            .map(|f| f.label.clone())
                    })
                    .unwrap_or_default();
                left_info = left_info.child(
                    div()
                        .id(("clear-focus", tab_id))
                        .cursor_pointer()
                        .text_color(Theme::accent_blue())
                        .child(format!("{label}  ×"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.viewport_mut(tab_id).feature = None;
                            this.selected_feature = None;
                            cx.notify();
                        })),
                );
            }
            if let Some((from_id, to_id, kind)) = &selected_edge {
                let from_label = rects
                    .get(from_id.as_str())
                    .map(|p| p.node.label.as_str())
                    .unwrap_or(from_id.as_str());
                let to_label = rects
                    .get(to_id.as_str())
                    .map(|p| p.node.label.as_str())
                    .unwrap_or(to_id.as_str());
                let rel_name = crate::ui::routing::uml_edge_style(kind)
                    .legend_label
                    .unwrap_or(kind.as_str());
                left_info = left_info.child(
                    div()
                        .id(("clear-edge", tab_id))
                        .cursor_pointer()
                        .text_color(Theme::accent_blue())
                        .child(format!("{from_label} —[{rel_name}]→ {to_label}  ×"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.canvas_viewports
                                .entry(tab_id)
                                .or_default()
                                .selected_edge = None;
                            cx.notify();
                        })),
                );
            }

            // Top-right unified toolbar: chain depth + mount layer toggles + direction/fit/zoom icons
            let ic = Theme::text_secondary();
            let icon_dir = if vp.vertical {
                // Vertical flow icon: two stacked blocks connected vertically
                div()
                    .relative()
                    .w(px(12.0))
                    .h(px(12.0))
                    .child(
                        div()
                            .absolute()
                            .left(px(2.0))
                            .top(px(0.5))
                            .w(px(8.0))
                            .h(px(3.5))
                            .rounded(px(1.0))
                            .border_1()
                            .border_color(ic),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(5.5))
                            .top(px(4.0))
                            .w(px(1.0))
                            .h(px(4.0))
                            .bg(ic),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(2.0))
                            .top(px(8.0))
                            .w(px(8.0))
                            .h(px(3.5))
                            .rounded(px(1.0))
                            .border_1()
                            .border_color(ic),
                    )
            } else {
                // Horizontal flow icon: two side-by-side blocks connected horizontally
                div()
                    .relative()
                    .w(px(12.0))
                    .h(px(12.0))
                    .child(
                        div()
                            .absolute()
                            .left(px(0.5))
                            .top(px(2.0))
                            .w(px(3.5))
                            .h(px(8.0))
                            .rounded(px(1.0))
                            .border_1()
                            .border_color(ic),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(4.0))
                            .top(px(5.5))
                            .w(px(4.0))
                            .h(px(1.0))
                            .bg(ic),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(8.0))
                            .top(px(2.0))
                            .w(px(3.5))
                            .h(px(8.0))
                            .rounded(px(1.0))
                            .border_1()
                            .border_color(ic),
                    )
            };
            let icon_fit = canvas_icon_fit(if vp.auto_fit {
                Theme::accent_blue()
            } else {
                ic
            });
            let icon_minus = canvas_icon_minus(ic);
            let icon_plus_zoom = canvas_icon_plus(ic);

            let fit_bounds = bounds.clone();
            let zoom_out_bounds = bounds.clone();
            let zoom_in_bounds = bounds.clone();
            let zoom_pct = (vp.zoom * 100.0).round() as i32;
            let cur_mode = vp.filter.mode;
            let show_data = vp.filter.show_data;
            let show_support = vp.filter.show_support;

            let mode_btn = |id: &'static str, label: &'static str, target_mode: CanvasNodeMode| {
                let active = cur_mode == target_mode;
                div()
                    .id((id, tab_id))
                    .px(px(6.0))
                    .py(px(2.0))
                    .rounded(px(4.0))
                    .cursor_pointer()
                    .text_size(px(11.0))
                    .when(active, |d| {
                        d.bg(Theme::bg_selected())
                            .text_color(Theme::accent_blue())
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .when(!active, |d| {
                        d.text_color(Theme::text_secondary())
                            .hover(|s| s.bg(Theme::bg_hover()).text_color(Theme::text_primary()))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.set_workbench_mode(target_mode, tab_id);
                        cx.notify();
                    }))
                    .child(label)
            };

            let right_toolbar = div()
                .absolute()
                .right(px(12.))
                .top(px(9.))
                .flex()
                .items_center()
                .gap(px(4.))
                .px(px(6.))
                .py(px(4.))
                .bg(Theme::bg_popover())
                .border_1()
                .border_color(Theme::border())
                .rounded(px(6.))
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(mode_btn("mode-min", "精简", CanvasNodeMode::Minimal))
                .child(mode_btn("mode-std", "标准", CanvasNodeMode::Standard))
                .child(mode_btn("mode-full", "完整", CanvasNodeMode::Full))
                .child(div().w(px(1.0)).h(px(14.0)).mx(px(2.0)).bg(Theme::border()))
                .child(
                    div()
                        .id(("toggle-data", tab_id))
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .px(px(6.0))
                        .py(px(2.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .text_size(px(11.0))
                        .when(show_data, |d| {
                            d.bg(Theme::layer_tint("data"))
                                .text_color(Theme::layer_color("data"))
                                .font_weight(FontWeight::SEMIBOLD)
                        })
                        .when(!show_data, |d| {
                            d.text_color(Theme::text_muted())
                                .hover(|s| s.bg(Theme::bg_hover()))
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            let next = !this.viewport_for(tab_id).filter.show_data;
                            this.canvas_prefs.show_data = next;
                            save_canvas_prefs(&this.canvas_prefs);
                            let v = this.viewport_mut(tab_id);
                            v.filter.show_data = next;
                            v.initialized = false;
                            cx.notify();
                        }))
                        .child(
                            div()
                                .w(px(6.0))
                                .h(px(6.0))
                                .rounded(px(3.0))
                                .bg(if show_data {
                                    Theme::layer_color("data")
                                } else {
                                    Theme::border_strong()
                                }),
                        )
                        .child("数据体"),
                )
                .child(
                    div()
                        .id(("toggle-support", tab_id))
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .px(px(6.0))
                        .py(px(2.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .text_size(px(11.0))
                        .when(show_support, |d| {
                            d.bg(Theme::layer_tint("support"))
                                .text_color(Theme::layer_color("support"))
                                .font_weight(FontWeight::SEMIBOLD)
                        })
                        .when(!show_support, |d| {
                            d.text_color(Theme::text_muted())
                                .hover(|s| s.bg(Theme::bg_hover()))
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            let next = !this.viewport_for(tab_id).filter.show_support;
                            this.canvas_prefs.show_support = next;
                            save_canvas_prefs(&this.canvas_prefs);
                            let v = this.viewport_mut(tab_id);
                            v.filter.show_support = next;
                            v.initialized = false;
                            cx.notify();
                        }))
                        .child(
                            div()
                                .w(px(6.0))
                                .h(px(6.0))
                                .rounded(px(3.0))
                                .bg(if show_support {
                                    Theme::layer_color("support")
                                } else {
                                    Theme::border_strong()
                                }),
                        )
                        .child("支撑层"),
                )
                .child(div().w(px(1.0)).h(px(14.0)).mx(px(2.0)).bg(Theme::border()))
                .child(
                    div()
                        .id(("direction", tab_id))
                        .w(px(22.0))
                        .h(px(22.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .hover(|d| d.bg(Theme::bg_hover()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            let v = this.viewport_mut(tab_id);
                            v.vertical = !v.vertical;
                            v.initialized = false;
                            cx.notify();
                        }))
                        .child(icon_dir),
                )
                .child(
                    div()
                        .id(("fit", tab_id))
                        .w(px(22.0))
                        .h(px(22.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .when(vp.auto_fit, |d| d.bg(Theme::bg_selected()))
                        .hover(|d| d.bg(Theme::bg_hover()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            let size = fit_bounds.get().size;
                            let v = this.viewport_mut(tab_id);
                            v.auto_fit = !v.auto_fit;
                            if v.auto_fit {
                                let w: f32 = size.width.into();
                                let h: f32 = size.height.into();
                                v.fit(w, h, gw, gh);
                                v.last_bounds = (w, h);
                                v.last_content = (gw, gh);
                            }
                            cx.notify();
                        }))
                        .child(icon_fit),
                )
                .child(div().w(px(1.0)).h(px(14.0)).mx(px(2.0)).bg(Theme::border()))
                .child(
                    div()
                        .id(("zoom-out", tab_id))
                        .w(px(22.0))
                        .h(px(22.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(Theme::bg_hover()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            let size = zoom_out_bounds.get().size;
                            let cx_pt: f32 = f32::from(size.width) * 0.5;
                            let cy_pt: f32 = f32::from(size.height) * 0.5;
                            let e = this.viewport_mut(tab_id);
                            e.auto_fit = false;
                            e.zoom_at(cx_pt, cy_pt, e.zoom * 0.85);
                            cx.notify();
                        }))
                        .child(icon_minus),
                )
                .child(
                    div()
                        .px(px(2.0))
                        .text_size(px(11.0))
                        .text_color(Theme::text_secondary())
                        .child(format!("{zoom_pct}%")),
                )
                .child(
                    div()
                        .id(("zoom-in", tab_id))
                        .w(px(22.0))
                        .h(px(22.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(Theme::bg_hover()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            let size = zoom_in_bounds.get().size;
                            let cx_pt: f32 = f32::from(size.width) * 0.5;
                            let cy_pt: f32 = f32::from(size.height) * 0.5;
                            let e = this.viewport_mut(tab_id);
                            e.auto_fit = false;
                            e.zoom_at(cx_pt, cy_pt, e.zoom * 1.18);
                            cx.notify();
                        }))
                        .child(icon_plus_zoom),
                );
            let positioned = diagram.nodes;
            // UML Class / Interface cards layer
            for item in positioned {
                let n = &item.node;
                let in_feature = focus.is_some_and(|f| f.nodes.contains(&n.id));
                let in_selected_edge = selected_edge
                    .as_ref()
                    .is_some_and(|(from_id, to_id, _)| from_id == &n.id || to_id == &n.id);
                let in_hovered_edge = hovered_edge
                    .as_ref()
                    .is_some_and(|(from_id, to_id, _)| from_id == &n.id || to_id == &n.id);
                let card_dimmed = !in_hovered_edge
                    && ((focus.is_some() && !in_feature)
                        || (selected_edge.is_some() && !in_selected_edge));
                let is_center = in_feature
                    || in_selected_edge
                    || in_hovered_edge
                    || (!is_module
                        && self.inspected.is_none()
                        && view.center.as_ref().is_some_and(|c| c.id == n.id));
                let is_contract = n.is_contract();
                let layer = n.effective_layer();
                let accent = Theme::layer_color(layer);
                let header_bg = Theme::layer_tint(layer);
                let card_border = Theme::layer_border(layer);

                let node_id = n.id.clone();
                let inspected = self
                    .inspected
                    .as_ref()
                    .is_some_and(|id| id.split('#').next() == Some(&n.id));

                let mut card = div()
                    .id(ElementId::Name(SharedString::from(format!(
                        "cnode-{tab_id}-{}",
                        n.id
                    ))))
                    .absolute()
                    .left(px(pan_x + item.x * zoom))
                    .top(px(pan_y + item.y * zoom))
                    .w(px(item.width * zoom))
                    .h(px(item.height * zoom))
                    .when(card_dimmed, |d| d.opacity(0.32))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .rounded(px(6.0))
                    .bg(Theme::bg_card())
                    .when(in_selected_edge || in_feature, |d| d.border_2())
                    .when(!in_selected_edge && !in_feature, |d| d.border_1())
                    .border_color(if in_selected_edge {
                        accent
                    } else if inspected {
                        Theme::accent_amber()
                    } else if is_center {
                        accent
                    } else {
                        card_border
                    })
                    .overflow_hidden()
                    .cursor_pointer()
                    .on_click(
                        cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                            cx.stop_propagation();
                            this.canvas_viewports
                                .entry(tab_id)
                                .or_default()
                                .selected_edge = None;
                            this.inspect_card(&node_id, event.click_count() > 1, window, cx);
                            cx.notify();
                        }),
                    )
                    .child(div().h(px(3.5 * zoom)).w_full().bg(accent))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .px(px(8.0 * zoom))
                            .h(px(if is_contract { 53. * zoom } else { 38. * zoom }))
                            .justify_center()
                            .bg(header_bg)
                            .border_b_1()
                            .border_color(card_border)
                            .when(is_contract, |h| {
                                h.child(
                                    div()
                                        .text_size(px(9.0 * zoom))
                                        .text_color(accent)
                                        .child("«interface»"),
                                )
                            })
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(4.0 * zoom))
                                    .child(
                                        div()
                                            .text_size(px(12.0 * zoom))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .min_w_0()
                                            .truncate()
                                            .text_color(Theme::text_primary())
                                            .child(SharedString::from(n.label.clone())),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(9.0 * zoom))
                                            .text_color(accent)
                                            .child(Theme::layer_label(layer)),
                                    ),
                            ),
                    );

                let (visible_fields, hidden_fields) = partition_node_fields(n, vp.filter.mode);
                if !visible_fields.is_empty() {
                    let mut fbox = div()
                        .flex()
                        .flex_col()
                        .px(px(8.0 * zoom))
                        .py(px(3.0 * zoom));
                    for f in visible_fields {
                        fbox = fbox.child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(6.0 * zoom))
                                .h(px(20.0 * zoom))
                                .px(px(4.0 * zoom))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(4.0 * zoom))
                                        .min_w_0()
                                        .child(
                                            div()
                                                .text_size(px(9.5 * zoom))
                                                .text_color(accent)
                                                .child("•"),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(10.5 * zoom))
                                                .text_color(Theme::text_primary())
                                                .truncate()
                                                .child(f.name.clone()),
                                        ),
                                )
                                .when(!f.ty.is_empty(), |row| {
                                    row.child(
                                        div()
                                            .text_size(px(9.5 * zoom))
                                            .text_color(Theme::text_muted())
                                            .truncate()
                                            .child(f.ty.clone()),
                                    )
                                }),
                        );
                    }
                    if hidden_fields > 0 {
                        fbox = fbox.child(
                            div()
                                .flex()
                                .items_center()
                                .h(px(18.0 * zoom))
                                .px(px(4.0 * zoom))
                                .text_size(px(9.5 * zoom))
                                .text_color(Theme::text_muted())
                                .child(format!("… 另有 {hidden_fields} 个字段")),
                        );
                    }
                    card = card.child(fbox);
                }

                let (core_methods, helper_methods) = partition_node_methods(n, vp.filter.mode);

                if !core_methods.is_empty() || !helper_methods.is_empty() {
                    let mut mbox = div()
                        .flex()
                        .flex_col()
                        .px(px(8.0 * zoom))
                        .py(px(2.0 * zoom));
                    for m in core_methods {
                        let mid = format!("{}#{}", n.id, m.name);
                        let lit =
                            focus.map_or(!is_module && m.active, |f| f.methods.contains(&mid));
                        let picked = self.inspected.as_ref() == Some(&mid);
                        mbox = mbox.child(
                            div()
                                .id(ElementId::Name(SharedString::from(format!(
                                    "cm-{tab_id}-{}-{}",
                                    n.id, m.name
                                ))))
                                .flex()
                                .items_center()
                                .gap(px(4.0 * zoom))
                                .px(px(4.0 * zoom))
                                .h(px(22. * zoom))
                                .rounded(px(3.0 * zoom))
                                .bg(if picked {
                                    gpui::rgba(0xeab30830)
                                } else if lit {
                                    Theme::bg_selected()
                                } else {
                                    Theme::bg_card()
                                })
                                .hover(|s| s.bg(Theme::bg_hover()))
                                .on_click(cx.listener(
                                    move |this, event: &gpui::ClickEvent, window, cx| {
                                        cx.stop_propagation();
                                        this.inspect_card(
                                            &mid,
                                            event.click_count() > 1,
                                            window,
                                            cx,
                                        );
                                        cx.notify();
                                    },
                                ))
                                .child(
                                    div()
                                        .text_size(px(10.0 * zoom))
                                        .text_color(Theme::accent_green())
                                        .child("ƒ"),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.0 * zoom))
                                        .text_color(if lit {
                                            Theme::accent_blue()
                                        } else {
                                            Theme::text_primary()
                                        })
                                        .truncate()
                                        .child(if m.name.contains('(') {
                                            m.name.clone()
                                        } else {
                                            format!("{}()", m.name)
                                        }),
                                ),
                        );
                    }
                    if !helper_methods.is_empty() {
                        mbox = mbox.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(4.0 * zoom))
                                .h(px(18.0 * zoom))
                                .mt(px(2.0 * zoom))
                                .pt(px(2.0 * zoom))
                                .border_t_1()
                                .border_color(Theme::border())
                                .text_size(px(9.0 * zoom))
                                .text_color(Theme::text_muted())
                                .child(format!("内部辅助 · {}", helper_methods.len())),
                        );
                        for m in helper_methods {
                            let mid = format!("{}#{}", n.id, m.name);
                            let lit =
                                focus.map_or(!is_module && m.active, |f| f.methods.contains(&mid));
                            let picked = self.inspected.as_ref() == Some(&mid);
                            mbox = mbox.child(
                                div()
                                    .id(ElementId::Name(SharedString::from(format!(
                                        "ch-{tab_id}-{}-{}",
                                        n.id, m.name
                                    ))))
                                    .flex()
                                    .items_center()
                                    .gap(px(4.0 * zoom))
                                    .pl(px(8.0 * zoom))
                                    .pr(px(4.0 * zoom))
                                    .h(px(20. * zoom))
                                    .rounded(px(3.0 * zoom))
                                    .bg(if picked {
                                        gpui::rgba(0xeab30830)
                                    } else if lit {
                                        Theme::bg_selected()
                                    } else {
                                        Theme::bg_card()
                                    })
                                    .hover(|s| s.bg(Theme::bg_hover()))
                                    .on_click(cx.listener(
                                        move |this, event: &gpui::ClickEvent, window, cx| {
                                            cx.stop_propagation();
                                            this.inspect_card(
                                                &mid,
                                                event.click_count() > 1,
                                                window,
                                                cx,
                                            );
                                            cx.notify();
                                        },
                                    ))
                                    .child(
                                        div()
                                            .text_size(px(10.0 * zoom))
                                            .text_color(Theme::text_muted())
                                            .child("−"),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(10.5 * zoom))
                                            .text_color(if lit {
                                                Theme::accent_blue()
                                            } else {
                                                Theme::text_muted()
                                            })
                                            .truncate()
                                            .child(if m.name.contains('(') {
                                                m.name.clone()
                                            } else {
                                                format!("{}()", m.name)
                                            }),
                                    ),
                            );
                        }
                    }
                    card = card.child(mbox);
                }

                surface = surface.child(card);
            }
            surface = surface.child(left_info).child(right_toolbar);
        } else {
            surface = surface
                .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _, cx| {
                    if let Some((drag_tab, start_pos, orig_x, orig_y)) = this.dragging_canvas {
                        if drag_tab == tab_id {
                            let dx: f32 = (ev.position.x - start_pos.x).into();
                            let dy: f32 = (ev.position.y - start_pos.y).into();
                            let entry = this.viewport_mut(tab_id);
                            entry.auto_fit = false;
                            entry.pan_x = orig_x + dx;
                            entry.pan_y = orig_y + dy;
                            cx.notify();
                        }
                    }
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseUpEvent, _, _cx| {
                        this.dragging_canvas = None;
                    }),
                )
                .child(
                    div()
                        .flex()
                        .size_full()
                        .items_center()
                        .justify_center()
                        .text_size(px(13.0))
                        .text_color(Theme::text_muted())
                        .child(if is_loading {
                            "正在加载关系画布…"
                        } else if !self.connected {
                            "未连接服务端 · 启动或连接本机 codial-server 后即可查看关系画布"
                        } else {
                            "在右侧「工程目录」中选择任意类、接口或方法以展开关系画布"
                        }),
                );
        }

        surface
    }
}
