//! Line-start / slash command picker, 2-level target menus, and Tool Chips.
use crate::ui::components::Icon;
use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ToolChip {
    CodialWorkspace,
    CodialProject { project_id: String, name: String },
    SyncNotes,
    SpecCreate,
    SpecUpdate { spec_id: String, title: String },
    SpecRun { spec_id: String, title: String },
    SpecCheck { spec_id: String, title: String },
    UiDesign {
        snapshot_id: String,
        component_name: String,
        title: String,
        selected_count: usize,
        total_count: usize,
    },
    Native { name: String },
}

impl ToolChip {
    pub(super) fn icon(&self) -> Icon {
        match self {
            Self::CodialWorkspace | Self::CodialProject { .. } | Self::SyncNotes => Icon::Sparkles,
            Self::SpecCreate
            | Self::SpecUpdate { .. }
            | Self::SpecRun { .. }
            | Self::SpecCheck { .. } => Icon::Sparkles,
            Self::UiDesign { .. } => Icon::Design,
            Self::Native { name } => native_cmd_icon(name),
        }
    }

    pub(super) fn label(&self) -> String {
        match self {
            Self::CodialWorkspace => "codial · 工作台".into(),
            Self::CodialProject { name, .. } => format!("codial · {name}"),
            Self::SyncNotes => "sync-docs".into(),
            Self::SpecCreate => "spec-create".into(),
            Self::SpecUpdate { title, .. } => format!("spec-update · {title}"),
            Self::SpecRun { title, .. } => format!("spec-run · {title}"),
            Self::SpecCheck { title, .. } => format!("spec-check · {title}"),
            Self::UiDesign {
                component_name,
                title,
                selected_count,
                total_count,
                ..
            } => format!("ui-design · {component_name} · {title} ({selected_count}/{total_count}项)"),
            Self::Native { name } => name.clone(),
        }
    }

    pub(super) fn is_platform(&self) -> bool {
        !matches!(self, Self::Native { .. })
    }
}

