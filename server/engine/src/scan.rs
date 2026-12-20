use crate::syntax::Parsers;
use anyhow::{ensure, Result};
use codial_domain::{analysis::*, workspace::ProjectId};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::Path,
};
use walkdir::WalkDir;

pub fn source_files(root: &Path) -> impl Iterator<Item = walkdir::Result<walkdir::DirEntry>> {
    WalkDir::new(root)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|e| {
            e.depth() == 0
                || !matches!(
                    e.file_name().to_str(),
                    Some(
                        ".git"
                            | "node_modules"
                            | "target"
                            | "dist"
                            | "build"
                            | "codial"
                            | ".codial"
                            | ".idea"
                            | ".gradle"
                            | "venv"
                            | ".venv"
                            | "__pycache__"
                            | ".pytest_cache"
                            | ".mypy_cache"
                            | ".ruff_cache"
                            | ".next"
                            | "coverage"
                    )
                )
        })
}

pub fn detect_stacks(root: &Path) -> Result<Vec<String>> {
    let mut stacks = std::collections::BTreeSet::new();
    let mut shared = false;
    for entry in source_files(root) {
        let entry = entry?;
        if !entry.file_type().is_file() {
            continue;
        }
        if let Some(ext) = entry.path().extension().and_then(|v| v.to_str()) {
            if matches!(ext, "ts" | "js") {
                shared = true
            } else if let Some(stack) = crate::registry::stack(ext, false) {
                stacks.insert(stack);
            }
        }
    }
    if shared && !stacks.contains("react") {
        stacks.insert("vue");
    }
    ensure!(
        !stacks.is_empty(),
        "没有识别到 Java、Vue、React 或 Python 源文件"
    );
    Ok(stacks.into_iter().map(str::to_owned).collect())
}

use codial_domain::workspace::ProfileSelection;
fn generic(unit: &mut CodeUnit) {
    unit.exit_points.clear();
    unit.routes.clear();
    unit.signals.python = None;
    unit.signals.proxy_ports.clear();
    unit.signals.route_templates.clear();
    unit.signals.path_defaults.clear();
    unit.tables.clear();
    unit.requests.clear();
    for m in &mut unit.methods {
        m.requests.clear();
        m.tables.clear();
    }
    if matches!(unit.stack.as_str(), "vue" | "react") {
        unit.signals.frontend = None;
        unit.signals.rendered.clear();
        unit.signals.setup_calls.clear();
        if unit.kind != "dto" {
            unit.kind = "support".into();
            unit.role = Role::Support;
        }
        return;
    }
    let (kind, role) = generic_role(unit);
    unit.kind = kind.into();
    unit.role = role;
}
fn generic_role(unit: &CodeUnit) -> (&'static str, Role) {
    if !unit.fields.is_empty() && unit.methods.is_empty() && unit.signals.annotations.is_empty() {
        ("dto", Role::Data)
    } else if !unit.methods.is_empty() {
        ("support", Role::Support)
    } else {
        ("support", Role::Unclassified)
    }
}

pub type UnitCache = HashMap<String, CodeUnit>;
pub use crate::pipeline::cache::{current as cache_current, PARSER_VERSION};

pub fn project(id: &str, root: &Path, stacks: &[String]) -> Result<Analysis> {
    cached_project(id, root, stacks, UnitCache::new())
}

pub fn cached_project(
    id: &str,
    root: &Path,
    stacks: &[String],
    cached: UnitCache,
) -> Result<Analysis> {
    scan_selected(id, root, stacks, cached, &ProfileSelection::default(), &[])
}

pub fn scan_selected(
    id: &str,
    root: &Path,
    stacks: &[String],
    cached: UnitCache,
    profiles: &ProfileSelection,
    selected: &[String],
) -> Result<Analysis> {
    scan_inner(id, root, stacks, cached, profiles, selected, None)
}

