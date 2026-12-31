//! Extract framework facts. File paths are only used to resolve imports.
use super::super::http::http_request;
use super::vue;
use crate::analysis::syntax::{children, field, literal, nodes, text};
use crate::languages::typescript::{self, typescript_fields};
use crate::model::*;
use std::collections::{HashMap, HashSet};
use tree_sitter::Node;

fn client_base<'a>(call: Node<'_>, src: &'a str) -> Option<&'a str> {
    let options = call.child_by_field_name("arguments")?.named_child(0)?;
    let pair = children(options)
        .into_iter()
        .find(|p| p.kind() == "pair" && literal(field(*p, "key", src)) == "baseURL")?;
    let value = pair.child_by_field_name("value")?;
    match value.kind() {
        "string" => Some(literal(text(value, src))),
        "identifier" => typescript::constant(call, text(value, src), src),
        _ => None,
    }
}

use crate::analysis::syntax::named_function;
fn scope<'a>(mut n: Node<'_>, src: &'a str) -> &'a str {
    while let Some(p) = n.parent() {
        if named_function(p) {
            return match p.kind() {
                "arrow_function" | "function_expression" => match p.parent() {
                    Some(d) if d.kind() == "pair" => field(d, "key", src),
                    Some(d) => field(d, "name", src),
                    _ => "",
                },
                _ => field(p, "name", src),
            };
        }
        n = p;
    }
    ""
}

pub(crate) fn record(list: &mut Vec<String>, name: &str) {
    if !list.iter().any(|s| s == name) {
        list.push(name.into());
    }
}

pub(crate) fn jsx_routes(root: Node<'_>, src: &str, u: &mut CodeUnit) {
    let Some(tag) = u
        .signals
        .imports
        .iter()
        .find(|i| {
            matches!(i.source.as_str(), "react-router" | "react-router-dom")
                && i.imported == "Route"
        })
        .map(|i| i.local.clone())
    else {
        return;
    };
    for n in nodes(root).filter(|n| {
        matches!(n.kind(), "jsx_opening_element" | "jsx_self_closing_element")
            && field(*n, "name", src) == tag
    }) {
        let (mut path, mut target) = (None, None);
        for prop in children(n)
            .into_iter()
            .filter(|p| p.kind() == "jsx_attribute")
        {
            let (Some(key), Some(val)) = (prop.named_child(0), prop.named_child(1)) else {
                continue;
            };
            match text(key, src) {
                "path" if val.kind() == "string" => path = Some(literal(text(val, src))),
                "element" | "Component" | "component" => {
                    target = nodes(val)
                        .find(|v| v.kind() == "identifier")
                        .map(|v| text(v, src))
                }
                _ => (),
            }
        }
        if let (Some(path), Some(name)) = (path, target) {
            if path.starts_with('/') {
                super::common::frontend_route(u, path.to_string(), name);
            }
        }
    }
}

fn jsx(n: Node<'_>, src: &str, u: &mut CodeUnit, facts: &mut FrontendFacts) {
    let tag = field(n, "name", src);
    facts.component = true;
    if facts.contracts.is_empty() {
        let mut current = n;
        while let Some(parent) = current.parent() {
            if named_function(parent) {
                if parent.child_by_field_name("parameter").is_some()
                    || parent
                        .child_by_field_name("parameters")
                        .is_some_and(|p| p.named_child_count() > 0)
                {
                    record(&mut facts.contracts, "props");
                }
                break;
            }
            current = parent;
        }
    }
    let imported = u.signals.imports.iter().any(|b| b.local == tag);
    if imported {
        record(&mut u.signals.rendered, tag);
    }
    for attr in children(n)
        .into_iter()
        .filter(|c| c.kind() == "jsx_attribute")
    {
        let Some(key) = attr.named_child(0) else {
            continue;
        };
        if !attr
            .named_child(1)
            .is_some_and(|v| v.kind() == "jsx_expression")
        {
            continue;
        }
        if text(key, src)
            .strip_prefix("on")
            .is_some_and(|s| s.starts_with(char::is_uppercase))
        {
            if imported {
                record(&mut facts.event_children, tag);
            }
            if let Some(callback) = attr
                .named_child(1)
                .and_then(|v| v.named_child(0))
                .filter(|v| v.kind() == "identifier")
            {
                let name = text(callback, src);
                if u.signals.imports.iter().any(|i| i.local == name) {
                    u.signals.setup_calls.push(Call {
                        trigger: None,
                        target: name.into(),
                        local: true,
                        owner: None,
                        receiver: None,
                        argument_types: vec![],
                        resolution: None,
                        resolved_method_id: None,
                        candidates: Vec::new(),
                        reason: None,
                        line: None,
                    });
                }
            }
        } else if imported {
            record(&mut facts.bound_children, tag);
        }
    }
}

