use crate::analysis::classify::rule::*;
use crate::model::Role;
pub(super) static RULES: &[&dyn ClassifyRule] = &[
    &Rule("node.entry", Priority::Framework, 100, ENTRY, |c| {
        c.unit()
            .signals
            .annotations
            .iter()
            .any(|a| a == "server-route" || a == "Controller")
    }),
    &Rule("node.database", Priority::Framework, 97, EXIT, |c| {
        c.unit()
            .tables
            .iter()
            .any(|t| matches!(t.via.as_str(), "prisma" | "drizzle" | "typeorm"))
    }),
    &Rule("node.entity", Priority::Framework, 94, Role::Data, |c| {
        c.unit()
            .signals
            .annotations
            .iter()
            .any(|a| a == "typeorm-entity")
    }),
    &Rule("node.infra", Priority::Framework, 93, Role::Support, |c| {
        c.unit()
            .signals
            .annotations
            .iter()
            .any(|a| matches!(a.as_str(), "NestModule" | "nest-infra"))
    }),
    &Rule("node.provider", Priority::Framework, 91, CORE, |c| {
        c.unit()
            .signals
            .annotations
            .iter()
            .any(|a| a == "Injectable")
    }),
    &Rule("web.trigger", Priority::Framework, 98, ENTRY, |c| {
        matches!(c.unit().kind.as_str(), "bootstrap" | "guard" | "router")
    }),
    &Rule("web.component.core", Priority::Framework, 95, CORE, |c| {
        matches!(
            c.unit().kind.as_str(),
            "route-view" | "coordinator" | "business-component"
        )
    }),
    &Rule(
        "web.component.presentation",
        Priority::Framework,
        86,
        Role::Support,
        |c| {
            matches!(
                c.unit().kind.as_str(),
                "component" | "presentation" | "shared-ui" | "layout"
            )
        },
    ),
    &Rule("web.state", Priority::Framework, 89, Role::Data, |c| {
        c.unit().kind == "state-store"
    }),
    &Rule("web.store", Priority::Framework, 88, CORE, |c| {
        c.unit().kind == "store"
    }),
    &Rule("web.client", Priority::Framework, 75, EXIT, |c| {
        matches!(c.unit().kind.as_str(), "api" | "storage")
    }),
];
