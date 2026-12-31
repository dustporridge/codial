use crate::analysis::{
    classify::rule::*,
    core::traits::FrameworkAnalyzer,
    detect::Manifest,
    syntax::{children, field, nodes, text},
};
use crate::model::{CodeUnit, Route};
use tree_sitter::{Node, Parser};

static RULES: &[&dyn ClassifyRule] = &[&Rule(
    "celery.task",
    Priority::Framework,
    99,
    ENTRY,
    |c| {
        c.unit()
            .signals
            .annotations
            .iter()
            .any(|a| a == "celery-task")
    },
)];

pub(crate) struct Celery;

impl FrameworkAnalyzer for Celery {
    fn id(&self) -> &'static str {
        "celery"
    }
    fn language(&self) -> &'static str {
        "python"
    }
    fn rules(&self) -> &'static [&'static dyn ClassifyRule] {
        RULES
    }
    fn detect(&self, m: &Manifest) -> bool {
        m.has(&["celery", "Celery", "shared_task"])
    }
    fn enrich(&self, root: Node, s: &str, _: &str, u: &mut CodeUnit, _: &mut Parser) {
        for dec_def in nodes(root).filter(|n| n.kind() == "decorated_definition") {
            let Some(def) = dec_def.child_by_field_name("definition") else {
                continue;
            };
            if def.kind() != "function_definition" {
                continue;
            }
            let fn_name = field(def, "name", s);
            if fn_name.is_empty() {
                continue;
            }
            let is_task = children(dec_def)
                .into_iter()
                .filter(|d| d.kind() == "decorator")
                .any(|d| {
                    let raw = text(d, s).trim().trim_start_matches('@');
                    let head = raw.split('(').next().unwrap_or(raw).trim();
                    head == "shared_task" || head.ends_with(".task")
                });
            if is_task {
                if !u.signals.annotations.iter().any(|a| a == "celery-task") {
                    u.signals.annotations.push("celery-task".into());
                }
                let path = format!("/task/{fn_name}");
                if !u
                    .routes
                    .iter()
                    .any(|r| r.method == "TASK" && r.path == path && r.handler == fn_name)
                {
                    u.routes.push(Route {
                        raw_path: None,
                        path,
                        component: None,
                        handler: fn_name.to_owned(),
                        method: "TASK".into(),
                    });
                }
            }
        }
    }
}