fn store_actions(n: Node<'_>, src: &str, facts: &mut FrontendFacts) {
    let Some(args) = n.child_by_field_name("arguments") else {
        return;
    };
    for arg in children(args) {
        let setup = matches!(arg.kind(), "arrow_function" | "function_expression");
        let bodies: Vec<_> = if setup {
            nodes(arg)
                .filter(|v| {
                    v.kind() == "object"
                        && v.parent().is_some_and(|p| p.kind() == "return_statement")
                })
                .collect()
        } else {
            children(arg)
                .into_iter()
                .filter(|p| literal(field(*p, "key", src)) == "actions")
                .filter_map(|p| p.child_by_field_name("value"))
                .collect()
        };
        for body in bodies {
            for prop in children(body) {
                let key = match prop.kind() {
                    "method_definition" => field(prop, "name", src),
                    "pair" => field(prop, "key", src),
                    "shorthand_property_identifier" => text(prop, src),
                    _ => continue,
                };
                record(&mut facts.store_actions, literal(key));
            }
        }
    }
}

#[derive(Default)]
struct Bindings<'a> {
    globals: HashMap<&'a str, &'a str>,
    local: HashSet<&'a str>,
    clients: HashSet<&'a str>,
    routers: HashSet<&'a str>,
    navigate: HashSet<&'a str>,
}

impl<'a> Bindings<'a> {
    fn canonical<'b>(&'b self, name: &'b str) -> &'b str {
        if let Some(alias) = self.globals.get(name) {
            return alias;
        }
        if self.local.contains(name) {
            return "";
        }
        name
    }
    fn new(root: Node<'_>, src: &'a str, imports: &'a [Import]) -> Self {
        let mut b = Self::default();
        for i in imports {
            b.local.insert(&i.local);
            match i.source.as_str() {
                "axios" | "ky" | "ofetch" => {
                    b.clients.insert(&i.local);
                }
                "vue" | "vue-router" | "pinia" | "react" | "react-router" | "react-router-dom"
                | "react-redux" | "redux" | "@reduxjs/toolkit" => {
                    b.globals.insert(&i.local, &i.imported);
                }
                "zustand" | "zustand/vanilla" | "zustand/traditional" => {
                    let mapped = match i.imported.as_str() {
                        "create" | "default" => "zustand_create",
                        "createStore" => "zustand_createStore",
                        other => other,
                    };
                    b.globals.insert(&i.local, mapped);
                }
                _ => (),
            }
        }
        for n in nodes(root)
            .filter(|n| matches!(n.kind(), "function_declaration" | "variable_declarator"))
        {
            b.local.insert(field(n, "name", src));
        }
        for n in nodes(root).filter(|n| n.kind() == "variable_declarator") {
            let Some(value) = n
                .child_by_field_name("value")
                .filter(|v| v.kind() == "call_expression")
            else {
                continue;
            };
            let callee = field(value, "function", src);
            let name = field(n, "name", src);
            match b.canonical(callee) {
                "useRouter" | "createRouter" => {
                    b.routers.insert(name);
                }
                "useNavigate" | "useDispatch" => {
                    b.navigate.insert(name);
                }
                _ if b.client_factory(callee) => {
                    b.clients.insert(name);
                }
                _ => (),
            }
        }
        b
    }
    fn client(&self, name: &str) -> bool {
        self.clients.contains(name) || matches!(self.canonical(name), "axios" | "ky" | "ofetch")
    }
    fn client_factory(&self, name: &str) -> bool {
        name.strip_suffix(".create")
            .is_some_and(|obj| self.client(obj))
    }
    fn navigation(&self, name: &str) -> bool {
        self.navigate.contains(name)
            || name.rsplit_once('.').is_some_and(|(obj, action)| {
                matches!(action, "push" | "replace" | "go" | "back" | "forward")
                    && (self.routers.contains(obj)
                        || matches!(obj, "this.$router" | "$router" | "useRouter()"))
            })
    }
    fn http(&self, n: Node<'_>, name: &str, src: &str, imports: &[Import]) -> Option<RequestSite> {
        let (obj, action) = name
            .rsplit_once('.')
            .map(|(obj, action)| (obj.trim_end(), action.trim_start()))
            .unwrap_or(("", name));
        let obj = obj.strip_prefix("await ").unwrap_or(obj).trim();
        let canonical = if self.client(name) {
            "axios"
        } else if matches!(name, "window.fetch" | "globalThis.fetch") {
            "fetch"
        } else {
            self.canonical(name)
        };
        let known = matches!(canonical, "fetch" | "axios" | "useFetch")
            || (self.client(obj)
                && matches!(
                    action,
                    "get" | "post" | "put" | "patch" | "delete" | "head" | "options" | "request"
                ));
        // Resolve imported receivers against an actual client factory in
        // the exporting module. Never assume a local Map.get is HTTP.
        let receiver = if obj.is_empty() { name } else { obj };
        let binding = if !known && self.local.contains(receiver) {
            imports
                .iter()
                .find(|i| {
                    i.local == receiver
                        && (i.source.starts_with(['.', '@', '/', '~'])
                            || i.source.starts_with("src/"))
                })?;
            Some(receiver.to_owned())
        } else {
            None
        };
        if !known && binding.is_none() && (obj.is_empty() || obj.contains('.') || obj == "this") {
            return None;
        }
        let req = http_request(
            n,
            if action == "request" || (binding.is_some() && obj.is_empty()) {
                "axios"
            } else {
                canonical
            },
            src,
        );
        (known || req.is_some()).then(|| RequestSite {
            method: scope(n, src).into(),
            client: self.clients.contains(receiver).then(|| receiver.to_owned()),
            binding,
            line: n.start_position().row + 1,
            operation: req.as_ref().map(|r| r.method.clone()).unwrap_or_else(|| {
                if matches!(
                    action,
                    "get" | "post" | "put" | "patch" | "delete" | "options" | "head"
                ) {
                    action.to_uppercase()
                } else {
                    "UNKNOWN".into()
                }
            }),
            endpoint: req,
        })
    }
}

