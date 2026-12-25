mod xml;
use crate::analysis::core::traits::ProjectInputs;
use crate::model::*;
use std::collections::HashMap;
use std::{fs, path::Path};
#[derive(Default)]
struct Mappings(HashMap<String, Vec<xml::Statement>>);
impl ProjectInputs for Mappings {
    fn observe(&mut self, root: &Path, path: &Path) -> anyhow::Result<()> {
        if project_input(root, path) {
            if let Ok(raw) = fs::read_to_string(path) {
                if let Some((namespace, mut tables)) = xml::mapper(&raw) {
                    let file = path
                        .strip_prefix(root)?
                        .to_string_lossy()
                        .replace('\\', "/");
                    for p in tables.iter_mut().flat_map(|s| &mut s.exits) {
                        p.file = file.clone();
                    }
                    self.0.entry(namespace).or_default().extend(tables);
                }
            }
        }
        Ok(())
    }
    fn bind(self: Box<Self>, units: &mut [CodeUnit]) {
        let mappers = self.0;
        for u in units.iter_mut().filter(|u| u.stack == "java") {
            u.tables.retain(|t| t.via != "mybatis");
            u.exit_points.retain(|p| p.via != "mybatis");
            for m in &mut u.methods {
                m.tables.retain(|t| t.via != "mybatis");
            }
            for statement in mappers.get(&u.fqn).into_iter().flatten() {
                for t in &statement.tables {
                    if !u.tables.contains(t) {
                        u.tables.push(t.clone());
                    }
                }
                let mut methods = u.methods.iter_mut().filter(|m| m.name == statement.method);
                if let Some(m) = methods.next() {
                    if methods.next().is_none() {
                        m.tables.extend(statement.tables.iter().cloned());
                        u.exit_points.extend(statement.exits.iter().cloned());
                    }
                }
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
        let resolver = crate::analysis::resolve::Resolver::new(units);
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
            u.methods.push(crate::model::Method {
                origin: Some(crate::model::MethodOrigin::Inherited),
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
            u.exit_points.push(crate::analysis::exits::point(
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
        u.exit_points.push(crate::analysis::exits::point(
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

pub(crate) struct MyBatis;
impl crate::analysis::core::traits::FrameworkAnalyzer for MyBatis {
    fn signature_inputs(&self, unit: &CodeUnit, digest: &mut blake3::Hasher) {
        for m in &unit.methods {
            for t in m.tables.iter().filter(|t| t.via == "mybatis") {
                digest.update(m.key().as_bytes());
                digest.update(&[0]);
                digest.update(t.key.as_bytes());
                digest.update(&[0]);
            }
        }
    }

    fn id(&self) -> &'static str {
        "mybatis"
    }
    fn rules(&self) -> &'static [&'static dyn crate::analysis::classify::ClassifyRule] {
        rules::RULES
    }
    fn language(&self) -> &'static str {
        "java"
    }
    fn detect_file(&self, path: &Path) -> bool {
        path.extension().is_some_and(|e| e == "xml")
            && fs::read_to_string(path).is_ok_and(|x| x.contains("<mapper"))
    }
    fn detect(&self, m: &crate::analysis::detect::Manifest) -> bool {
        m.has(&[
            "mybatis",
            "ibatis",
            "@Mapper",
            "@Select",
            "@TableName",
            "@Insert",
            "@Update",
            "@Delete(",
            "<mapper",
            "BaseMapper",
        ])
    }
    fn declaration(&self, decl: tree_sitter::Node, source: &str, u: &mut CodeUnit) {
        use crate::analysis::syntax::{annotations, children};
        for (name, args) in annotations(decl, source) {
            if name == "TableName" {
                super::table(args, u);
            }
        }
        super::entity_arguments(decl, source, u, &["BaseMapper", "IService", "ServiceImpl"]);
        let Some(body) = decl.child_by_field_name("body") else {
            return;
        };
        let methods = children(body)
            .into_iter()
            .filter(|m| matches!(m.kind(), "method_declaration" | "constructor_declaration"));
        for (member, parsed) in methods.zip(&mut u.methods) {
            let ann = annotations(member, source);
            for &(tag, args) in &ann {
                if matches!(tag, "Select" | "Insert" | "Update" | "Delete") {
                    parsed
                        .tables
                        .extend(crate::analysis::sql::references(args, "sql"));
                    u.exit_points.extend(crate::analysis::sql::table_exits(
                        args,
                        "sql",
                        parsed.key(),
                        member.start_position().row + 1,
                    ));
                }
            }
            u.tables.extend(parsed.tables.iter().cloned());
        }
    }
    fn watches(&self, root: &Path, path: &Path) -> bool {
        project_input(root, path)
    }
    fn inputs(&self) -> Option<Box<dyn ProjectInputs>> {
        Some(Box::<Mappings>::default())
    }
    fn prepare_project(&self, units: &mut [CodeUnit]) {
        bind_generic_crud(units)
    }
}

mod rules;

fn project_input(_root: &Path, path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext == "xml")
}