pub(super) fn native_cmd_icon(name: &str) -> Icon {
    match name.to_ascii_lowercase().as_str() {
        "compact" => Icon::Compact,
        "goal" => Icon::Goal,
        "browser" => Icon::Browser,
        "plan" => Icon::Menu,
        "schedule" => Icon::Schedule,
        "teamwork" => Icon::Command,
        "grill-me" => Icon::Chat,
        "btw" => Icon::Edit,
        _ => Icon::Command,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum SlashStage {
    #[default]
    Root,
    CodialTarget,
    SpecUpdateTarget,
    SpecRunTarget,
    SpecCheckTarget,
    UiDesignTarget,
}

#[derive(Clone, Debug)]
pub(super) enum SlashOptionAction {
    EnterStage(SlashStage),
    AttachChip(ToolChip),
}

#[derive(Clone, Debug)]
pub(super) struct SlashOption {
    pub(super) icon: Icon,
    pub(super) name: String,
    pub(super) description: String,
    pub(super) badge: Option<String>,
    pub(super) is_platform: bool,
    pub(super) action: SlashOptionAction,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct SlashCommand {
    pub(super) name: String,
    pub(super) description: String,
    pub(super) input_hint: Option<String>,
}

/// Detects `/<query>` only when `/` starts the current cursor line (ignoring leading spaces),
/// returning `(slash_byte_start, cursor_byte_end, query_after_slash)`.
pub(super) fn slash_line_range(text: &str, cursor: usize) -> Option<(usize, usize, &str)> {
    let cur = text.floor_char_boundary(cursor.min(text.len()));
    let line_start = text[..cur].rfind('\n').map_or(0, |i| i + 1);
    let prefix = &text[line_start..cur];
    let trimmed = prefix.trim_start_matches([' ', '\t']);
    let rest = trimmed.strip_prefix('/')?;
    if rest.contains(char::is_whitespace) {
        return None;
    }
    let slash_pos = cur - trimmed.len();
    Some((slash_pos, cur, rest))
}

#[cfg(test)]
pub(super) fn slash_query(text: &str) -> Option<&str> {
    slash_line_range(text, text.len()).map(|(_, _, q)| q)
}

pub(super) fn filter_slash_commands(commands: &[SlashCommand], query: &str) -> Vec<SlashCommand> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return commands.to_vec();
    }
    let mut prefix_hits = Vec::new();
    let mut name_hits = Vec::new();
    let mut desc_hits = Vec::new();
    for cmd in commands {
        let name_lc = cmd.name.to_ascii_lowercase();
        let desc_lc = cmd.description.to_ascii_lowercase();
        if name_lc.starts_with(&q) {
            prefix_hits.push(cmd.clone());
        } else if name_lc.contains(&q) {
            name_hits.push(cmd.clone());
        } else if desc_lc.contains(&q) {
            desc_hits.push(cmd.clone());
        }
    }
    prefix_hits.extend(name_hits);
    prefix_hits.extend(desc_hits);
    prefix_hits
}

impl CodialApp {
    pub(super) fn slash_menu_options(&self, draft: &str, cursor: usize) -> Option<(SlashStage, String, Vec<SlashOption>, usize)> {
        let line_match = slash_line_range(draft, cursor)
            .filter(|_| self.agent.slash_dismissed_text.as_deref() != Some(draft));
        if !self.agent.slash_menu_open && line_match.is_none() {
            return None;
        }
        let stage = self.agent.slash_stage;
        let query = line_match.map(|(_, _, q)| q).unwrap_or("").to_owned();
        let q_lc = query.trim().to_ascii_lowercase();

        match stage {
            SlashStage::Root => {
                let mut opts = Vec::new();
                let (wb_pending, _) = self.workspace_sync_badge();
                let note_pending = self.note_sync_pending_count();
                let platform = [
                    SlashOption {
                        icon: Icon::Sparkles,
                        name: "codial".into(),
                        description: "按需增量同步工作台或指定工程（L1/L3/L5）".into(),
                        badge: (wb_pending > 0).then(|| format!("{wb_pending}")),
                        is_platform: true,
                        action: SlashOptionAction::EnterStage(SlashStage::CodialTarget),
                    },
                    SlashOption {
                        icon: Icon::Sparkles,
                        name: "sync-docs".into(),
                        description: "按需增量同步三层节点（工作台/工程/业务域）状态文档".into(),
                        badge: (note_pending > 0).then(|| format!("{note_pending}")),
                        is_platform: true,
                        action: SlashOptionAction::AttachChip(ToolChip::SyncNotes),
                    },
                    SlashOption {
                        icon: Icon::Sparkles,
                        name: "spec-create".into(),
                        description: "新建 Spec 需求与开发草稿（按标准 5 节格式）".into(),
                        badge: None,
                        is_platform: true,
                        action: SlashOptionAction::AttachChip(ToolChip::SpecCreate),
                    },
                    SlashOption {
                        icon: Icon::Sparkles,
                        name: "spec-update".into(),
                        description: "选择 Spec 按意见修订需求、开发或选配文档".into(),
                        badge: None,
                        is_platform: true,
                        action: SlashOptionAction::EnterStage(SlashStage::SpecUpdateTarget),
                    },
                    SlashOption {
                        icon: Icon::Sparkles,
                        name: "spec-run".into(),
                        description: "选择 Spec 按开发文档与任务清单执行落地".into(),
                        badge: None,
                        is_platform: true,
                        action: SlashOptionAction::EnterStage(SlashStage::SpecRunTarget),
                    },
                    SlashOption {
                        icon: Icon::Sparkles,
                        name: "spec-check".into(),
                        description: "选择 Spec 执行只读验收核对与差距分析".into(),
                        badge: None,
                        is_platform: true,
                        action: SlashOptionAction::EnterStage(SlashStage::SpecCheckTarget),
                    },
                    SlashOption {
                        icon: Icon::Design,
                        name: "ui-design".into(),
                        description: "选择 UI 设计变更快照（批注/拾取/临时修改）参照修改源码".into(),
                        badge: (!self.ui_design.snapshots.is_empty())
                            .then(|| format!("{}", self.ui_design.snapshots.len())),
                        is_platform: true,
                        action: SlashOptionAction::EnterStage(SlashStage::UiDesignTarget),
                    },
                ];
                for p in platform {
                    if q_lc.is_empty()
                        || p.name.to_ascii_lowercase().contains(&q_lc)
                        || p.description.to_ascii_lowercase().contains(&q_lc)
                    {
                        opts.push(p);
                    }
                }
                let native_all = self.agent.available_commands();
                let native_filtered = filter_slash_commands(&native_all, &query);
                for cmd in native_filtered {
                    opts.push(SlashOption {
                        icon: native_cmd_icon(&cmd.name),
                        name: cmd.name.clone(),
                        description: if !cmd.description.is_empty() {
                            cmd.description
                        } else {
                            cmd.input_hint.unwrap_or_default()
                        },
                        badge: None,
                        is_platform: false,
                        action: SlashOptionAction::AttachChip(ToolChip::Native { name: cmd.name }),
                    });
                }
                let total = 7 + native_all.len();
                Some((stage, query, opts, total))
            }
            SlashStage::CodialTarget => {
                let mut opts = Vec::new();
                let (wb_pending, _) = self.workspace_sync_badge();
                opts.push(SlashOption {
                    icon: Icon::Design,
                    name: "全部工作台".into(),
                    description: "自底向上按需同步全部工程与跨工程业务域".into(),
                    badge: Some(if wb_pending > 0 {
                        format!("{wb_pending} 待同步")
                    } else {
                        "已同步".into()
                    }),
                    is_platform: true,
                    action: SlashOptionAction::AttachChip(ToolChip::CodialWorkspace),
                });
                for proj in &self.tree {
                    let (p_pending, _) = self.project_sync_badge(&proj.project_id);
                    opts.push(SlashOption {
                        icon: Icon::Package,
                        name: proj.project_name.clone(),
                        description: format!("同步工程 {} 的 L1 基础分类与 L3 业务模块", proj.project_id),
                        badge: Some(if p_pending > 0 {
                            format!("{p_pending} 待同步")
                        } else {
                            "已同步".into()
                        }),
                        is_platform: true,
                        action: SlashOptionAction::AttachChip(ToolChip::CodialProject {
                            project_id: proj.project_id.clone(),
                            name: proj.project_name.clone(),
                        }),
                    });
                }
                let total = opts.len();
                Some((stage, query, opts, total))
            }
            SlashStage::SpecUpdateTarget
            | SlashStage::SpecRunTarget
            | SlashStage::SpecCheckTarget => {
                let mut opts = Vec::new();
                for entry in self.specs.entries() {
                    let sid = entry["id"].as_str().unwrap_or_default().to_owned();
                    if sid.is_empty() {
                        continue;
                    }
                    let raw_stage = entry["stage"].as_str().unwrap_or_default();
                    let visible = match stage {
                        SlashStage::SpecUpdateTarget | SlashStage::SpecRunTarget => {
                            matches!(raw_stage, "draft" | "running")
                        }
                        SlashStage::SpecCheckTarget => {
                            matches!(raw_stage, "running" | "done")
                        }
                        _ => true,
                    };
                    if !visible {
                        continue;
                    }
                    let title = entry["title"]
                        .as_str()
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or(&sid)
                        .to_owned();
                    let done_cnt = entry["done"].as_u64().unwrap_or(0);
                    let total_tasks = entry["totalTasks"].as_u64().unwrap_or(0);
                    let st = if raw_stage == "running" && total_tasks > 0 {
                        format!("执行中 {done_cnt}/{total_tasks}")
                    } else if raw_stage == "running" && done_cnt > 0 {
                        format!("执行中 · 已完成 {done_cnt}")
                    } else {
                        specs::stage(entry).to_owned()
                    };
                    let (icon, chip) = match stage {
                        SlashStage::SpecUpdateTarget => (
                            Icon::Edit,
                            ToolChip::SpecUpdate {
                                spec_id: sid.clone(),
                                title: title.clone(),
                            },
                        ),
                        SlashStage::SpecRunTarget => (
                            Icon::Play,
                            ToolChip::SpecRun {
                                spec_id: sid.clone(),
                                title: title.clone(),
                            },
                        ),
                        _ => (
                            Icon::Check,
                            ToolChip::SpecCheck {
                                spec_id: sid.clone(),
                                title: title.clone(),
                            },
                        ),
                    };
                    opts.push(SlashOption {
                        icon,
                        name: title,
                        description: sid,
                        badge: Some(st),
                        is_platform: true,
                        action: SlashOptionAction::AttachChip(chip),
                    });
                }
                let total = opts.len();
                Some((stage, query, opts, total))
            }
            SlashStage::UiDesignTarget => {
                let mut opts = Vec::new();
                for snap in &self.ui_design.snapshots {
                    let selected_count = snap.items.iter().filter(|it| it.selected).count();
                    let total_count = snap.items.len();
                    let status_badge = match snap.status.as_str() {
                        "applied" => format!("{selected_count}/{total_count} · 已应用"),
                        "submitted" => format!("{selected_count}/{total_count} · 已提交"),
                        _ => format!("{selected_count}/{total_count} · 草稿"),
                    };
                    opts.push(SlashOption {
                        icon: Icon::Design,
                        name: format!("{} · {}", snap.component_name, snap.title),
                        description: format!("{} ({})", snap.file, snap.viewport),
                        badge: Some(status_badge),
                        is_platform: true,
                        action: SlashOptionAction::AttachChip(ToolChip::UiDesign {
                            snapshot_id: snap.id.clone(),
                            component_name: snap.component_name.clone(),
                            title: snap.title.clone(),
                            selected_count,
                            total_count,
                        }),
                    });
                }
                let total = opts.len();
                Some((stage, query, opts, total))
            }
        }
    }

    pub(super) fn apply_slash_option(
        &mut self,
        opt: &SlashOption,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        match &opt.action {
            SlashOptionAction::EnterStage(next_stage) => {
                self.agent.slash_menu_open = true;
                self.agent.slash_stage = *next_stage;
                self.agent.slash_index = 0;
                if matches!(
                    next_stage,
                    SlashStage::SpecUpdateTarget
                        | SlashStage::SpecRunTarget
                        | SlashStage::SpecCheckTarget
                ) && self.specs.entries().is_empty()
                {
                    self.spec_request("index", String::new(), Value::Null);
                }
                if *next_stage == SlashStage::UiDesignTarget {
                    self.refresh_ui_snapshots();
                }
                return;
            }
            SlashOptionAction::AttachChip(chip) => {
                // Remove the line-start `/<query>` trigger from composer, keeping surrounding text intact.
                let (draft, cursor) = {
                    let c = self.composer.read(cx);
                    (c.text.clone(), c.cursor)
                };
                if let Some((start, end, _)) = slash_line_range(&draft, cursor) {
                    let mut next = String::with_capacity(draft.len() - (end - start));
                    next.push_str(&draft[..start]);
                    next.push_str(&draft[end..]);
                    self.composer.update(cx, |c, cx| {
                        c.replace_with_undo(next, cx);
                        if let Some(w) = window {
                            c.focus(w, cx);
                        }
                    });
                } else if let Some(w) = window {
                    self.composer.update(cx, |c, cx| c.focus(w, cx));
                }

                if chip.is_platform() {
                    self.agent.active_tools.retain(|t| !t.is_platform());
                    self.agent.active_tools.insert(0, chip.clone());
                } else if !self.agent.active_tools.contains(chip) {
                    self.agent.active_tools.push(chip.clone());
                }
                self.agent.slash_menu_open = false;
                self.agent.slash_stage = SlashStage::Root;
                self.agent.slash_index = 0;
                self.agent.slash_dismissed_text = None;
            }
        }
    }

    pub(in crate::ui::app) fn trigger_sync_notes(&mut self) {
        self.init_agent();
        self.dispatch_turn(QueuedTurn {
            display: "✦ sync-docs".into(),
            content: "✦ sync-docs".into(),
            action: Some("sync_notes".into()),
            action_project_id: None,
            action_spec_id: None,
        });
    }

    pub(super) fn build_turn_from_chips(&self, text: String, chips: &[ToolChip]) -> Option<QueuedTurn> {
        let trimmed = text.trim().to_owned();
        if chips.is_empty() {
            return (!trimmed.is_empty()).then(|| QueuedTurn::plain(trimmed));
        }
        // Platform tool chip takes priority
        if let Some(platform) = chips.iter().find(|c| c.is_platform()) {
            // Keep legacy message content stable for stored and queued turns.
            let marker = if matches!(platform, ToolChip::UiDesign { .. }) { "◈" } else { "✦" };
            let header = format!("{marker} {}", platform.label());
            let display = if trimmed.is_empty() {
                header.clone()
            } else {
                format!("{header}\n{trimmed}")
            };
            let content = if trimmed.is_empty() {
                header
            } else {
                trimmed.clone()
            };
            return match platform {
                ToolChip::CodialWorkspace => Some(QueuedTurn {
                    display,
                    content,
                    action: Some("sync_workspace".into()),
                    action_project_id: None,
                    action_spec_id: None,
                }),
                ToolChip::CodialProject { project_id, .. } => Some(QueuedTurn {
                    display,
                    content,
                    action: Some("sync_project".into()),
                    action_project_id: Some(project_id.clone()),
                    action_spec_id: None,
                }),
                ToolChip::SyncNotes => Some(QueuedTurn {
                    display,
                    content,
                    action: Some("sync_notes".into()),
                    action_project_id: None,
                    action_spec_id: None,
                }),
                ToolChip::SpecCreate => {
                    if trimmed.is_empty() {
                        return None;
                    }
                    Some(QueuedTurn {
                        display,
                        content: trimmed,
                        action: Some("spec_create".into()),
                        action_project_id: None,
                        action_spec_id: None,
                    })
                }
                ToolChip::SpecUpdate { spec_id, .. } => {
                    if trimmed.is_empty() {
                        return None;
                    }
                    Some(QueuedTurn {
                        display,
                        content: trimmed,
                        action: Some("spec_update".into()),
                        action_project_id: None,
                        action_spec_id: Some(spec_id.clone()),
                    })
                }
                ToolChip::SpecRun { spec_id, .. } => Some(QueuedTurn {
                    display,
                    content,
                    action: Some("spec_run".into()),
                    action_project_id: None,
                    action_spec_id: Some(spec_id.clone()),
                }),
                ToolChip::SpecCheck { spec_id, .. } => Some(QueuedTurn {
                    display,
                    content,
                    action: Some("spec_check".into()),
                    action_project_id: None,
                    action_spec_id: Some(spec_id.clone()),
                }),
                ToolChip::UiDesign { snapshot_id, .. } => {
                    let compiled = self.compile_ui_snapshot_prompt(snapshot_id, &trimmed);
                    Some(QueuedTurn {
                        display,
                        content: compiled,
                        action: None,
                        action_project_id: None,
                        action_spec_id: None,
                    })
                }
                ToolChip::Native { .. } => None,
            };
        }

        // Native ACP command chips (e.g. [compact] or [goal, browser] + user text)
        let native_cmds: Vec<&str> = chips
            .iter()
            .filter_map(|c| match c {
                ToolChip::Native { name } => Some(name.as_str()),
                _ => None,
            })
            .collect();
        if native_cmds.is_empty() {
            return (!trimmed.is_empty()).then(|| QueuedTurn::plain(trimmed));
        }
        let wire_prefix = native_cmds
            .iter()
            .map(|n| format!("/{n}"))
            .collect::<Vec<_>>()
            .join(" ");
        let display_prefix = chips
            .iter()
            .map(|c| c.label())
            .collect::<Vec<_>>()
            .join("  ");
        let content = if trimmed.is_empty() {
            wire_prefix
        } else {
            format!("{wire_prefix} {trimmed}")
        };
        let display = if trimmed.is_empty() {
            display_prefix
        } else {
            format!("{display_prefix}\n{trimmed}")
        };
        Some(QueuedTurn {
            display,
            content,
            action: None,
            action_project_id: None,
            action_spec_id: None,
        })
    }
}
