use crate::classify::rule::*;
use codial_domain::analysis::Role;
pub(super) static RULES: &[&dyn ClassifyRule] = &[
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
