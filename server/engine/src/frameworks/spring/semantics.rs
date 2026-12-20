//! Spring-specific inference and contract binding.
use super::*;
impl Graph {
    // Require both resolved calls to meet at the very same method. An unrelated
    // DAO call in a sibling method is not evidence of orchestration.
    pub(crate) fn classify_functions(&self, units: &mut [CodeUnit]) {
        let mut matches = Vec::new();
        for (i, controller) in units
            .iter()
            .enumerate()
            .filter(|(_, u)| u.stack == "java" && !u.routes.is_empty())
        {
            for (m, handler) in controller.methods.iter().enumerate() {
                if !controller.routes.iter().any(|r| r.handler == handler.key()) {
                    continue;
                }
                for &(j, method) in self.edges.get(&(i, Some(m))).into_iter().flatten() {
                    let Some(n) = method else { continue };
                    let u = &units[j];
                    if u.signals.interface
                        || !(u.role == Role::Unclassified
                            || u.role.layer() == Some(Layer::Function))
                    {
                        continue;
                    }
                    if self.edges.get(&(j, Some(n))).is_some_and(|edges| {
                        edges
                            .iter()
                            .any(|(k, _)| units[*k].role.layer() == Some(Layer::Foundation))
                    }) {
                        matches.push((j, n));
                    }
                }
            }
        }
        for (j, n) in matches {
            let u = &mut units[j];
            if u.role == Role::Unclassified {
                u.kind = "orchestration".into();
                u.role = Role::Component {
                    layer: Layer::Function,
                };
            }
            if u.signals.function_method.is_none() {
                u.signals.function_method = Some(u.methods[n].key().into());
            }
        }
    }
}
fn crud_operation(name: &str) -> Option<&'static str> {
    if name.starts_with("select")
        || name.starts_with("find")
        || name.starts_with("exists")
        || name.starts_with("get")
        || name == "count"
    {
        Some("SELECT")
    } else if name.starts_with("insert") || name.starts_with("save") {
        Some("INSERT")
    } else if name.starts_with("update") {
        Some("UPDATE")
    } else if name.starts_with("delete") || name.starts_with("remove") {
        Some("DELETE")
    } else {
        None
    }
}

