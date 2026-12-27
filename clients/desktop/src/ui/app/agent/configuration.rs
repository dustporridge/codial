use super::*;
pub(super) fn model_dependent(key: &str) -> bool {
    let key = key.to_ascii_lowercase().replace('-', "_");
    [
        "reasoning",
        "effort",
        "thought",
        "thinking",
        "speed",
        "fast_mode",
        "service_tier",
    ]
    .iter()
    .any(|part| key.contains(part))
}

impl AgentPrefEntry {
    pub(super) fn for_model(&self, model: &str) -> BTreeMap<String, String> {
        let mut values = self.per_model.get(model).cloned().unwrap_or_default();
        if self.selected.get("model").is_some_and(|m| m == model) {
            values.extend(
                self.selected
                    .iter()
                    .filter(|(k, _)| model_dependent(k))
                    .map(|(k, v)| (k.clone(), v.clone())),
            );
        }
        values
    }

    pub(super) fn select_model(&mut self, model: &str) {
        if let Some(old) = self.selected.get("model").cloned() {
            self.per_model.insert(old.clone(), self.for_model(&old));
        }
        let saved = self.for_model(model);
        self.selected.retain(|k, _| !model_dependent(k));
        self.selected.extend(saved);
        self.selected.insert("model".into(), model.into());
    }

    pub(super) fn merged_for(&self, tab: &BTreeMap<String, String>) -> BTreeMap<String, String> {
        let mut selected = self.selected.clone();
        if let Some(model) = tab.get("model") {
            selected.retain(|k, _| !model_dependent(k));
            selected.extend(self.for_model(model));
        }
        selected.extend(tab.clone());
        selected
    }

    pub(super) fn reconcile(&mut self, opts: &[Value], rejected: &[Value]) {
        let model = opts
            .iter()
            .find(|o| o["id"] == "model")
            .map(|o| field(o, "currentValue"));
        if let Some(model) = model
            && let Some(saved) = self.per_model.get_mut(model)
        {
            reconcile_options(opts, rejected, saved);
        }
        if self
            .selected
            .get("model")
            .is_none_or(|v| Some(v.as_str()) == model)
            || rejected.iter().any(|v| v == "model")
        {
            reconcile_options(opts, rejected, &mut self.selected);
        }
    }
}

pub(super) fn option_accepts(opt: &Value, target: &str) -> bool {
    fn contains(options: &[Value], target: &str) -> bool {
        options.iter().any(|v| {
            v["value"] == target
                || v.as_str() == Some(target)
                || contains(rows(v, "options"), target)
        })
    }
    opt["options"]
        .as_array()
        .is_none_or(|items| contains(items, target))
}

pub(super) fn restore_configs(
    session: &mut Value,
    configs: &BTreeMap<String, String>,
    mut apply: impl FnMut(&str, &str) -> anyhow::Result<Value>,
) -> anyhow::Result<()> {
    let mut ordered = configs.iter().collect::<Vec<_>>();
    ordered.sort_by_key(|(key, _)| match key.as_str() {
        "model" => 0,
        "mode" | "$mode" => 1,
        _ => 2,
    });
    let mut corrected = Vec::new();
    for (key, value) in ordered {
        // The previous request can change both the set of keys and their possible values.
        let opts = rows(&session["capabilities"]["session"], "configOptions");
        let Some(opt) = opts.iter().find(|opt| opt["id"] == *key) else {
            continue;
        };
        if opt["currentValue"] == *value {
            continue;
        }
        if !option_accepts(opt, value) {
            corrected.push(key.clone());
            continue;
        }
        match apply(key, value) {
            Ok(reply) => {
                if reply["configOptions"].is_array() {
                    session["capabilities"]["session"]["configOptions"] =
                        reply["configOptions"].clone();
                }
            }
            Err(e)
                if !matches!(key.as_str(), "model" | "mode" | "$mode")
                    && e.downcast_ref::<crate::api::acp::AcpError>()
                        .is_some_and(|err| err.0 == 400) =>
            {
                corrected.push(key.clone())
            }
            Err(error) => anyhow::bail!("应用已保存的 {key} 失败，请重新选择：{error}"),
        }
    }
    if !corrected.is_empty() {
        session["correctedConfigs"] = json!(corrected);
    }
    Ok(())
}

pub(super) fn start_session(
    client: &CodialClient,
    start: &Value,
    configs: &BTreeMap<String, String>,
) -> anyhow::Result<Value> {
    let mut session = client.acp("POST", "sessions", start.clone())?;
    let id = field(&session, "sessionId").to_owned();
    anyhow::ensure!(!id.is_empty(), "服务端没有返回会话编号");
    if let Err(e) = restore_configs(&mut session, configs, |key, value| {
        client.acp(
            "POST",
            &endpoint("sessions", &id, "/config"),
            json!({"key":key,"value":value}),
        )
    }) {
        if start["chatId"].is_null() {
            let _ = client.acp("DELETE", &endpoint("sessions", &id, ""), Value::Null);
        }
        return Err(e);
    }
    Ok(session)
}

pub(super) fn reconcile_options(
    opts: &[Value],
    corrected: &[Value],
    selected: &mut BTreeMap<String, String>,
) {
    for opt in opts {
        let id = field(opt, "id");
        if selected
            .get(id)
            .is_some_and(|v| !option_accepts(opt, v) || corrected.iter().any(|k| k == id))
        {
            selected.remove(id);
        }
    }
}
