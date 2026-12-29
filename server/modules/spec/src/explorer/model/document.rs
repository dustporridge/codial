use super::*;
#[derive(Serialize)]
pub struct DocumentType {
    pub key: &'static str,
    pub title: &'static str,
    pub file: &'static str,
    pub required: bool,
    pub template: &'static str,
}
const fn doc(
    key: &'static str,
    title: &'static str,
    file: &'static str,
    required: bool,
    template: &'static str,
) -> DocumentType {
    DocumentType {
        key,
        title,
        file,
        required,
        template,
    }
}
pub const TYPES: &[DocumentType] = &[
    doc(
        "spec",
        "需求",
        "requirements.md",
        true,
        "## 背景\n\n## 目标\n\n## 功能需求\n- FR1 \n\n## 验收标准\n- AC1 [FR1] \n\n## 非目标\n",
    ),
    doc(
        "execution",
        "开发",
        "development.md",
        true,
        "## 设计\n\n## 改造方案\n\n## 任务清单\n- [ ] T1 [AC1] [N1] \n\n## 测试\n- [ ] V1 [AC1] `path/to/test` — 测试说明\n  - result: PENDING\n\n## 风险与回滚\n",
    ),
    doc(
        "ui",
        "UI 设计",
        "ui.md",
        false,
        "## 页面结构\n\n## 交互与状态\n\n## 视觉规范引用\n",
    ),
    doc(
        "api",
        "接口契约",
        "api.md",
        false,
        "## API 定义\n\n## 请求与返回字段\n\n## 错误码\n\n## 兼容策略\n",
    ),
    doc(
        "data",
        "数据变更",
        "data.md",
        false,
        "## 表结构变更\n\n## 迁移脚本\n\n## 历史数据处理\n\n## 校验和回滚\n",
    ),
    doc(
        "architecture",
        "架构决策",
        "architecture.md",
        false,
        "## 约束\n\n## 方案对比\n\n## 选型理由\n\n## 影响范围\n",
    ),
    doc(
        "deployment",
        "上线",
        "deployment.md",
        false,
        "## 发布步骤\n\n## 配置变更\n\n## 发布验证\n\n## 回滚方案\n",
    ),
];
pub fn lookup(key: &str) -> Result<&'static DocumentType, &'static str> {
    TYPES.iter().find(|d| d.key == key).ok_or("未知文档类型")
}

/// Return a language-aware blank Markdown skeleton for a Spec document type.
/// Defaults to the original Chinese template when `lang` is not English.
pub fn template_for_lang(key: &str, lang: &str) -> Option<&'static str> {
    if lang.to_ascii_lowercase().starts_with("en") {
        return match key {
            "spec" => Some("## Background\n\n## Goals\n\n## Functional Requirements\n- FR1 \n\n## Acceptance Criteria\n- AC1 [FR1] \n\n## Non-goals\n"),
            "execution" => Some("## Design\n\n## Implementation Plan\n\n## Tasks\n- [ ] T1 [AC1] [N1] \n\n## Tests\n- [ ] V1 [AC1] `path/to/test` — Test description\n  - result: PENDING\n\n## Risks & Rollback\n"),
            "ui" => Some("## Page Structure\n\n## Interactions & States\n\n## Visual References\n"),
            "api" => Some("## API Definitions\n\n## Request & Response Fields\n\n## Error Codes\n\n## Compatibility\n"),
            "data" => Some("## Schema Changes\n\n## Migration Scripts\n\n## Backfill\n\n## Verification & Rollback\n"),
            "architecture" => Some("## Constraints\n\n## Options Considered\n\n## Decision Rationale\n\n## Impact Scope\n"),
            "deployment" => Some("## Release Steps\n\n## Config Changes\n\n## Verification\n\n## Rollback Plan\n"),
            _ => None,
        };
    }
    lookup(key).ok().map(|d| d.template)
}
impl Definition {
    pub fn body(&self, key: &str) -> Option<&str> {
        match key {
            "spec" => Some(&self.spec),
            "execution" => Some(&self.execution),
            _ => self.supplements.get(key).map(String::as_str),
        }
    }
    pub fn change_document(&mut self, key: &str, body: Option<String>) -> Result<(), &'static str> {
        let kind = lookup(key)?;
        if let Some(s) = body {
            if s.trim().is_empty() {
                return Err("文档不能为空");
            }
            match key {
                "spec" => self.spec = s,
                "execution" => self.execution = s,
                _ => {
                    self.supplements.insert(key.into(), s);
                }
            }
        } else if kind.required || self.supplements.remove(key).is_none() {
            return Err("只能移除已添加的选配文档");
        }
        Ok(())
    }
    pub fn number_nodes(&mut self) {
        for n in self.nodes.associations().iter() {
            if !self.node_keys.contains(&n.target.scope) {
                self.node_keys.push(n.target.scope.clone())
            }
        }
    }
}
impl Record {
    pub fn view(&self) -> serde_json::Value {
        let mut v = serde_json::json!(self);
        v["trace"] = serde_json::json!(self.trace());
        v
    }
}
