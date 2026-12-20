use codial_domain::agent::ChatRecord;
pub fn build_history_summary(record: &ChatRecord) -> Option<String> {
    if record.messages.is_empty() {
        return None;
    }
    let start = record.messages.len().saturating_sub(6);
    let mut lines = vec![
        "[Previous Conversation History]".to_owned(),
        "以下是此前对话的最近几轮摘要，请在此基础上继续响应用户的新请求：".to_owned(),
    ];
    let mut budget = 3000usize;
    for msg in &record.messages[start..] {
        if budget == 0 {
            break;
        }
        let role = if msg.role == "user" {
            "User"
        } else {
            "Assistant"
        };
        let snippet: String = msg.text.trim().chars().take(budget.min(600)).collect();
        if snippet.is_empty() {
            continue;
        }
        budget = budget.saturating_sub(snippet.chars().count());
        lines.push(format!("{role}: {snippet}"));
    }
    if lines.len() <= 2 {
        None
    } else {
        Some(lines.join("\n"))
    }
}
