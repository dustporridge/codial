//! Common helpers for static backend declarations. Preserve dynamic paths as unknown.
use super::syntax::{children, field, method, nodes, text};
use crate::analysis::resolve::{CallResolution, Resolver};
use crate::model::{
    Call, CodeUnit, ExitPoint, FieldFact, Method, Parameter, Route, SourceScope, TableRef,
};
use tree_sitter::Node;

pub(crate) fn http(s: &str) -> bool {
    matches!(
        s,
        "GET" | "POST" | "PUT" | "PATCH" | "DELETE" | "HEAD" | "OPTIONS" | "ALL" | "ANY"
    )
}
pub(crate) fn string(n: Node<'_>, src: &str) -> Option<String> {
    let raw = text(n, src);
    if !matches!(
        n.kind(),
        "string"
            | "template_string"
            | "interpreted_string_literal"
            | "raw_string_literal"
            | "string_literal"
    ) || raw.contains("${")
    {
        return None;
    }
    let start = raw.find(['\'', '"', '`'])?;
    let end = raw.rfind(['\'', '"', '`'])?;
    (end > start).then(|| raw[start + 1..end].to_owned())
}
pub(crate) fn args(n: Node<'_>) -> Vec<Node<'_>> {
    n.child_by_field_name("arguments")
        .map(children)
        .unwrap_or_default()
        .into_iter()
        .filter(|a| !a.is_extra())
        .collect()
}
pub(crate) fn route(u: &mut CodeUnit, verb: &str, path: &str, handler: &str) {
    // The workbench HTTP matcher uses ANY for method-independent registrations.
    let verb = if verb == "ALL" { "ANY" } else { verb };
    if handler.is_empty()
        || !path.starts_with('/')
        || u.routes
            .iter()
            .any(|r| r.method == verb && r.path == path && r.handler == handler)
    {
        return;
    }
    u.routes.push(Route {
        method: verb.into(),
        path: path.into(),
        handler: handler.into(),
        component: None,
        raw_path: None,
    });
}
pub(crate) fn table(u: &mut CodeUnit, p: ExitPoint) {
    if let Some(target) = &p.target {
        let t = TableRef {
            key: target.rsplit('.').next().unwrap_or(target).into(),
            via: p.via.clone(),
            belong: "primary".into(),
        };
        if !u.tables.contains(&t) {
            u.tables.push(t.clone());
        }
        if let Some(m) = u
            .methods
            .iter_mut()
            .find(|m| Some(m.key()) == p.method.as_deref())
        {
            if !m.tables.contains(&t) {
                m.tables.push(t);
            }
        }
    }
    u.exit_points.push(p);
}

pub(crate) fn typed_fields(body: Node, s: &str) -> Vec<FieldFact> {
    nodes(body)
        .filter(|n| n.kind() == "field_declaration")
        .filter_map(|n| {
            let name = field(n, "name", s);
            let ty = field(n, "type", s);
            if name.is_empty() {
                return None;
            }
            Some(
                Parameter {
                    name: name.into(),
                    ty: ty.into(),
                }
                .into(),
            )
        })
        .collect()
}
pub(crate) fn declaration(base: &CodeUnit, name: &str, kind: &str, n: Node) -> CodeUnit {
    let mut u = base.clone();
    u.id = format!("{}::{name}", base.id);
    u.fqn = format!("{}::{name}", base.fqn);
    u.symbol = name.into();
    u.declaration_kind = kind.into();
    u.signals.contract = matches!(kind, "trait" | "interface");
    u.signals.interface = u.signals.contract;
    u.span = Some(crate::model::LineSpan {
        start_line: n.start_position().row + 1,
        end_line: n.end_position().row + 1,
    });
    u
}

pub(crate) fn function(n: Node, s: &str, name: &str, fields: &[FieldFact], public: bool) -> Method {
    let mut m = method(n, name, s, fields);
    m.visibility = if public { "public" } else { "private" }.into();
    m.returns = n
        .child_by_field_name("result")
        .or_else(|| n.child_by_field_name("return_type"))
        .map(|v| text(v, s).to_owned());
    m.params = n
        .child_by_field_name("parameters")
        .into_iter()
        .flat_map(children)
        .filter_map(|p| {
            let ty = p.child_by_field_name("type")?;
            let key = p
                .child_by_field_name("name")
                .or_else(|| p.child_by_field_name("pattern"));
            Some(Parameter {
                name: key.map(|k| text(k, s)).unwrap_or("").into(),
                ty: text(ty, s).into(),
            })
        })
        .collect();
    for c in &mut m.calls {
        if let Some((owner, target)) = c.target.rsplit_once("::") {
            c.owner = Some(owner.rsplit("::").next().unwrap_or(owner).into());
            c.local = matches!(c.owner.as_deref(), Some("Self" | "self"));
            c.target = target.into();
        }
    }
    m
}

impl<'a> Resolver<'a> {
    pub(crate) fn index_functions(&mut self, i: usize) {
        let u = &self.units[i];
        if u.signals.contract {
            return;
        }
        for (j, m) in u.methods.iter().enumerate() {
            self.functions
                .entry((&u.stack, &m.name))
                .or_default()
                .push((i, j));
        }
    }
    pub(crate) fn backend_call(
        &self,
        i: usize,
        call: &Call,
        allow: impl Fn(&CodeUnit) -> bool,
    ) -> CallResolution {
        let u = &self.units[i];
        let targets = self
            .functions
            .get(&(u.stack.as_str(), call.target.as_str()))
            .into_iter()
            .flatten()
            .copied()
            .filter(|(other, _)| allow(&self.units[*other]))
            .collect::<Vec<_>>();
        match targets.as_slice() {
            [(unit, m)] => CallResolution::Resolved {
                unit: *unit,
                method: Some(*m),
            },
            [] => CallResolution::Unresolved {
                reason: "no_unique_static_target",
            },
            _ => CallResolution::Candidate {
                declared_unit: None,
                candidates: targets,
                reason: "ambiguous_receiver",
            },
        }
    }
}

// Registrations and implementations may live in different files. Keep templates
// in the file cache and rebuild the binding even when only the handler changed.
pub(crate) fn bind_routes(
    units: &mut [CodeUnit],
    stack: &str,
    accept: impl Fn(&CodeUnit, &CodeUnit, &str, &str) -> bool,
) {
    let mut targets = std::collections::HashMap::<String, Vec<usize>>::new();
    for (i, u) in units.iter().enumerate().filter(|(_, u)| {
        u.stack == stack && !u.signals.contract && u.signals.scope != Some(SourceScope::Test)
    }) {
        for m in &u.methods {
            targets.entry(m.name.clone()).or_default().push(i);
        }
    }
    let mut bound = vec![];
    for (i, u) in units
        .iter()
        .enumerate()
        .filter(|(_, u)| u.stack == stack && u.signals.scope != Some(SourceScope::Test))
    {
        for r in &u.signals.route_templates {
            let (owner, key) = r.handler.rsplit_once('.').unwrap_or(("", &r.handler));
            let mut choices = targets
                .get(key)
                .into_iter()
                .flatten()
                .copied()
                .filter(|j| accept(u, &units[*j], owner, key));
            let mut route = r.clone();
            if let (Some(j), None) = (choices.next(), choices.next()) {
                route.handler = key.into();
                bound.push((j, route));
            } else {
                // Keep the registration without claiming an ambiguous handler edge.
                route.handler = format!("?{}", r.handler);
                bound.push((i, route));
            }
        }
    }
    for (i, r) in bound {
        route(&mut units[i], &r.method, &r.path, &r.handler)
    }
}

pub(crate) fn register(u: &mut CodeUnit, verb: &str, path: &str, handler: &str) {
    if !handler.is_empty() && path.starts_with('/') {
        u.signals.route_templates.push(Route {
            method: verb.into(),
            path: path.into(),
            handler: handler.replace("::", "."),
            component: None,
            raw_path: None,
        });
    }
}
