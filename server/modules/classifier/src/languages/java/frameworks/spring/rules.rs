use crate::analysis::classify::rule::*;
use crate::model::Role;
pub(super) static RULES: &[&dyn ClassifyRule] = &[
    &Rule("spring.bootstrap", Priority::Framework, 95, ENTRY, |c| {
        c.unit()
            .routes
            .iter()
            .any(|r| r.method == "STARTUP" && r.handler == "main")
    }),
    &Rule("spring.redis.adapter", Priority::Framework, 75, EXIT, |c| {
        c.unit().exit_points.iter().any(|p| {
            crate::languages::java::contracts::known(
                &c.unit().signals.imports,
                &p.via,
                &format!("org.springframework.data.redis.core.{}", p.via),
            )
        }) && crate::languages::java::resources::adapter(c, crate::model::ExitKind::Cache)
    }),
    &Rule(
        "spring.contract.client",
        Priority::Framework,
        99,
        EXIT,
        |c| c.unit().kind == "client",
    ),
    &Rule(
        "spring.trigger.registered",
        Priority::Framework,
        98,
        ENTRY,
        |c| c.unit().kind == "controller",
    ),
    &Rule("spring.repository", Priority::Framework, 94, EXIT, |c| {
        c.unit().kind == "repository"
    }),
    &Rule(
        "spring.classification.orchestration",
        Priority::Framework,
        85,
        CORE,
        |c| c.facts.observations[c.index].method.is_some(),
    ),
    &Rule("spring.service", Priority::Framework, 80, CORE, |c| {
        c.unit().kind == "service"
    }),
    &Rule("spring.data", Priority::Framework, 76, Role::Data, |c| {
        matches!(c.unit().kind.as_str(), "po" | "dto")
    }),
    &Rule(
        "spring.infrastructure",
        Priority::Framework,
        81,
        Role::Support,
        |c| {
            matches!(
                c.unit().kind.as_str(),
                "infrastructure" | "config" | "conversion-mapper"
            )
        },
    ),
];