/// Production entry point. The projection cache is needed only for unselected stacks.
/// Full scans cannot accidentally promote a previous graph to source evidence.
pub fn indexed_project(
    id: &str,
    root: &Path,
    stacks: &[String],
    profiles: &ProfileSelection,
    selected: &[String],
    preserved: UnitCache,
    index: &mut ProjectIndex,
) -> Result<Analysis> {
    scan_inner(id, root, stacks, preserved, profiles, selected, Some(index))
}

fn scan_inner(
    id: &str,
    root: &Path,
    stacks: &[String],
    cached: UnitCache,
    profiles: &ProfileSelection,
    selected: &[String],
    mut index: Option<&mut ProjectIndex>,
) -> Result<Analysis> {
    ensure!(
        root.is_dir(),
        "Project directory unavailable: {}",
        root.display()
    );
    let mut result = Analysis::default();
    let mut files = HashMap::<String, Vec<CodeUnit>>::new();
    for unit in cached
        .into_values()
        .filter(|u| index.is_none() || (!selected.is_empty() && !selected.contains(&u.stack)))
    {
        files.entry(unit.file.clone()).or_default().push(unit);
    }
    let mut previous = std::collections::BTreeMap::new();
    if let Some(cache) = index.as_deref_mut() {
        cache.hits = 0;
        cache.reparsed.clear();
        previous = std::mem::take(&mut cache.files);
        if !selected.is_empty() {
            let (keep, scan) = previous
                .into_iter()
                .partition::<std::collections::BTreeMap<_, _>, _>(|(_, facts)| {
                    facts.declarations.first().is_some_and(|u| {
                        !selected.contains(&u.stack)
                            && (stacks.is_empty() || stacks.contains(&u.stack))
                    })
                });
            for facts in keep.values() {
                result.parse_issues.extend(facts.diagnostics.clone());
            }
            cache.files = keep;
            previous = scan;
        }
    }
    let mut parsers = Parsers::new()?;
    let mut ports = HashSet::new();
    let mut ids = HashSet::new();
    let mut mappers: HashMap<String, Vec<crate::sql::Statement>> = HashMap::new();
    let use_react = if stacks.is_empty() {
        let detected = detect_stacks(root).unwrap_or_default();
        detected.iter().any(|s| s == "react") && !detected.iter().any(|s| s == "vue")
    } else {
        stacks.iter().any(|s| s == "react") && !stacks.iter().any(|s| s == "vue")
    };
    for entry in source_files(root) {
        let entry = entry?;
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        if profiles.enhanced("java")
            && (selected.is_empty() || selected.iter().any(|s| s == "java"))
            && (stacks.is_empty() || stacks.iter().any(|s| s == "java"))
            && matches!(
                entry.file_name().to_str(),
                Some("application.yml" | "application.yaml" | "application.properties")
            )
            && path
                .parent()
                .is_some_and(|p| p == root || p.ends_with("src/main/resources"))
        {
            if let Some(port) = fs::read_to_string(path)
                .ok()
                .and_then(|src| crate::syntax::spring_port(&src))
            {
                ports.insert(port);
            }
            continue;
        }
        if path.extension().is_some_and(|ext| ext == "xml")
            && profiles.enhanced("java")
            && (stacks.is_empty() || stacks.iter().any(|s| s == "java"))
            && (selected.is_empty() || selected.iter().any(|s| s == "java"))
        {
            if let Ok(raw) = fs::read_to_string(path) {
                if let Some((namespace, mut tables)) = crate::sql::mapper(&raw) {
                    let file = path
                        .strip_prefix(root)?
                        .to_string_lossy()
                        .replace('\\', "/");
                    for p in tables.iter_mut().flat_map(|s| &mut s.exits) {
                        p.file = file.clone();
                    }
                    mappers.entry(namespace).or_default().extend(tables);
                }
            }
            continue;
        }
        let Some(stack) = path
            .extension()
            .and_then(|v| v.to_str())
            .and_then(|ext| crate::registry::stack(ext, use_react))
        else {
            continue;
        };
        if !stacks.is_empty() && !stacks.iter().any(|s| s == stack) {
            continue;
        }
        let file = path
            .strip_prefix(root)?
            .to_string_lossy()
            .replace('\\', "/");
        if file.ends_with(".d.ts") || file.ends_with(".min.js") {
            continue;
        }
        if !selected.is_empty() && !selected.iter().any(|s| s == stack) {
            continue;
        }
        let source = match fs::read_to_string(path) {
            Ok(s) => s,
            Err(err) => {
                result.parse_issues.push(ParseIssue {
                    project_id: ProjectId(id.into()),
                    file,
                    language: stack.into(),
                    stage: "read".into(),
                    reason: err.to_string(),
                });
                continue;
            }
        };
        // 解析规则升级时同步增加版本，避免复用旧结构。
        let enhanced = profiles.enhanced(stack);
        let hash = crate::pipeline::cache::key(stack, enhanced, &source);
        let issue_start = result.parse_issues.len();
        let raw = previous.remove(&file);
        let valid = |group: &Vec<CodeUnit>| {
            !group.is_empty()
                && group.iter().all(|u| {
                    u.source_hash == hash
                        && u.stack == stack
                        && u.file == file
                        && u.project_id.0 == id
                        && u.signals.file_unit_count.unwrap_or(1) == group.len()
                })
        };
        let mut parsed = Vec::new();
        if let Some(hit) = raw.filter(|f| {
            valid(&f.declarations)
                && f.diagnostics
                    .iter()
                    .all(|d| d.file == file && d.project_id.0 == id && d.language == stack)
        }) {
            result.reused += hit.declarations.len();
            result.parse_issues.extend(hit.diagnostics);
            parsed = hit.declarations;
        } else if let Some(hit) = files.remove(&file).filter(valid) {
            result.reused += hit.len();
            parsed = hit;
        } else {
            if let Some(cache) = index.as_deref_mut() {
                cache.reparsed.insert(file.clone());
            }
            let name = path.file_stem().unwrap_or_default().to_string_lossy();
            let mut fqn = file.rsplit_once('.').unwrap().0.to_owned();
            if stack == "python" {
                fqn = fqn.replace('/', ".");
            }
            let language = match path.extension().and_then(|v| v.to_str()) {
                Some("java") => "java",
                Some("py") => "python",
                Some("ts" | "tsx" | "vue") => "typescript",
                Some("js" | "jsx") => "javascript",
                _ => match stack {
                    "vue" | "react" => "typescript",
                    other => other,
                },
            };
            let mut unit = CodeUnit {
                id: format!("{id}:{stack}:{fqn}"),
                project_id: ProjectId(id.into()),
                language: language.into(),
                file,
                fqn,
                symbol: name.into_owned(),
                stack: stack.into(),
                declaration_kind: if stack == "python" {
                    "module".into()
                } else {
                    "class".into()
                },
                modifiers: vec![],
                attributes: vec![],
                role: Role::Unclassified,
                kind: "support".into(),
                methods: vec![],
                routes: vec![],
                fields: vec![],
                signals: Signals::default(),
                exit_points: vec![],
                source_hash: hash,
                referenced_symbols: vec![],
                requests: vec![],
                tables: vec![],
                doc: None,
                span: None,
            };
            match parsers.parse(&source, &mut unit, &mut parsed) {
                Ok(Some(reason)) => result.parse_issues.push(ParseIssue {
                    project_id: ProjectId(id.into()),
                    file: unit.file.clone(),
                    language: stack.into(),
                    stage: "syntax".into(),
                    reason,
                }),
                Ok(None) => {}
                Err(err) => {
                    result.parse_issues.push(ParseIssue {
                        project_id: ProjectId(id.into()),
                        file: unit.file.clone(),
                        language: stack.into(),
                        stage: "parse".into(),
                        reason: err.to_string(),
                    });
                    continue;
                }
            }
            parsed.insert(0, unit);
            let count = parsed.len();
            for unit in &mut parsed {
                unit.signals.file_unit_count = (count > 1).then_some(count);
                if !enhanced {
                    generic(unit);
                } else if stack == "java"
                    && unit.role == Role::Unclassified
                    && generic_role(unit).1 == Role::Data
                {
                    unit.kind = "dto".into();
                    unit.role = Role::Data;
                }
            }
        }
        if let Some(cache) = index.as_deref_mut() {
            cache.files.insert(
                parsed[0].file.clone(),
                FileFacts {
                    declarations: parsed.clone(),
                    diagnostics: result.parse_issues[issue_start..].to_vec(),
                },
            );
        }
        for mut unit in parsed {
            if stack == "java" {
                unit.id = format!("{id}:java:{}", unit.fqn);
                unit.signals.function_method = None;
                if unit.kind == "orchestration" {
                    unit.kind = "support".into();
                    unit.role = Role::Unclassified;
                }
            }
            if !ids.insert(unit.id.clone()) {
                unit.id = format!("{}${}", unit.id, unit.file);
                ids.insert(unit.id.clone());
            }
            result.units.push(unit);
        }
    }
    for u in &mut result.units {
        if u.stack == "java" {
            u.signals.server_port = if ports.len() == 1
                && u.signals
                    .annotations
                    .iter()
                    .any(|a| a == "SpringBootApplication")
            {
                ports.iter().next().copied()
            } else {
                None
            };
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
    if !selected.is_empty() {
        for unit in files.into_values().flatten().filter(|u| {
            !selected.contains(&u.stack) && (stacks.is_empty() || stacks.contains(&u.stack))
        }) {
            result.reused += 1;
            result.units.push(unit);
        }
    }
    sort_units(&mut result.units);
    crate::pipeline::analyze(&mut result, index);
    Ok(result)
}

// HashMap iteration order must not affect duplicate entry IDs or project signatures.
pub fn sort_units(units: &mut [CodeUnit]) {
    units.sort_by(|a, b| a.file.cmp(&b.file).then_with(|| a.id.cmp(&b.id)));
}

pub fn rebuild(units: Vec<CodeUnit>, methods: &HashMap<String, Layer>) -> Analysis {
    let mut result = Analysis {
        units,
        ..Default::default()
    };
    crate::pipeline::project(&mut result, methods);
    result
}

pub use crate::pipeline::signature::{signature, GRAPH_REVISION};

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn field_cycles_remain_references_without_calls() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        fs::write(
            tmp.path().join("OrderController.java"),
            r#"@RestController @RequestMapping("/api")
            class OrderController { OrderService service; @GetMapping("/orders") public List<Order> list() {} }"#,
        )?;
        fs::write(
            tmp.path().join("OrderService.java"),
            "@Service class OrderService { OrderRepo repo; }",
        )?;
        fs::write(
            tmp.path().join("OrderRepo.java"),
            "@Repository class OrderRepo { OrderService service; }",
        )?;
        let a = project("demo", tmp.path(), &[])?;
        assert_eq!(a.chains[0].path, "/api/orders");
        assert_eq!(a.chains[0].layers.len(), 1);
        assert!(a.chains[0].method_edges.is_empty());
        assert!(a.links.len() >= 3);
        Ok(())
    }

    #[test]
    fn routes_to_lazy_vue_page() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        fs::create_dir(tmp.path().join("views"))?;
        fs::write(
            tmp.path().join("views/Orders.vue"),
            "<script setup>function load() {}</script>",
        )?;
        fs::write(tmp.path().join("router.ts"), "createRouter({ routes: [{path:'/orders',component:()=>import('./views/Orders.vue')}] })")?;
        let a = project("ui", tmp.path(), &[])?;
        assert_eq!(a.chains[0].layers[1].layer, Layer::Function);
        Ok(())
    }
}

