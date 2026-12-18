use super::*;
use gpui::Entity;

#[derive(Default, Copy, Clone, PartialEq, Eq)]
enum Section {
    #[default]
    Acp,
    Mcp,
    Skills,
    Tools,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Form {
    Network,
    Agent,
    Server,
    Skill,
}
#[derive(Default)]
pub(super) struct Settings {
    section: Section,
    pub(super) caps: Value,
    pub(super) discovery: Value,
    pub(super) tools: Value,
    probe: String,
    filter: usize,
    search: Option<Entity<Composer>>,
    form: Option<Form>,
    draft: Value,
    inputs: HashMap<&'static str, Entity<Composer>>,
    confirm: Option<(String, String, String)>,
    export: bool,
    locked: bool,
    launch: usize,
}
impl Settings {
    pub(super) fn show_registry(&mut self) {
        if self.form.is_none() {
            self.section = Section::Acp;
            self.confirm = None;
        }
    }
    pub(super) fn show_tools(&mut self) {
        if self.form.is_none() {
            self.section = Section::Tools;
            self.confirm = None;
        }
    }
    pub(super) fn load(&mut self, v: &Value) {
        self.discovery = v["discover"].clone();
        if self.form.is_none() {
            self.caps = v["capabilities"].clone();
        }
    }
    pub(super) fn close(&mut self) {
        self.inputs.clear();
        self.draft = Value::Null;
        self.form = None;
        self.confirm = None;
    }
    pub(super) fn skills<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a Value> {
        rows(&self.caps, "skills").iter().filter(move |m| {
            m["enabled"] == true
                && (rows(m, "agents").is_empty() || rows(m, "agents").iter().any(|a| a == id))
        })
    }
}
fn card() -> gpui::Div {
    column()
        .p(px(11.))
        .rounded(px(9.))
        .bg(Theme::bg_card())
        .border_1()
        .border_color(Theme::border())
        .flex_none()
}
fn heading(label: impl Into<SharedString>) -> gpui::Div {
    div()
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(14.))
        .child(label.into())
}
fn export_config(root: Option<&str>, name: &str, launch: usize) -> String {
    let mut key = "codial".to_owned();
    let cmd = ["npx", "npx.cmd", "codial"][launch];
    let mut args = if launch == 2 {
        vec!["mcp".to_string()]
    } else {
        vec!["-y".into(), "@dustporridge/codial".into(), "mcp".into()]
    };
    if let Some(root) = root {
        let slug = name
            .to_ascii_lowercase()
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-')
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("-");
        let slug = slug.trim_matches('-');
        if !slug.is_empty() {
            key.push('-');
            key.push_str(slug);
        }
        args.extend(["--root".into(), root.replace('\\', "/")]);
    }
    serde_json::to_string_pretty(&json!({"mcpServers":{(key):{"command":cmd,"args":args}}}))
        .unwrap()
        + "\n"
}
impl CodialApp {
    pub(in crate::ui::app) fn open_settings(&mut self, cx: &mut Context<Self>) {
        self.layout.show_settings();
        if self.agent.settings.search.is_none() {
            let input = cx.new(|cx| Composer::field(String::new(), "搜索 Agent…", 38., cx));
            cx.observe(&input, |_, _, cx| cx.notify()).detach();
            self.agent.settings.search = Some(input);
        }
        if !self.agent.busy && self.connected && self.agent.settings.form.is_none() {
            self.agent_request(Request::Agents, "GET", "agents".into(), Value::Null);
        }
    }
    pub(in crate::ui::app) fn render_settings(&self, cx: &mut Context<Self>) -> gpui::Div {
        let a = &self.agent;
        let st = &a.settings;
        let readonly =
            self.health.as_ref().is_none_or(|h| h.read_only) || a.busy || !self.connected;
        let mut tabs = line()
            .p(px(9.))
            .border_b_1()
            .border_color(Theme::border())
            .bg(Theme::bg_panel());
        for (title, section) in [
            ("✦ ACP 接入", Section::Acp),
            ("MCP", Section::Mcp),
            ("Skills", Section::Skills),
            ("工具与权限", Section::Tools),
        ] {
            tabs = tabs.child(button(
                title,
                title,
                st.section == section,
                cx,
                move |s, _| {
                    if !s.agent.loading && s.agent.settings.section != section {
                        if s.agent.settings.form.is_some() {
                            s.agent.notice = "请先保存或取消当前编辑".into();
                            return;
                        }
                        s.agent.settings.confirm = None;
                        s.agent.settings.section = section;
                        s.agent.notice.clear();
                    }
                },
            ));
        }
        let mut body = column().p(px(11.)).gap(px(10.));
        if !self.connected {
            body = body.child(
                card()
                    .child(heading("未连接服务端"))
                    .child(caption("请启动本机服务端后加载设置。"))
                    .child(button("retry", "重新连接", false, cx, |s, _| {
                        s.trigger_refresh()
                    })),
            );
        } else if readonly {
            body = body.child(caption(if a.busy {
                "对话进行中，结束后可编辑设置"
            } else {
                "只读服务 · 仅可查看设置"
            }));
        }
        if !a.notice.is_empty() {
            body = body.child(
                div()
                    .text_size(px(12.))
                    .text_color(Theme::accent_amber())
                    .child(a.notice.clone()),
            );
        }
        if let Some((action, id, detail)) = &st.confirm {
            let (action, id, detail) = (action.clone(), id.clone(), detail.clone());
            let label = match action.as_str() {
                "logout" => "登出此 Agent（保留本机 CLI 登录）",
                "uninstall" => "卸载托管版本",
                "turbo" => "全自动将放行所有工具调用，包括写入和命令执行",
                "remove" => "移除 Agent 配置",
                _ => "删除配置",
            };
            body=body.child(card().child(format!("{label} · {id} {detail}")).child(line()
                .child(button("no","取消",false,cx,|s,_|s.agent.settings.confirm=None))
                .when(!readonly,|d|d.child(button("yes","确认",true,cx,move|s,_|{
                    if s.agent.loading{return;}
                    s.agent.settings.confirm=None;
                    match action.as_str(){
                        "logout"=>s.agent_request(Request::Save,"POST",endpoint("agents",&id,"/logout"),json!({"clearHostCli":false})),
                        "remove"=>s.agent_request(Request::Save,"DELETE",endpoint("agents",&id,""),Value::Null),
                        "uninstall"=>s.start_task(id.clone(),json!({"action":"uninstall-version","uninstallVersion":detail})),
                        "turbo"=>s.change_mode("turbo"),
                        _=>s.save_entry(&action,&id,None)
                    }
                })))));
        }
        if st.form.is_some() {
            body = body.child(self.edit_form(readonly, cx));
        } else if st.section == Section::Acp {
            body = body
                .child(self.task_status(cx))
                .child(self.registry(readonly, cx));
        } else {
            body = body.child(self.capabilities(readonly, cx));
        }
        column()
            .gap_0()
            .size_full()
            .bg(Theme::bg_panel_header())
            .text_size(px(13.))
            .child(tabs)
            .child(
                div()
                    .id((
                        "settings-scroll",
                        st.section as usize
                            + if st.form.is_some() {
                                10
                            } else if st.confirm.is_some() {
                                20
                            } else if !a.task.is_null() {
                                30
                            } else {
                                0
                            },
                    ))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(body),
            )
    }
    fn registry(&self, ro: bool, cx: &mut Context<Self>) -> gpui::Div {
        let a = &self.agent;
        let st = &a.settings;
        let mut body = column().gap(px(10.));
        let mut query = String::new();
        if let Some(input) = &st.search {
            query = input.read(cx).text.trim().to_lowercase();
            body = body.child(input.clone());
        }
        let mut ids = vec![];
        for item in rows(&a.catalog, "agents")
            .iter()
            .chain(rows(&st.discovery, "discovered"))
            .chain(rows(&a.catalog, "presets"))
        {
            let id = field(item, "id");
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        let mut entries = vec![];
        for id in ids {
            let get = |data: &[Value]| {
                data.iter()
                    .find(|v| v["id"] == id)
                    .cloned()
                    .unwrap_or_default()
            };
            let cfg = get(rows(&a.catalog, "agents"));
            let info = get(rows(&st.discovery, "discovered"));
            let preset = get(rows(&a.catalog, "presets"));
            let name = [&cfg, &info, &preset]
                .iter()
                .find_map(|v| v["name"].as_str())
                .unwrap_or(id)
                .to_owned();
            let installed = !cfg.is_null() || info["status"] == "ready";
            if format!("{name} {id} {}", field(&info, "description"))
                .to_lowercase()
                .contains(&query)
            {
                entries.push((id.to_owned(), name, installed, cfg, info, preset));
            }
        }
        let total = entries.len();
        let count = entries.iter().filter(|e| e.2).count();
        let mut filters = line();
        for (i, (title, n)) in [
            ("全部", total),
            ("已安装", count),
            ("未安装", total - count),
        ]
        .into_iter()
        .enumerate()
        {
            filters = filters.child(button(
                title,
                format!("{title} {n}"),
                st.filter == i,
                cx,
                move |s, _| s.agent.settings.filter = i,
            ));
        }
        let mut actions = line().child(button("refresh", "↻ 重新探测", false, cx, |s, _| {
            s.agent_request(Request::Agents, "GET", "agents".into(), Value::Null)
        }));
        if !ro {
            actions = actions
                .child(button("updates", "检查更新", false, cx, |s, _| {
                    s.agent_request(
                        Request::Discover,
                        "POST",
                        "updates".into(),
                        json!({"force":true}),
                    )
                }))
                .child(button("network", "网络", false, cx, |s, cx| {
                    s.edit(Form::Network, s.agent.catalog.clone(), cx)
                }))
                .child(button("custom", "＋ 自定义", false, cx, |s, cx| {
                    s.edit(Form::Agent, json!({"enabled":true,"args":[]}), cx)
                }));
        }
        body = body.child(filters).child(actions);
        if let Some(err) = st.discovery["error"].as_str() {
            body = body.child(caption(err.to_owned()));
        }
        let mut shown = 0;
        for (id, name, installed, cfg, info, preset) in entries {
            if (st.filter == 1 && !installed) || (st.filter == 2 && installed) {
                continue;
            }
            shown += 1;
            let mut head = line().child(heading(name));
            if a.catalog["defaultAgentId"] == id {
                head = head.child(div().text_color(Theme::accent_blue()).child("默认"));
            }
            let ver = info["activeVersion"]
                .as_str()
                .unwrap_or(field(&info, "version"));
            if !ver.is_empty() {
                head = head.child(caption(format!("v{}", ver.trim_start_matches('v'))));
            }
            let label = if cfg["enabled"] == false {
                "已停用"
            } else if info["authWarning"].is_string() {
                "需重新登录"
            } else if !cfg["lastVerified"].is_null()
                || (a.task["agentId"] == id && a.task["result"]["ok"] == true)
            {
                "已登录"
            } else if !cfg.is_null() {
                "已配置"
            } else if installed {
                "本机已有"
            } else {
                "未安装"
            };
            head = head.child(
                div()
                    .text_size(px(11.))
                    .text_color(if installed {
                        Theme::accent_green()
                    } else {
                        Theme::text_muted()
                    })
                    .child(label),
            );
            let desc = info["description"]
                .as_str()
                .or(cfg["command"].as_str())
                .unwrap_or(field(&preset, "command"));
            let mut row = card().child(head).child(caption(desc.to_owned()));
            if let Some(w) = info["authWarning"].as_str() {
                row = row.child(caption(w.to_owned()));
            }
            let mut buttons = line();
            if !cfg.is_null() && cfg["enabled"] != false && !a.busy {
                let key = id.clone();
                buttons = buttons.child(button(
                    format!("use-{id}"),
                    if a.agent == id {
                        "进入对话"
                    } else {
                        "使用"
                    },
                    a.agent == id,
                    cx,
                    move |s, _| {
                        if !s.agent.loading {
                            if s.agent.agent != key {
                                s.agent.reset_chat();
                                s.agent.agent = key.clone();
                            }
                            s.layout.show_agent();
                            s.init_agent();
                        }
                    },
                ));
            }
            if !ro && !a.task_running() {
                for (action, label, visible) in [
                    (
                        "install",
                        if installed { "更新" } else { "↓ 下载" },
                        !preset.is_null() && (!installed || info["upgradeAvailable"] == true),
                    ),
                    (
                        "verify",
                        "一键登录",
                        installed && label != "已登录" && info["reusableAuthDetected"] == true,
                    ),
                    (
                        "list-auth-methods",
                        "直接登录",
                        installed && label != "已登录",
                    ),
                ] {
                    if visible {
                        let key = id.clone();
                        buttons = buttons.child(button(
                            format!("{action}-{id}"),
                            label,
                            action == "install",
                            cx,
                            move |s, _| s.start_task(key.clone(), json!({"action":action})),
                        ));
                    }
                }
                if !cfg.is_null() {
                    let key = id.clone();
                    buttons = buttons.child(button(
                        format!("test-{id}"),
                        "测试",
                        false,
                        cx,
                        move |s, _| {
                            s.agent_request(
                                Request::Test,
                                "POST",
                                endpoint("agents", &key, "/test"),
                                Value::Null,
                            )
                        },
                    ));
                    if cfg["enabled"] != false && a.catalog["defaultAgentId"] != id {
                        let key = id.clone();
                        buttons = buttons.child(button(
                            format!("default-{id}"),
                            "设为默认",
                            false,
                            cx,
                            move |s, _| {
                                s.agent_request(
                                    Request::Save,
                                    "POST",
                                    endpoint("agents", &key, "/default"),
                                    Value::Null,
                                )
                            },
                        ));
                    }
                    let data = cfg.clone();
                    buttons = buttons.child(button(
                        format!("edit-{id}"),
                        "编辑",
                        false,
                        cx,
                        move |s, cx| s.edit(Form::Agent, data.clone(), cx),
                    ));
                    let key = id.clone();
                    let action = if preset.is_null() { "remove" } else { "logout" };
                    buttons = buttons.child(button(
                        format!("logout-{id}"),
                        if action == "remove" {
                            "移除"
                        } else {
                            "登出"
                        },
                        false,
                        cx,
                        move |s, _| {
                            s.agent.settings.confirm =
                                Some((action.into(), key.clone(), String::new()))
                        },
                    ));
                }
                for version in rows(&info, "installedVersions")
                    .iter()
                    .filter_map(Value::as_str)
                {
                    let key = id.clone();
                    let v = version.to_owned();
                    if info["activeVersion"] != version {
                        let v = v.clone();
                        let key = key.clone();
                        buttons = buttons.child(button(
                            format!("switch-{id}-{v}"),
                            format!("切换 {v}"),
                            false,
                            cx,
                            move |s, _| {
                                s.start_task(
                                    key.clone(),
                                    json!({"action":"switch-version","targetVersion":v}),
                                )
                            },
                        ));
                    }
                    buttons = buttons.child(button(
                        format!("uninstall-{id}-{v}"),
                        format!("卸载 {v}"),
                        false,
                        cx,
                        move |s, _| {
                            s.agent.settings.confirm =
                                Some(("uninstall".into(), key.clone(), v.clone()))
                        },
                    ));
                }
            }
            body = body.child(row.child(buttons));
        }
        if shown == 0 && !a.loading && self.connected {
            body = body.child(caption("没有符合条件的 Agent"));
        }
        body
    }

    fn capabilities(&self, ro: bool, cx: &mut Context<Self>) -> gpui::Div {
        let a = &self.agent;
        let st = &a.settings;
        let skill = st.section == Section::Skills;
        let tools = st.section == Section::Tools;
        let key = if skill { "skills" } else { "servers" };
        let mut head = line().justify_between().child(heading(if skill {
            "公共 Skills"
        } else if tools {
            "工具与权限"
        } else {
            "公共 MCP"
        }));
        if !tools && !ro && st.caps["revision"].is_number() {
            head = head.child(button(
                "add",
                if skill {
                    "＋ 新建技能"
                } else {
                    "＋ 添加服务"
                },
                false,
                cx,
                move |s, cx| {
                    s.edit(
                        if skill { Form::Skill } else { Form::Server },
                        json!({"enabled":true,"agents":[],"transport":"stdio"}),
                        cx,
                    )
                },
            ));
        }
        let mut d = column().child(head).child(caption(if skill {
            "导入 SKILL.md 或编写说明。对话中选择后随消息发送，不自动运行脚本。"
        } else if tools {
            "内置 Codial MCP 随会话加载。测试只查询工具列表，直接注入的 MCP 由 Agent 管理执行权限。"
        } else {
            "全局配置，在新会话生效。测试和注入会启动本机程序或连接远端，请只添加可信服务。"
        }));
        if let Some(err) = st.caps["error"].as_str() {
            d = d.child(caption(err.to_owned()));
        }
        if tools {
            let current = a.session["permissionMode"]
                .as_str()
                .or(a.catalog["permissionMode"].as_str())
                .unwrap_or("auto");
            let mut modes = line();
            for (id, label) in [
                ("review", "审慎确认"),
                ("auto", "智能自动"),
                ("turbo", "全自动"),
            ] {
                modes = modes.child(button(id, label, current == id, cx, move |s, _| {
                    if ro {
                        return;
                    }
                    if id == "turbo" {
                        s.agent.settings.confirm = Some(("turbo".into(), "".into(), "".into()));
                    } else {
                        s.change_mode(id);
                    }
                }));
            }
            d = d.child(
                card()
                    .child(heading(if a.sid().is_some() {
                        "当前会话权限"
                    } else {
                        "新会话默认权限"
                    }))
                    .child(modes)
                    .child(caption(match current {
                        "review" => "敏感或受限操作前询问",
                        "turbo" => "所有操作均自动放行",
                        _ => "只读查询自动放行，写入或执行命令前询问",
                    })),
            );
        }
        if rows(&st.caps, key).is_empty() {
            d = d.child(caption(if skill {
                "暂无公共技能"
            } else {
                "暂无公共 MCP 服务"
            }));
        }
        for item in rows(&st.caps, key) {
            let name = field(item, "name").to_owned();
            let enabled = item["enabled"] == true;
            let ids = rows(item, "agents")
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(" · ");
            let mut row = card()
                .child(heading(format!(
                    "{} · {}",
                    name,
                    if enabled { "已启用" } else { "已停用" }
                )))
                .child(caption(if ids.is_empty() {
                    "全部 Agent".into()
                } else {
                    ids
                }));
            let mut actions = line();
            if !ro {
                if !skill {
                    let n = name.clone();
                    actions = actions.child(button(
                        format!("probe-{n}"),
                        "测试工具",
                        false,
                        cx,
                        move |s, _| {
                            if s.agent.loading {
                                return;
                            }
                            s.agent.settings.probe = n.clone();
                            s.agent.settings.tools = Value::Null;
                            s.agent_request(
                                Request::Probe,
                                "POST",
                                endpoint("mcp", &n, "/test"),
                                json!({}),
                            );
                        },
                    ));
                }
                if !tools {
                    let data = item.clone();
                    let n = name.clone();
                    let mut toggle = item.clone();
                    toggle["enabled"] = json!(!enabled);
                    actions = actions
                        .child(button(
                            format!("edit-{n}"),
                            "编辑",
                            false,
                            cx,
                            move |s, cx| {
                                s.edit(
                                    if skill { Form::Skill } else { Form::Server },
                                    data.clone(),
                                    cx,
                                )
                            },
                        ))
                        .child(button(
                            format!("toggle-{n}"),
                            if enabled { "停用" } else { "启用" },
                            false,
                            cx,
                            move |s, _| s.save_entry(key, &n, Some(toggle.clone())),
                        ));
                    let n = name.clone();
                    actions = actions.child(button(
                        format!("del-{n}"),
                        "删除",
                        false,
                        cx,
                        move |s, _| {
                            s.agent.settings.confirm = Some((key.into(), n.clone(), String::new()))
                        },
                    ));
                }
            }
            row = row.child(actions);
            if st.probe == name && st.tools["tools"].is_array() {
                let list = rows(&st.tools, "tools");
                row = row.child(caption(format!(
                    "已发现 {} 个工具 · {}",
                    list.len(),
                    list.iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(" · ")
                )));
            }
            d = d.child(row);
        }
        if !tools && !skill {
            d = d.child(button(
                "export",
                "外部客户端接入 Codial MCP ▾",
                st.export,
                cx,
                |s, _| s.agent.settings.export ^= true,
            ));
            if st.export {
                let root = self
                    .workspace
                    .as_ref()
                    .map(|ws| ws.root.as_str())
                    .filter(|_| st.locked);
                let data = export_config(root, &self.current_workspace_name(), st.launch);
                let mut modes = line();
                for (i, label) in ["npx", "npx.cmd (Win)", "codial"].into_iter().enumerate() {
                    modes = modes.child(button(label, label, st.launch == i, cx, move |s, _| {
                        s.agent.settings.launch = i
                    }));
                }
                d = d.child(
                    card()
                        .child(
                            line()
                                .child(button("global", "全局通用", !st.locked, cx, |s, _| {
                                    s.agent.settings.locked = false
                                }))
                                .when(self.workspace.is_some(), |d| {
                                    d.child(button(
                                        "lock",
                                        "锁定当前工作区",
                                        st.locked,
                                        cx,
                                        |s, _| s.agent.settings.locked = true,
                                    ))
                                }),
                        )
                        .child(modes)
                        .child(div().text_size(px(12.)).child(data.clone()))
                        .child(button(
                            "copy",
                            "一键复制 MCP 配置",
                            true,
                            cx,
                            move |s, cx| {
                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                    data.clone(),
                                ));
                                s.agent.notice = "已复制".into();
                            },
                        )),
                );
            }
        }
        d
    }
    fn change_mode(&mut self, id: &str) {
        let data = json!({"mode":id});
        if let Some(sid) = self.agent.sid() {
            self.agent_request(
                Request::Mode,
                "POST",
                endpoint("sessions", sid, "/permission-mode"),
                data,
            );
        } else {
            self.agent_request(Request::Save, "PUT", "permission-mode".into(), data);
        }
    }
    fn save_entry(&mut self, key: &str, old: &str, item: Option<Value>) {
        let mut caps = self.agent.settings.caps.clone();
        let Some(list) = caps[key].as_array_mut() else {
            return;
        };
        list.retain(|v| v["name"] != old);
        if let Some(item) = item {
            list.push(item);
        }
        self.agent_request(Request::CapSave, "PUT", "capabilities".into(), caps);
    }
    fn edit(&mut self, form: Form, data: Value, cx: &mut Context<Self>) {
        if self.agent.loading {
            return;
        }
        let st = &mut self.agent.settings;
        st.close();
        st.form = Some(form);
        self.agent.notice.clear();
        let mut add = |key, hint, height| {
            let value = match key {
                "args" => rows(&data, key)
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join("\n"),
                "env" => data[key]
                    .as_object()
                    .map(|map| map.keys().cloned().collect::<Vec<_>>().join(", "))
                    .unwrap_or_default(),
                _ => field(&data, key).to_owned(),
            };
            st.inputs
                .insert(key, cx.new(|cx| Composer::field(value, hint, height, cx)));
        };
        if form == Form::Network {
            add("proxyUrl", "http://127.0.0.1:7890", 40.);
            add("npmRegistry", "留空使用官方源，system 跟随本机", 40.);
        } else {
            if form == Form::Agent {
                add("id", "Agent ID", 40.);
            }
            add("name", "名称", 40.);
            if form == Form::Skill {
                add("content", "技能说明或 Markdown 内容", 180.);
            } else {
                add("command", "填写命令或服务地址", 56.);
                add("args", "每行一个参数", 78.);
                if form == Form::Server {
                    add("env", "变量名，逗号分隔", 40.);
                }
            }
        }
        st.draft = data;
    }
    fn edit_form(&self, ro: bool, cx: &mut Context<Self>) -> gpui::Div {
        let st = &self.agent.settings;
        let form = st.form.unwrap();
        let input = |key: &str, label: &str| {
            column()
                .gap(px(4.))
                .child(caption(label.to_string()))
                .child(st.inputs[key].clone())
        };
        let mut d = card().child(heading(match form {
            Form::Network => "网络设置",
            Form::Skill => "技能配置",
            Form::Agent => "Agent 启动配置",
            Form::Server => "MCP 服务",
        }));
        if form == Form::Network {
            d = d
                .child(input("proxyUrl", "网络代理 · ACP 子进程与安装器"))
                .child(button("clear-proxy", "清除代理", false, cx, |s, cx| {
                    s.agent.settings.inputs["proxyUrl"].update(cx, |v, cx| v.set(String::new(), cx))
                }))
                .child(input("npmRegistry", "npm 镜像源"))
                .child(
                    line()
                        .child(button("system", "跟随本机 npm", false, cx, |s, cx| {
                            s.agent.settings.inputs["npmRegistry"]
                                .update(cx, |v, cx| v.set("system".into(), cx))
                        }))
                        .child(button("official", "官方源", false, cx, |s, cx| {
                            s.agent.settings.inputs["npmRegistry"]
                                .update(cx, |v, cx| v.set(String::new(), cx))
                        })),
                );
        } else {
            if form == Form::Agent {
                d = d.child(input("id", "Agent ID · 创建后不可更改"));
            }
            d = d.child(input("name", "名称"));
            if form == Form::Skill {
                d = d
                    .child(button("import", "导入 SKILL.md", false, cx, |s, cx| {
                        s.import_skill(cx)
                    }))
                    .child(input("content", "技能说明"));
            } else {
                let http = st.draft["transport"] == "http";
                if form == Form::Server {
                    let mut modes = line();
                    for (id, label) in [("stdio", "本机 stdio"), ("http", "Streamable HTTP")] {
                        modes = modes.child(button(
                            id,
                            label,
                            st.draft["transport"] == id,
                            cx,
                            move |s, cx| {
                                let st = &mut s.agent.settings;
                                if st.draft["transport"] != id {
                                    st.draft["transport"] = json!(id);
                                    for key in ["command", "args", "env"] {
                                        st.inputs[key].update(cx, |v, cx| v.set(String::new(), cx));
                                    }
                                }
                            },
                        ));
                    }
                    d = d.child(modes);
                }
                d = d.child(input(
                    "command",
                    if http {
                        "服务 URL"
                    } else {
                        "启动程序（建议绝对路径）"
                    },
                ));
                if !http {
                    d = d.child(input("args", "启动参数 · 每行一个"));
                    if form == Form::Server {
                        d = d.child(input("env", "继承服务端环境变量 · 仅填变量名"));
                    }
                }
            }
            if form == Form::Agent {
                d = d
                    .child(caption("保留已有环境变量。请勿在启动参数里填写密钥。"))
                    .child(button(
                        "enabled",
                        if st.draft["enabled"] == true {
                            "已启用"
                        } else {
                            "已停用"
                        },
                        st.draft["enabled"] == true,
                        cx,
                        |s, _| {
                            let v = &mut s.agent.settings.draft;
                            v["enabled"] = json!(v["enabled"] != true);
                        },
                    ));
            } else {
                let mut agents = line();
                for cfg in rows(&self.agent.catalog, "agents") {
                    let id = field(cfg, "id").to_owned();
                    agents = agents.child(button(
                        format!("cfg-{id}"),
                        field(cfg, "name").to_owned(),
                        rows(&st.draft, "agents").iter().any(|v| v == &id),
                        cx,
                        move |s, _| {
                            let ids = s.agent.settings.draft["agents"].as_array_mut().unwrap();
                            if ids.iter().any(|v| v == &id) {
                                ids.retain(|v| v != &id);
                            } else {
                                ids.push(json!(id));
                            }
                        },
                    ));
                }
                d = d.child(caption("适用 Agent · 留空表示全部")).child(agents);
            }
        }
        d.child(
            line()
                .when(!ro, |d| {
                    d.child(button("submit-form", "保存", true, cx, |s, cx| {
                        s.submit_form(cx)
                    }))
                })
                .child(button("cancel-form", "取消", false, cx, |s, _| {
                    if !s.agent.loading {
                        s.agent.settings.close();
                        s.agent.notice.clear();
                    }
                })),
        )
    }
    fn submit_form(&mut self, cx: &mut Context<Self>) {
        if self.agent.loading {
            return;
        }
        let st = &self.agent.settings;
        let mut data = st.draft.clone();
        let get = |k: &str| st.inputs[k].read(cx).text.trim().to_owned();
        let form = st.form.unwrap();
        if form == Form::Network {
            let option = |k| Some(get(k)).filter(|v| !v.is_empty());
            let body = json!({"proxyUrl":option("proxyUrl"),"npmRegistry":option("npmRegistry")});
            self.agent_request(Request::Save, "PUT", "settings".into(), body);
            return;
        }
        let name = get("name");
        if name.is_empty() {
            self.agent.notice = "请输入名称".into();
            return;
        }
        data["name"] = json!(name);
        if form == Form::Skill {
            data.as_object_mut().unwrap().remove("transport");
            data["content"] = json!(st.inputs["content"].read(cx).text);
        } else {
            data["command"] = json!(get("command"));
            if field(&data, "command").is_empty() {
                self.agent.notice = "请填写启动程序或 URL".into();
                return;
            }
            data["args"] = json!(st.inputs["args"].read(cx).text.lines().collect::<Vec<_>>());
            if form == Form::Server {
                let env = get("env");
                let mut map = json!({});
                for k in env.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    map[k] = st.draft["env"][k]
                        .clone()
                        .as_str()
                        .map_or_else(|| json!(k), |v| json!(v));
                }
                data["env"] = map;
            }
        }
        if form == Form::Agent {
            let id = get("id");
            let old = field(&st.draft, "id");
            if id.is_empty()
                || (!old.is_empty() && id != old)
                || (old.is_empty()
                    && rows(&self.agent.catalog, "agents")
                        .iter()
                        .any(|a| a["id"] == id))
            {
                self.agent.notice = "请使用唯一 ID，已有 ID 不可修改".into();
                return;
            }
            data["id"] = json!(id);
            self.agent_request(Request::Save, "PUT", endpoint("agents", &id, ""), data);
        } else {
            let old = field(&st.draft, "name").to_string();
            self.save_entry(
                if form == Form::Skill {
                    "skills"
                } else {
                    "servers"
                },
                &old,
                Some(data),
            );
        }
    }
    fn import_skill(&mut self, cx: &mut Context<Self>) {
        let pick = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("导入 SKILL.md".into()),
        });
        let editor = self.agent.settings.inputs["content"].clone();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = pick.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let result = cx
                .background_executor()
                .spawn(async move {
                    use std::io::Read;
                    anyhow::ensure!(
                        path.extension()
                            .is_some_and(|v| v.eq_ignore_ascii_case("md")),
                        "请选择 Markdown 文件"
                    );
                    let mut content = String::new();
                    std::fs::File::open(path)?
                        .take(131073)
                        .read_to_string(&mut content)?;
                    anyhow::ensure!(content.len() <= 131072, "文件超过 128 KiB");
                    Ok::<_, anyhow::Error>(content)
                })
                .await;
            let _ = this.update(cx, |s, cx| {
                let st = &s.agent.settings;
                if st.inputs.get("content") != Some(&editor) {
                    return;
                }
                match result {
                    Ok(content) => {
                        if let Some(name) = content.lines().find_map(|l| l.strip_prefix("name:")) {
                            st.inputs["name"].update(cx, |v, cx| {
                                v.set(name.trim().trim_matches(['\'', '"']).into(), cx)
                            });
                        }
                        editor.update(cx, |v, cx| v.set(content, cx));
                    }
                    Err(e) => s.agent.notice = e.to_string(),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

#[test]
fn exported_mcp_config_matches_web() {
    let v: Value =
        serde_json::from_str(&export_config(Some(r"D:\codes\example"), "My Project", 1)).unwrap();
    assert_eq!(
        v["mcpServers"]["codial-my-project"],
        json!({"command":"npx.cmd","args":["-y","@dustporridge/codial","mcp","--root","D:/codes/example"]})
    );
}
