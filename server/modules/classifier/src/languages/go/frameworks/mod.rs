use crate::{
    analysis::{
        core::traits::FrameworkAnalyzer, detect::Manifest, exits, shared::backend::*, sql,
        syntax::*,
    },
    model::*,
};
use std::collections::{HashMap, HashSet};
use tree_sitter::Node;
pub(super) struct Library(pub &'static str, pub &'static str);
impl FrameworkAnalyzer for Library {
    fn id(&self) -> &'static str {
        self.0
    }
    fn language(&self) -> &'static str {
        "go"
    }
    fn detect(&self, m: &Manifest) -> bool {
        if self.0 == "gorm" {
            m.has(&["gorm.io/", "jinzhu/gorm"])
        } else {
            m.has(&[self.1])
        }
    }
    fn declaration(&self, n: Node, s: &str, u: &mut CodeUnit) {
        let imports: HashSet<String> = u
            .signals
            .imports
            .iter()
            .filter(|v| {
                v.source.contains(self.1)
                    || (self.0 == "gorm" && v.source.contains("jinzhu/gorm"))
            })
            .map(|v| v.local.clone())
            .collect();
        if imports.is_empty() && !matches!(self.0, "gorm" | "sqlx-go" | "database-sql" | "grpc-go") {
            return;
        }
        let method = field(n, "name", s);
        let mut groups = HashMap::<String, String>::new();
        let mut scoped_groups: Vec<(usize, usize, String, String)> = Vec::new();
        let mut types = HashMap::new();
        let mut string_vars = HashMap::<&str, String>::new();
        for param in nodes(n).filter(|v| v.kind() == "parameter_declaration") {
            let ty = field(param, "type", s).trim_start_matches('*');
            let name = field(param, "name", s);
            if ty.split_once('.').is_some_and(|(prefix, name)| {
                imports.contains(prefix)
                    && matches!(
                        name,
                        "Engine"
                            | "RouterGroup"
                            | "IRoutes"
                            | "Router"
                            | "Echo"
                            | "Group"
                            | "App"
                            | "ServeMux"
                    )
            }) {
                groups.insert(name.to_owned(), String::new());
            }
            types.insert(name, ty);
        }
        for node in nodes(n) {
            if node.kind() == "var_spec" {
                let ty = field(node, "type", s)
                    .trim_start_matches("[]")
                    .trim_start_matches('*');
                if !ty.is_empty() {
                    types.insert(field(node, "name", s), ty);
                }
            }
            if node.kind() == "short_var_declaration" {
                let lhs = field(node, "left", s);
                let Some(rhs) = node
                    .child_by_field_name("right")
                    .and_then(|v| v.named_child(0))
                else {
                    continue;
                };
                if let Some((owner, op)) = field(rhs, "function", s).rsplit_once('.') {
                    if imports.contains(owner)
                        && matches!(op, "New" | "Default" | "NewServeMux" | "NewRouter")
                    {
                        groups.insert(lhs.into(), String::new());
                    } else if op == "Group" {
                        if let (Some(base), Some(path)) = (
                            groups.get(owner),
                            args(rhs).first().and_then(|v| string(*v, s)),
                        ) {
                            groups.insert(lhs.into(), format!("{base}{path}"));
                        }
                    }
                }
                if let Some(lit) = string(rhs, s) {
                    string_vars.insert(lhs, lit);
                }
                if let Some(ty) = text(rhs, s)
                    .trim_start_matches('&')
                    .split_once('{')
                    .map(|v| v.0)
                {
                    types.insert(lhs, ty);
                }
            }
            if node.kind() == "assignment_statement" {
                let lhs = field(node, "left", s);
                if let Some(rhs) = node
                    .child_by_field_name("right")
                    .and_then(|v| v.named_child(0))
                {
                    if let Some(lit) = string(rhs, s) {
                        string_vars.insert(lhs, lit);
                    }
                }
            }
            if node.kind() != "call_expression" {
                continue;
            }
            let f = field(node, "function", s);
            let Some((owner, op)) = f.rsplit_once('.') else {
                continue;
            };
            let a = args(node);
            let line = node.start_position().row + 1;
            let method = if matches!(self.0, "gorm" | "sqlx-go" | "database-sql") {
                let mut parent = node.parent();
                let mut inline = None;
                while let Some(p) = parent.filter(|p| *p != n) {
                    if p.kind() == "func_literal" {
                        inline = u
                            .methods
                            .iter()
                            .find(|m| {
                                m.name.contains(" /")
                                    && m.span.as_ref().is_some_and(|span| {
                                        span.start_line == p.start_position().row + 1
                                            && span.end_line == p.end_position().row + 1
                                    })
                            })
                            .map(|m| m.name.clone());
                        break;
                    }
                    parent = p.parent();
                }
                inline
            } else {
                None
            }
            .unwrap_or_else(|| method.to_owned());
            let method = method.as_str();
            match self.0 {
                "database-sql" => {
                    if matches!(
                        op,
                        "Query"
                            | "QueryContext"
                            | "QueryRow"
                            | "QueryRowContext"
                            | "Exec"
                            | "ExecContext"
                            | "Prepare"
                            | "PrepareContext"
                    ) {
                        let before_exits = u.exit_points.len();
                        sql_literals_with_vars(u, &a, s, method, line, "database-sql", &string_vars);
                        if u.exit_points.len() == before_exits {
                            let has_sql_conn = !imports.is_empty()
                                || u.fields.iter().any(|fld| {
                                    fld.ty.contains("sql.DB")
                                        || fld.ty.contains("sql.Tx")
                                        || fld.ty.contains("sql.Conn")
                                        || fld.ty.contains("sql.Stmt")
                                });
                            if has_sql_conn {
                                table(
                                    u,
                                    exits::point(
                                        ExitKind::Table,
                                        "database-sql",
                                        method,
                                        op,
                                        None,
                                        line,
                                    ),
                                );
                            }
                        }
                    }
                }
                "grpc-go" => {
                    if let (Some(service), Some(server)) = (
                        op.strip_prefix("Register")
                            .and_then(|x| x.strip_suffix("Server")),
                        a.get(1),
                    ) {
                        let value = text(*server, s).trim_start_matches('&');
                        let ty = types
                            .get(value)
                            .copied()
                            .unwrap_or_else(|| value.split('{').next().unwrap_or(""));
                        if !service.is_empty() {
                            u.signals.annotations.push(format!("grpc:{service}:{ty}"));
                        }
                    }
                }
                "gorm" => {
                    if imports.contains(owner) && op == "Open" {
                        if !u.signals.annotations.iter().any(|a| a == "gorm-factory") {
                            u.signals.annotations.push("gorm-factory".into());
                        }
                        continue;
                    }
                    if !matches!(owner.split('.').next(), Some("db" | "tx" | "orm"))
                        && !owner.contains(".db")
                        && !types.get(owner).is_some_and(|ty| ty.ends_with(".DB"))
                    {
                        continue;
                    }
                    if op == "Table" {
                        if let Some(name) = a.first().and_then(|v| string(*v, s)) {
                            table(
                                u,
                                exits::point(
                                    ExitKind::Table,
                                    "gorm",
                                    method,
                                    "TABLE",
                                    Some(&name),
                                    line,
                                ),
                            );
                        }
                    } else if matches!(
                        op,
                        "Model" | "Find" | "First" | "Take" | "Create" | "Save" | "Delete" | "Last"
                    ) && !owner.contains(".Table(")
                        && !owner.contains(".Model(")
                    {
                        let Some(arg) = a.first() else { continue };
                        let raw = text(*arg, s).trim_start_matches('&');
                        let model = types
                            .get(raw)
                            .copied()
                            .or_else(|| raw.split_once('{').map(|v| v.0));
                        if let Some(ty) = model.filter(|ty| {
                            ty.rsplit('.')
                                .next()
                                .is_some_and(|v| v.starts_with(char::is_uppercase))
                        }) {
                            // The evidence is a model type, not a guessed pluralized SQL table.
                            table(
                                u,
                                exits::point(
                                    ExitKind::Table,
                                    "gorm-model",
                                    method,
                                    op,
                                    Some(ty),
                                    line,
                                ),
                            );
                        }
                    } else if matches!(op, "Raw" | "Exec") && !imports.is_empty() {
                        sql_literals(u, &a, s, method, line, "gorm");
                    }
                }
                "sqlx-go" => {
                    if matches!(
                        op.trim_end_matches("Context"),
                        "Select"
                            | "Get"
                            | "Exec"
                            | "Queryx"
                            | "QueryRowx"
                            | "NamedExec"
                            | "NamedQuery"
                    ) {
                        sql_literals(u, &a, s, method, line, "sqlx");
                    }
                }
                _ => {
                    let resolve_group = |name: &str, byte_pos: usize| -> Option<String> {
                        scoped_groups
                            .iter()
                            .rev()
                            .find(|(lo, hi, var, _)| {
                                var == name && byte_pos >= *lo && byte_pos <= *hi
                            })
                            .map(|(_, _, _, p)| p.clone())
                            .or_else(|| groups.get(name).cloned())
                    };
                    if self.0 == "chi" {
                        if let Some(base) = resolve_group(owner, node.start_byte()) {
                            if op == "Route" && a.len() >= 2 {
                                if let (Some(sub), Some(cb)) =
                                    (string(a[0], s), a.get(1).filter(|v| v.kind() == "func_literal"))
                                {
                                    let param = nodes(*cb)
                                        .find(|v| v.kind() == "parameter_declaration")
                                        .map(|p| field(p, "name", s))
                                        .unwrap_or("");
                                    if !param.is_empty() {
                                        let combined = format!("{}{}", base.trim_end_matches('/'), sub);
                                        scoped_groups.push((
                                            cb.start_byte(),
                                            cb.end_byte(),
                                            param.to_owned(),
                                            combined,
                                        ));
                                    }
                                    continue;
                                }
                            } else if op == "Mount" && a.len() >= 2 {
                                if let Some(sub) = string(a[0], s) {
                                    let combined = format!("{}{}", base.trim_end_matches('/'), sub);
                                    if a[1].kind() == "call_expression" {
                                        let callee = field(a[1], "function", s);
                                        let (target_owner, target_fn) =
                                            callee.rsplit_once('.').unwrap_or(("", callee));
                                        let ann = format!("mount:{target_owner}:{target_fn}:{combined}");
                                        if !u.signals.annotations.iter().any(|x| x == &ann) {
                                            u.signals.annotations.push(ann);
                                        }
                                    }
                                    continue;
                                }
                            }
                        }
                    }
                    if self.0 != "net-http" && resolve_group(owner, node.start_byte()).is_none() {
                        if let Some(arg0) = a.first() {
                            let mounted = if arg0.kind() == "call_expression" {
                                field(*arg0, "function", s)
                                    .rsplit_once('.')
                                    .filter(|(_, call_op)| *call_op == "Group")
                                    .and_then(|(g, _)| {
                                        let base = resolve_group(g, arg0.start_byte())?;
                                        let sub = args(*arg0).first().and_then(|v| string(*v, s))?;
                                        Some(format!("{base}{sub}"))
                                    })
                            } else {
                                resolve_group(text(*arg0, s), arg0.start_byte())
                            };
                            if let Some(prefix) = mounted.filter(|p| !p.is_empty()) {
                                let ann = format!("mount:{owner}:{op}:{prefix}");
                                if !u.signals.annotations.iter().any(|a| a == &ann) {
                                    u.signals.annotations.push(ann);
                                }
                            }
                        }
                    }
                    let Some(mut path) = a.first().and_then(|v| string(*v, s)) else {
                        continue;
                    };
                    let mut verb = op.to_uppercase();
                    if self.0 == "net-http" || self.0 == "gorilla-mux" {
                        if !matches!(op, "Handle" | "HandleFunc")
                            || (!imports.contains(owner) && !groups.contains_key(owner))
                        {
                            continue;
                        }
                        if let Some((v, p)) = path.split_once(' ') {
                            verb = v.into();
                            path = p.into()
                        } else {
                            // Check for gorilla/mux `.Methods("GET", ...)` chained on this call
                            let mut chained_verb = None;
                            if let Some(sel) = node.parent().filter(|p| p.kind() == "selector_expression") {
                                if let Some(outer) = sel.parent().filter(|p| p.kind() == "call_expression") {
                                    if field(outer, "function", s).ends_with(".Methods") {
                                        if let Some(v) = args(outer).first().and_then(|v| string(*v, s)) {
                                            chained_verb = Some(v.to_uppercase());
                                        }
                                    }
                                }
                            }
                            verb = chained_verb.unwrap_or_else(|| "ALL".into());
                        }
                    } else {
                        let Some(base) = resolve_group(owner, node.start_byte()) else {
                            continue;
                        };
                        path = format!("{base}{path}");
                    }
                    if !http(&verb) || a.len() < 2 {
                        continue;
                    }
                    let callback = *a.last().unwrap();
                    let key = match callback.kind() {
                        "func_literal" => {
                            let key = format!("{verb} {path}");
                            u.methods
                                .push(function(callback, s, &key, &u.fields, false));
                            key
                        }
                        "identifier" | "selector_expression" => {
                            let raw = text(callback, s);
                            if let Some((o, m)) = raw.rsplit_once('.') {
                                format!("{}.{m}", types.get(o).copied().unwrap_or(o))
                            } else {
                                raw.into()
                            }
                        }
                        "call_expression"
                            if field(callback, "function", s).ends_with(".HandlerFunc") =>
                        {
                            args(callback)
                                .first()
                                .map(|v| text(*v, s).to_owned())
                                .unwrap_or_default()
                        }
                        _ => continue,
                    };
                    register(u, &verb, &path, &key);
                    if let Some(last) = u.signals.route_templates.last_mut() {
                        last.raw_path = Some(method.to_owned());
                    }
                }
            }
        }
    }
}
fn sql_literals(u: &mut CodeUnit, a: &[Node], s: &str, method: &str, line: usize, via: &str) {
    for literal in a.iter().filter_map(|v| string(*v, s)) {
        for p in sql::table_exits(&literal, via, method, line) {
            table(u, p);
        }
    }
}
fn sql_literals_with_vars(
    u: &mut CodeUnit,
    a: &[Node],
    s: &str,
    method: &str,
    line: usize,
    via: &str,
    vars: &HashMap<&str, String>,
) {
    for arg in a {
        let lit = string(*arg, s).or_else(|| {
            (arg.kind() == "identifier")
                .then(|| vars.get(text(*arg, s)).cloned())
                .flatten()
        });
        if let Some(sql_text) = lit {
            for p in sql::table_exits(&sql_text, via, method, line) {
                table(u, p);
            }
        }
    }
}
pub(super) fn bind_group_mounts(units: &mut [CodeUnit]) {
    let mut mounts: Vec<(String, String, String, String)> = Vec::new();
    for u in units
        .iter()
        .filter(|u| u.stack == "go" && u.signals.scope != Some(SourceScope::Test))
    {
        for ann in &u.signals.annotations {
            let Some(rest) = ann.strip_prefix("mount:") else {
                continue;
            };
            let mut parts = rest.splitn(3, ':');
            let (Some(owner), Some(func), Some(prefix)) =
                (parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            let pkg_path = u
                .signals
                .imports
                .iter()
                .find(|i| i.local == owner)
                .map(|i| i.source.clone())
                .unwrap_or_else(|| owner.to_owned());
            mounts.push((
                super::package(u).to_owned(),
                pkg_path,
                func.to_owned(),
                prefix.trim_end_matches('/').to_owned(),
            ));
        }
    }
    if mounts.is_empty() {
        return;
    }
    for u in units.iter_mut().filter(|u| u.stack == "go") {
        let pkg = super::package(u).to_owned();
        for rt in &mut u.signals.route_templates {
            let Some(reg_fn) = rt.raw_path.take() else {
                continue;
            };
            let matched = mounts.iter().find(|(from_pkg, target_pkg, func, _)| {
                *func == reg_fn
                    && (target_pkg == &pkg
                        || target_pkg.ends_with(&format!("/{pkg}"))
                        || (pkg == *from_pkg && target_pkg.is_empty()))
            });
            if let Some((_, _, _, prefix)) = matched {
                let suffix = if rt.path == "/" { "" } else { rt.path.as_str() };
                rt.path = format!("{prefix}{suffix}");
            }
        }
    }
}
pub(super) fn bind_grpc(units: &mut [CodeUnit]) {
    let regs: Vec<_> = units
        .iter()
        .filter(|u| u.stack == "go" && u.signals.scope != Some(SourceScope::Test))
        .flat_map(|u| {
            u.signals.annotations.iter().filter_map(move |v| {
                let (service, ty) = v.strip_prefix("grpc:")?.split_once(':')?;
                Some((
                    super::package(u).to_owned(),
                    service.to_owned(),
                    ty.to_owned(),
                ))
            })
        })
        .collect();
    for u in units
        .iter_mut()
        .filter(|u| u.stack == "go" && !u.signals.contract)
    {
        let mut services: Vec<String> = regs
            .iter()
            .filter(|(pkg, _, ty)| pkg == super::package(u) && *ty == u.symbol)
            .map(|(_, service, _)| service.clone())
            .collect();
        for st in &u.signals.super_types {
            let short = st.rsplit('.').next().unwrap_or(st);
            if let Some(service) = short
                .strip_prefix("Unimplemented")
                .and_then(|x| x.strip_suffix("Server"))
            {
                if !service.is_empty() && !services.iter().any(|s| s == service) {
                    services.push(service.to_owned());
                }
            }
        }
        for service in &services {
            let methods: Vec<_> = u
                .methods
                .iter()
                .filter(|m| {
                    m.visibility == "public"
                        && m.params
                            .iter()
                            .any(|p| p.ty.ends_with(".Context") || p.ty.ends_with("Server"))
                })
                .map(|m| m.name.clone())
                .collect();
            for key in methods {
                route(u, "GRPC", &format!("/{service}/{key}"), &key)
            }
        }
    }
}
