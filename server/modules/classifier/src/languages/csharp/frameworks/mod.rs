use crate::{
    analysis::{
        core::traits::FrameworkAnalyzer, detect::Manifest, exits, shared::backend::*, sql,
        syntax::*,
    },
    model::*,
};
use tree_sitter::Node;

pub(super) struct Library(pub &'static str);

impl FrameworkAnalyzer for Library {
    fn id(&self) -> &'static str {
        self.0
    }
    fn language(&self) -> &'static str {
        "csharp"
    }
    fn detect(&self, m: &Manifest) -> bool {
        match self.0 {
            "aspnet-core" => m.has(&[
                "Microsoft.AspNetCore",
                "ApiController",
                "ControllerBase",
                ".MapGet(",
                ".MapPost(",
            ]),
            "ef-core" => m.has(&["Microsoft.EntityFrameworkCore", "DbContext", "DbSet"]),
            "dapper" => m.has(&["Dapper"]),
            _ => false,
        }
    }
    fn declaration(&self, n: Node, s: &str, u: &mut CodeUnit) {
        match self.0 {
            "aspnet-core" => aspnet_core(n, s, u),
            "ef-core" => ef_core(n, s, u),
            "dapper" => dapper(n, s, u),
            _ => {}
        }
    }
}

fn first_cs_string(n: Node, s: &str) -> Option<String> {
    nodes(n)
        .find(|v| matches!(v.kind(), "string_literal" | "verbatim_string_literal"))
        .map(|v| {
            let raw = text(v, s).trim_start_matches('@');
            literal(raw).to_owned()
        })
}

fn aspnet_core(n: Node, s: &str, u: &mut CodeUnit) {
    // 1. Minimal API top-level statements (`app.MapGet("/...", handler)`)
    if n.kind() == "compilation_unit" {
        let mut group_prefixes = std::collections::HashMap::<String, String>::new();
        for decl in nodes(n).filter(|c| c.kind() == "variable_declarator") {
            let name = field(decl, "name", s);
            let raw = text(decl, s);
            if raw.contains(".MapGroup(") {
                if let Some(p) = first_cs_string(decl, s) {
                    group_prefixes.insert(name.to_owned(), p);
                }
            }
        }
        for inv in nodes(n).filter(|c| c.kind() == "invocation_expression") {
            let Some(callee) = inv.child_by_field_name("function") else {
                continue;
            };
            let Some((owner, op)) = text(callee, s).rsplit_once('.') else {
                continue;
            };
            let verb = match op {
                "MapGet" => "GET",
                "MapPost" => "POST",
                "MapPut" => "PUT",
                "MapDelete" => "DELETE",
                "MapPatch" => "PATCH",
                _ => continue,
            };
            let Some(sub) = first_cs_string(inv, s) else {
                continue;
            };
            let base = group_prefixes.get(owner.trim()).map(String::as_str).unwrap_or("");
            let full = format!(
                "/{}",
                [base.trim_matches('/'), sub.trim_matches('/')]
                    .into_iter()
                    .filter(|p| !p.is_empty())
                    .collect::<Vec<_>>()
                    .join("/")
            );
            let handler_name = format!("{verb} {full}");
            if !u.methods.iter().any(|m| m.name == handler_name) {
                u.methods.push(Method {
                    origin: Some(MethodOrigin::FrameworkGenerated),
                    name: handler_name.clone(),
                    key: None,
                    params: vec![],
                    annotations: vec![],
                    calls: vec![],
                    visibility: "public".into(),
                    returns: None,
                    helper: false,
                    requests: vec![],
                    tables: vec![],
                    doc: None,
                    span: Some(LineSpan {
                        start_line: inv.start_position().row + 1,
                        end_line: inv.end_position().row + 1,
                    }),
                    size: None,
                    throws: vec![],
                    literals: vec![],
                });
            }
            route(u, verb, &full, &handler_name);
        }
        return;
    }

    // 2. Controller classes (`[ApiController]` / `ControllerBase` / `Controller`)
    if n.kind() != "class_declaration" {
        return;
    }
    let is_controller = u
        .signals
        .annotations
        .iter()
        .any(|a| a == "ApiController" || a == "Route")
        || u.signals.super_types.iter().any(|t| {
            let short = t.split('<').next().unwrap_or(t).rsplit('.').next().unwrap_or(t);
            matches!(short, "ControllerBase" | "Controller")
        });
    if !is_controller {
        return;
    }
    let ctrl_token = u
        .symbol
        .strip_suffix("Controller")
        .unwrap_or(&u.symbol)
        .to_ascii_lowercase();
    let mut base = String::new();
    for attr in children(n)
        .into_iter()
        .filter(|c| c.kind() == "attribute_list")
        .flat_map(|al| nodes(al).filter(|c| c.kind() == "attribute"))
    {
        if field(attr, "name", s).trim_end_matches("Attribute") == "Route" {
            if let Some(p) = first_cs_string(attr, s) {
                base = p.replace("[controller]", &ctrl_token);
            }
        }
    }
    if let Some(body) = n.child_by_field_name("body") {
        for member in children(body)
            .into_iter()
            .filter(|c| c.kind() == "method_declaration")
        {
            let mname = field(member, "name", s);
            for attr in children(member)
                .into_iter()
                .filter(|c| c.kind() == "attribute_list")
                .flat_map(|al| nodes(al).filter(|c| c.kind() == "attribute"))
            {
                let aname = field(attr, "name", s).trim_end_matches("Attribute");
                let verb = match aname {
                    "HttpGet" => "GET",
                    "HttpPost" => "POST",
                    "HttpPut" => "PUT",
                    "HttpDelete" => "DELETE",
                    "HttpPatch" => "PATCH",
                    _ => continue,
                };
                let sub = first_cs_string(attr, s)
                    .unwrap_or_default()
                    .replace("[action]", &mname.to_ascii_lowercase());
                let full = format!(
                    "/{}",
                    [base.trim_matches('/'), sub.trim_matches('/')]
                        .into_iter()
                        .filter(|p| !p.is_empty())
                        .collect::<Vec<_>>()
                        .join("/")
                );
                route(u, verb, &full, mname);
            }
        }
    }
}