pub(crate) fn directive_effects(
    script: Node<'_>,
    source: &str,
    imports: &[Import],
    root: Node<'_>,
    expressions: &str,
    f: &mut FrontendFacts,
) {
    let b = Bindings::new(script, source, imports);
    for node in nodes(root).filter(|v| v.kind() == "call_expression") {
        let name = field(node, "function", expressions);
        if b.navigation(name) {
            record(&mut f.navigation, "");
        }
        if let Some(req) = b.http(node, name, expressions, imports) {
            f.requests.push(req);
        }
        store_mutation(f, node, name, expressions);
    }
}

fn store_mutation(f: &mut FrontendFacts, node: Node<'_>, name: &str, src: &str) {
    if let Some((obj, "$patch" | "$reset")) = name.rsplit_once('.') {
        f.writes.push(StoreWrite {
            binding: obj.into(),
            method: scope(node, src).into(),
        });
    }
}

pub(crate) fn analyse(root: Node<'_>, src: &str, u: &mut CodeUnit, f: &mut FrontendFacts) {
    let mut router = !u.routes.is_empty();
    let (
        mut bootstrap,
        mut mounted,
        mut guard,
        mut store,
        mut state,
        mut client,
        mut hook,
        mut data,
        mut executable,
    ) = Default::default();
    let bindings = Bindings::new(root, src, &u.signals.imports);
    for n in nodes(root) {
        match n.kind() {
            "interface_declaration" | "type_alias_declaration" => data = true,
            "variable_declarator"
            | "expression_statement"
            | "function_declaration"
            | "class_declaration" => executable = true,
            "return_statement" if n.named_child(0).is_some_and(|v| v.kind() == "object") => {
                hook = true
            }
            "assignment_expression" | "augmented_assignment_expression" | "update_expression" => {
                let lhs = field(
                    n,
                    if n.kind() == "update_expression" {
                        "argument"
                    } else {
                        "left"
                    },
                    src,
                );
                if let Some((obj, _)) = lhs.split_once('.') {
                    f.writes.push(StoreWrite {
                        binding: obj.into(),
                        method: scope(n, src).into(),
                    });
                }
            }
            "call_expression" => {
                let name = field(n, "function", src);
                let callee = bindings.canonical(name);
                if let Some((storage, op)) = name
                    .strip_prefix("window.")
                    .or_else(|| name.strip_prefix("globalThis."))
                    .unwrap_or(name)
                    .split_once('.')
                {
                    let is_web_storage = matches!(storage, "localStorage" | "sessionStorage")
                        && matches!(op, "getItem" | "setItem" | "removeItem" | "clear");
                    let is_indexed_db =
                        storage == "indexedDB" && matches!(op, "open" | "deleteDatabase");
                    if (is_web_storage || is_indexed_db)
                        && (!bindings.local.contains(storage)
                            || name.starts_with("window.")
                            || name.starts_with("globalThis."))
                    {
                        let key = n
                            .child_by_field_name("arguments")
                            .and_then(|a| a.named_child(0))
                            .filter(|v| v.kind() == "string")
                            .map(|v| literal(text(v, src)));
                        u.exit_points.push(crate::analysis::exits::point(
                            ExitKind::Storage,
                            storage,
                            scope(n, src),
                            op,
                            key,
                            n.start_position().row + 1,
                        ));
                    }
                }
                match callee {
                    "createApp" | "createSSRApp" => bootstrap = true,
                    "createRouter" | "createBrowserRouter" | "createHashRouter" => router = true,
                    "defineStore" => {
                        store = true;
                        state |= vue::state_only(n, src);
                        store_actions(n, src, f);
                    }
                    "configureStore"
                    | "createSlice"
                    | "createStore"
                    | "legacy_createStore"
                    | "zustand_create"
                    | "zustand_createStore" => store = true,
                    "onMounted" | "onBeforeMount" | "watchEffect" | "useEffect" | "watch" => {
                        hook = true;
                        if let Some(callback) = n
                            .child_by_field_name("arguments")
                            .and_then(|args| args.named_child(usize::from(callee == "watch")))
                            .filter(|v| v.kind() == "identifier" || v.kind() == "member_expression")
                        {
                            let handler = text(callback, src);
                            let (owner, target) = handler.rsplit_once('.').unwrap_or(("", handler));
                            let call = Call {
                                trigger: Some(callee.into()),
                                target: target.to_owned(),
                                owner: (!owner.is_empty()).then(|| owner.into()),
                                local: owner.is_empty(),
                                receiver: None,
                                argument_types: vec![],
                                resolution: None,
                                resolved_method_id: None,
                                candidates: Vec::new(),
                                reason: None,
                                line: Some(callback.start_position().row + 1),
                            };
                            let name = scope(n, src);
                            if let Some(m) = u.methods.iter_mut().find(|m| m.name == name) {
                                m.calls.push(call);
                            } else {
                                u.signals.setup_calls.push(call);
                            }
                        }
                    }
                    "defineProps" | "defineEmits" | "defineModel" => {
                        record(&mut f.contracts, callee)
                    }
                    "ref" | "reactive" | "computed" | "useState" => hook = true,
                    _ => (),
                }
                mounted |= name.ends_with(".mount");
                guard |= matches!(
                    name.rsplit_once('.'),
                    Some((_, "beforeEach" | "beforeResolve" | "afterEach"))
                );
                if bindings.client_factory(name) {
                    client = true;
                    if let Some(parent) = n.parent() {
                        let export = match parent.kind() {
                            "variable_declarator" => Some(field(parent, "name", src)),
                            "export_statement" => Some("default"),
                            _ => None,
                        };
                        if let Some(key) = export {
                            record(&mut f.http_clients, key);
                            if let Some(base) = client_base(n, src) {
                                f.client_bases.insert(key.to_owned(), base.to_owned());
                            }
                        }
                    }
                }
                store_mutation(f, n, name, src);
                if bindings.navigation(name) {
                    record(&mut f.navigation, scope(n, src));
                }
                if let Some(req) = bindings.http(n, name, src, &u.signals.imports) {
                    f.requests.push(req);
                }
            }
            _ => (),
        }
    }
    if client {
        // Exported wrappers in an HTTP client module (e.g. `export const request = createRequest(instance)`
        // or `export function request(...)`) act as client bindings for downstream API modules.
        for export in children(root)
            .into_iter()
            .filter(|n| n.kind() == "export_statement")
        {
            if let Some(decl) = export.child_by_field_name("declaration") {
                match decl.kind() {
                    "lexical_declaration" | "variable_declaration" => {
                        for v in children(decl)
                            .into_iter()
                            .filter(|c| c.kind() == "variable_declarator")
                        {
                            let k = field(v, "name", src);
                            if !k.is_empty() {
                                record(&mut f.http_clients, k);
                            }
                        }
                    }
                    "function_declaration" => {
                        let k = field(decl, "name", src);
                        if !k.is_empty() {
                            record(&mut f.http_clients, k);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    let direct = f.requests.iter().any(|site| site.binding.is_none());
    if u.stack == "react" && !router {
        for n in nodes(root)
            .filter(|n| matches!(n.kind(), "jsx_opening_element" | "jsx_self_closing_element"))
        {
            jsx(n, src, u, f);
        }
    }
    if !f.component {
        u.fields = typescript_fields(root, src);
    }
    u.declaration_kind = if f.component {
        "component".into()
    } else if !u.fields.is_empty() && u.methods.is_empty() {
        "interface".into()
    } else {
        "module".into()
    };
    u.kind = if router {
        f.component = false;
        "router"
    } else if bootstrap && mounted {
        f.component = false;
        "bootstrap"
    } else if f.component {
        "component"
    } else if guard {
        "guard"
    } else if store {
        if state && !direct {
            "state-store"
        } else {
            "store"
        }
    } else if client || direct {
        "api"
    } else if !u.exit_points.is_empty() && !hook {
        "storage"
    } else if data && !executable {
        "dto"
    } else if hook {
        "composable"
    } else if !executable && !u.signals.reexports.is_empty() {
        "barrel"
    } else {
        "support"
    }
    .into();
}