#[cfg(test)]
mod integration {
    use super::*;
    #[test]
    fn independent_spring_handlers_and_private_calls() -> Result<()> {
        let dir = tempfile::tempdir()?;
        fs::write(
            dir.path().join("OrderController.java"),
            r#"
            @RestController @RequestMapping(path={"/v1","/v2"}) class OrderController {
                AService a; BService b;
                // @GetMapping("/not-a-route") void wrong(){}
                @GetMapping("/a") public String list(@RequestParam int page){ return a.get(page); }
                @RequestMapping(method=RequestMethod.POST,value="/b")
                public void save(){ helper(); }
                private void helper(){this.b.save();}
            }
        "#,
        )?;
        fs::write(
            dir.path().join("AService.java"),
            "@Service class AService { public String get(int page){return null;} }",
        )?;
        fs::write(
            dir.path().join("BService.java"),
            "@Service class BService {Mapper mapper; public void save(){mapper.insert();}}",
        )?;
        fs::write(
            dir.path().join("Mapper.java"),
            "@Mapper interface Mapper extends BaseMapper<Order> {void insert();}",
        )?;
        let result = project("p", dir.path(), &[])?;
        assert_eq!(result.chains.len(), 4);
        let first = &result.chains[0];
        assert_eq!(first.layers.len(), 2);
        assert_eq!(first.layers[1].method.as_ref().unwrap().name, "get");
        assert_eq!(first.layers[1].file, "AService.java");
        let second = &result.chains[2];
        assert_eq!(second.method, "POST");
        assert_eq!(second.layers.len(), 3);
        assert_eq!(second.layers[1].file, "BService.java");
        assert_eq!(second.layers[2].layer, Layer::Foundation);
        assert_eq!(second.method_edges.len(), 3);
        let controller = result
            .units
            .iter()
            .find(|u| u.kind == "controller")
            .unwrap();
        assert_eq!(controller.methods[0].params[0].ty, "int");
        assert!(controller.methods[2].helper);
        Ok(())
    }
    #[test]
    fn file_cache_invalidates_on_changes_and_deletions() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let f = dir.path().join("order.py");
        fs::write(&f, "@app.get('/a')\ndef get_order():\n    pass\n")?;
        let first = project("p", dir.path(), &[])?;
        assert_eq!(first.entries[0].route.path, "/a");
        let cache = |a: Analysis| {
            a.units
                .into_iter()
                .map(|u| (u.file.clone(), u))
                .collect::<UnitCache>()
        };
        let second = cached_project("p", dir.path(), &[], cache(first))?;
        assert_eq!(second.reused, 1);
        fs::write(&f, "@app.get('/b')\ndef get_order():\n    pass\n")?;
        let third = cached_project("p", dir.path(), &[], cache(second))?;
        assert_eq!(third.reused, 0);
        assert_eq!(third.entries[0].route.path, "/b");
        fs::remove_file(f)?;
        let fourth = cached_project("p", dir.path(), &[], cache(third))?;
        assert!(fourth.entries.is_empty());
        Ok(())
    }
    #[test]
    fn tsx_and_vue_routes_are_isolated() -> Result<()> {
        let dir = tempfile::tempdir()?;
        fs::create_dir(dir.path().join("pages"))?;
        fs::write(
            dir.path().join("pages/Page.tsx"),
            "export function Page(){return <main/>}",
        )?;
        fs::write(dir.path().join("router.tsx"),"import Page from './pages/Page'; createBrowserRouter([{path:'/home',element:<Page/>}])")?;
        fs::write(
            dir.path().join("pages/Page.vue"),
            "<script setup lang='ts'>const save = (order: Order) => api.save(order)</script>",
        )?;
        fs::write(dir.path().join("router.ts"),"import Home from './pages/Page.vue'; createRouter({routes:[{path:'/vue',component:Home}]})")?;
        let result = project("p", dir.path(), &[])?;
        assert_eq!(result.chains.len(), 2);
        for c in &result.chains {
            assert_eq!(c.layers.len(), 2);
            assert!(c.layers[1]
                .file
                .ends_with(if c.stack == "vue" { "vue" } else { "tsx" }));
        }
        Ok(())
    }
}