fn ef_core(n: Node, s: &str, u: &mut CodeUnit) {
    if n.kind() != "class_declaration" {
        return;
    }
    let is_dbcontext = u.signals.super_types.iter().any(|t| {
        let short = t.split('<').next().unwrap_or(t).rsplit('.').next().unwrap_or(t);
        short.ends_with("DbContext")
    });
    if is_dbcontext {
        if !u.signals.annotations.iter().any(|a| a == "ef-dbcontext") {
            u.signals.annotations.push("ef-dbcontext".into());
        }
        for f in u.fields.clone() {
            if let Some(rest) = f.ty.strip_prefix("DbSet<").and_then(|r| r.strip_suffix('>')) {
                table(
                    u,
                    exits::point(
                        ExitKind::Table,
                        "ef-core",
                        &f.name,
                        "DBSET",
                        Some(rest.trim()),
                        n.start_position().row + 1,
                    ),
                );
            }
        }
    }
    let has_context_field = u
        .fields
        .iter()
        .any(|f| f.ty.contains("Context") || f.ty.contains("DbSet"));
    if !has_context_field && !is_dbcontext {
        return;
    }
    if let Some(body) = n.child_by_field_name("body") {
        for member in children(body)
            .into_iter()
            .filter(|c| c.kind() == "method_declaration")
        {
            let mname = field(member, "name", s);
            for inv in nodes(member).filter(|c| c.kind() == "invocation_expression") {
                let Some(callee) = inv.child_by_field_name("function") else {
                    continue;
                };
                let raw = text(callee, s);
                let Some((receiver, op)) = raw.rsplit_once('.') else {
                    continue;
                };
                let op_clean = op.split('<').next().unwrap_or(op);
                if matches!(
                    op_clean,
                    "SaveChanges"
                        | "SaveChangesAsync"
                        | "ToListAsync"
                        | "FirstOrDefaultAsync"
                        | "SingleOrDefaultAsync"
                        | "FindAsync"
                        | "Add"
                        | "AddAsync"
                        | "Update"
                        | "Remove"
                ) {
                    let target = receiver
                        .rsplit('.')
                        .next()
                        .filter(|seg| !seg.contains('(') && !seg.starts_with('_'));
                    table(
                        u,
                        exits::point(
                            ExitKind::Table,
                            "ef-core",
                            mname,
                            &op_clean.to_ascii_uppercase(),
                            target,
                            inv.start_position().row + 1,
                        ),
                    );
                }
            }
        }
    }
}

fn dapper(n: Node, s: &str, u: &mut CodeUnit) {
    if n.kind() != "class_declaration" {
        return;
    }
    if let Some(body) = n.child_by_field_name("body") {
        for member in children(body)
            .into_iter()
            .filter(|c| c.kind() == "method_declaration")
        {
            let mname = field(member, "name", s);
            for inv in nodes(member).filter(|c| c.kind() == "invocation_expression") {
                let Some(callee) = inv.child_by_field_name("function") else {
                    continue;
                };
                let op = text(callee, s)
                    .rsplit('.')
                    .next()
                    .unwrap_or("")
                    .split('<')
                    .next()
                    .unwrap_or("");
                if matches!(
                    op,
                    "Query"
                        | "QueryAsync"
                        | "QueryFirst"
                        | "QueryFirstAsync"
                        | "QueryFirstOrDefault"
                        | "QueryFirstOrDefaultAsync"
                        | "QuerySingle"
                        | "QuerySingleAsync"
                        | "QuerySingleOrDefault"
                        | "QuerySingleOrDefaultAsync"
                        | "Execute"
                        | "ExecuteAsync"
                        | "ExecuteScalar"
                        | "ExecuteScalarAsync"
                ) {
                    if let Some(sql_str) = first_cs_string(inv, s) {
                        for p in sql::table_exits(
                            &sql_str,
                            "dapper",
                            mname,
                            inv.start_position().row + 1,
                        ) {
                            table(u, p);
                        }
                    }
                }
            }
        }
    }
}