/// Bind generic MyBatis-Plus / Spring Data repository entity tables and
/// inherited CRUD operations (e.g. `BaseMapper<OrderEntity>` + `@TableName`).
pub(crate) fn bind_generic_crud(units: &mut [CodeUnit]) {
    for u in units.iter_mut().filter(|u| u.stack == "java") {
        u.exit_points.retain(|p| p.via != "crud");
        u.methods
            .retain(|m| !m.annotations.iter().any(|a| a == "inherited:crud"));
    }
    let mut repo_tables: HashMap<usize, Vec<String>> = HashMap::new();
    let mut repo_interfaces: std::collections::HashSet<usize> = std::collections::HashSet::new();
    let mut caller_exits: Vec<(usize, String, &'static str, String)> = Vec::new();
    let mut repo_invoked: std::collections::BTreeMap<(usize, String), &'static str> =
        std::collections::BTreeMap::new();
    {
        let resolver = crate::resolve::Resolver::new(units);
        for (i, u) in units.iter().enumerate() {
            if u.stack != "java" || u.signals.entity_types.is_empty() {
                continue;
            }
            if u.signals.interface {
                repo_interfaces.insert(i);
            }
            let mut tables = Vec::new();
            for entity_ty in &u.signals.entity_types {
                if let Some(entity_idx) = resolver.java_type(u, entity_ty) {
                    for t in &units[entity_idx].tables {
                        if !tables.iter().any(|k| k == &t.key) {
                            tables.push(t.key.clone());
                        }
                    }
                }
            }
            if !tables.is_empty() {
                repo_tables.insert(i, tables);
            }
        }
        if repo_tables.is_empty() && repo_interfaces.is_empty() {
            return;
        }
        for (i, u) in units.iter().enumerate() {
            if u.stack != "java" {
                continue;
            }
            for m in &u.methods {
                for call in &m.calls {
                    let Some(receiver) = call.receiver.as_deref() else {
                        continue;
                    };
                    let Some(target_idx) = resolver.symbol(u, receiver) else {
                        continue;
                    };
                    let tables = repo_tables.get(&target_idx);
                    let is_repo_iface = repo_interfaces.contains(&target_idx);
                    if tables.is_none() && !is_repo_iface {
                        continue;
                    }
                    // Explicit methods on the mapper itself (with @Select or XML) are handled directly.
                    if units[target_idx]
                        .methods
                        .iter()
                        .any(|tm| tm.name == call.target)
                    {
                        continue;
                    }
                    let Some(op) = crud_operation(&call.target) else {
                        continue;
                    };
                    if is_repo_iface {
                        repo_invoked
                            .entry((target_idx, call.target.clone()))
                            .or_insert(op);
                    }
                    if let Some(tables) = tables {
                        for table in tables {
                            caller_exits.push((i, m.key().to_owned(), op, table.clone()));
                        }
                    }
                }
            }
        }
    }
    for (repo_idx, tables) in &repo_tables {
        let u = &mut units[*repo_idx];
        for key in tables {
            if !u.tables.iter().any(|t| t.key == *key) {
                u.tables.push(TableRef {
                    key: key.clone(),
                    via: "orm".into(),
                    belong: "primary".into(),
                });
            }
        }
    }
    for ((repo_idx, method_name), op) in repo_invoked {
        let tables = repo_tables.get(&repo_idx).cloned().unwrap_or_default();
        let u = &mut units[repo_idx];
        if !u.methods.iter().any(|m| m.name == method_name) {
            let method_tables: Vec<TableRef> = tables
                .iter()
                .map(|key| TableRef {
                    key: key.clone(),
                    via: "crud".into(),
                    belong: "primary".into(),
                })
                .collect();
            u.methods.push(codial_domain::analysis::Method {
                name: method_name.clone(),
                key: None,
                params: Vec::new(),
                annotations: vec!["inherited:crud".into()],
                calls: Vec::new(),
                visibility: "public".into(),
                returns: None,
                helper: false,
                requests: Vec::new(),
                tables: method_tables,
                doc: None,
                span: None,
                size: None,
                throws: Vec::new(),
                literals: Vec::new(),
            });
        }
        for table in &tables {
            u.exit_points.push(crate::exits::point(
                ExitKind::Table,
                "crud",
                &method_name,
                op,
                Some(table),
                0,
            ));
        }
    }
    for (caller_idx, method_key, op, table) in caller_exits {
        let u = &mut units[caller_idx];
        u.exit_points.push(crate::exits::point(
            ExitKind::Table,
            "crud",
            &method_key,
            op,
            Some(&table),
            0,
        ));
        if let Some(m) = u.methods.iter_mut().find(|m| m.key() == method_key) {
            if !m.tables.iter().any(|t| t.key == table) {
                m.tables.push(TableRef {
                    key: table.clone(),
                    via: "crud".into(),
                    belong: "primary".into(),
                });
            }
        }
        if !u.tables.iter().any(|t| t.key == table) {
            u.tables.push(TableRef {
                key: table,
                via: "crud".into(),
                belong: "primary".into(),
            });
        }
    }
}

pub(crate) fn bind_java_relations(units: &mut [CodeUnit]) {
    let resolver = crate::resolve::Resolver::new(units);
    let mut pairs = Vec::new();
    let mut foundation_calls = Vec::new();
    for (idx, u) in units.iter().enumerate() {
        if u.stack != "java" || u.signals.interface {
            continue;
        }
        for m in &u.methods {
            for call in &m.calls {
                let Some((j, None)) = resolver.call(idx, call) else {
                    continue;
                };
                if units[j].role.layer() == Some(Layer::Foundation) {
                    foundation_calls.push((idx, m.key().to_string(), units[j].id.clone()));
                }
            }
        }
        for parent in &u.signals.super_types {
            let Some(j) = resolver.java_type(u, parent) else {
                continue;
            };
            let contract = &units[j];
            if !contract.signals.interface || idx == j {
                continue;
            }
            let mut methods = std::collections::BTreeMap::new();
            for m in &u.methods {
                if m.visibility != "public" {
                    continue;
                }
                let mut candidates = contract.methods.iter().filter(|c| {
                    c.name == m.name
                        && c.params.len() == m.params.len()
                        && c.params.iter().zip(&m.params).all(|(a, b)| {
                            a.ty == b.ty
                                || (a.ty.rsplit('.').next() == b.ty.rsplit('.').next()
                                    && !(a.ty.contains('.') && b.ty.contains('.')))
                        })
                });
                if let Some(c) = candidates.next() {
                    if candidates.next().is_none() {
                        methods.insert(m.key().to_owned(), c.key().to_owned());
                    }
                }
            }
            pairs.push((
                idx,
                j,
                ServiceContract {
                    unit_id: contract.id.clone(),
                    methods,
                },
            ));
        }
    }
    for u in units.iter_mut() {
        u.signals.service_contracts.clear();
        u.signals.foundation_calls.clear();
    }
    for (idx, key, unit) in foundation_calls {
        let ids = units[idx].signals.foundation_calls.entry(key).or_default();
        if !ids.contains(&unit) {
            ids.push(unit);
        }
    }
    for (idx, _, binding) in pairs {
        units[idx].signals.service_contracts.push(binding);
    }
}
