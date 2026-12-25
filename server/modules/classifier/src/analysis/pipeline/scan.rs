use super::parser::Parsers;
use crate::model::ProfileSelection;
use crate::model::*;
use anyhow::{ensure, Result};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::Path,
};
use walkdir::WalkDir;

pub fn source_files(root: &Path) -> impl Iterator<Item = walkdir::Result<walkdir::DirEntry>> {
    let mut excluded = HashSet::from([
        ".git", "target", "dist", "build", "codial", ".codial", ".idea", "coverage",
    ]);
    for driver in crate::analysis::registry::LANGUAGES.iter() {
        excluded.extend(driver.excluded_dirs().iter().copied());
    }
    WalkDir::new(root)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(move |e| {
            e.depth() == 0 || !e.file_name().to_str().is_some_and(|n| excluded.contains(n))
        })
}

pub fn detect_stacks(root: &Path) -> Result<Vec<String>> {
    let stacks = crate::analysis::detect::project(root)?.stacks;
    ensure!(!stacks.is_empty(), "没有识别到支持的源文件");
    Ok(stacks)
}

pub use crate::analysis::pipeline::cache::{current as cache_current, PARSER_VERSION};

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
    let clock = std::time::Instant::now();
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
                    !selected.contains(&facts.stack)
                        && (stacks.is_empty() || stacks.contains(&facts.stack))
                });
            for facts in keep.values() {
                result.parse_issues.extend(facts.diagnostics.clone());
            }
            cache.files = keep;
            previous = scan;
        }
    }
    let mut parsers = Parsers::default();
    let mut ids = HashSet::new();
    let mut manifest = crate::analysis::detect::project(root)?;
    let hosts = if stacks.is_empty() {
        manifest.stacks.clone()
    } else {
        stacks.to_vec()
    };
    for p in crate::analysis::registry::FRAMEWORKS.iter() {
        if p.template().is_some_and(|t| hosts.iter().any(|h| h == t)) {
            manifest.frameworks.insert(p.id());
        }
    }
    let plans = hosts
        .iter()
        .map(|h| (h.as_str(), manifest.active(h, profiles)))
        .collect::<HashMap<_, _>>();
    // The active rule set stays fixed for the whole scan. Sort and encode it once per stack.
    let prefixes: HashMap<_, _> = plans
        .iter()
        .map(|(&stack, active)| {
            (
                stack,
                super::cache::prefix(stack, profiles.enhanced(stack), active),
            )
        })
        .collect();
    let frameworks = crate::analysis::registry::FRAMEWORKS
        .iter()
        .copied()
        .filter(|p| plans.values().any(|v| v.iter().any(|q| q.id() == p.id())))
        .collect::<Vec<_>>();
    let mut inputs = frameworks
        .iter()
        .filter_map(|p| p.inputs())
        .collect::<Vec<_>>();
    for entry in source_files(root) {
        let entry = entry?;
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        let ext = path
            .extension()
            .and_then(|v| v.to_str())
            .unwrap_or_default();
        let Some(driver) = crate::analysis::registry::by_ext(ext) else {
            for input in &mut inputs {
                input.observe(root, path)?;
            }
            continue;
        };
        let stack = driver.stack(ext, &hosts);
        let Some(active) = plans.get(stack) else {
            continue;
        };
        if !stacks.is_empty() && !stacks.iter().any(|s| s == stack) {
            continue;
        }
        let file = path
            .strip_prefix(root)?
            .to_string_lossy()
            .replace('\\', "/");
        if driver.skip_file(&file) {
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
        let hash = super::cache::source_key(&prefixes[stack], &source);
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
            f.stack == stack
                && f.source_hash == hash
                && (f.declarations.is_empty() || valid(&f.declarations))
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
            let fqn = driver.module_name(file.rsplit_once('.').unwrap().0);
            let language = driver.language(ext);
            let mut unit = CodeUnit {
                id: format!("{id}:{stack}:{fqn}"),
                project_id: ProjectId(id.into()),
                language: language.into(),
                file: file.clone(),
                fqn,
                symbol: name.into_owned(),
                stack: stack.into(),
                declaration_kind: driver.declaration().into(),
                modifiers: vec![],
                attributes: vec![],
                role: Role::Unclassified,
                kind: "support".into(),
                methods: vec![],
                routes: vec![],
                fields: vec![],
                signals: Signals::default(),
                exit_points: vec![],
                source_hash: hash.clone(),
                referenced_symbols: vec![],
                requests: vec![],
                tables: vec![],
                doc: None,
                span: None,
            };
            match parsers.parse(&source, &mut unit, &mut parsed, driver, active) {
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
            if driver.emits_unit(&unit) {
                parsed.insert(0, unit);
            }

            let count = parsed.len();
            for unit in &mut parsed {
                unit.signals.file_unit_count = (count > 1).then_some(count);
            }
        }
        if let Some(cache) = index.as_deref_mut() {
            cache.files.insert(
                file,
                FileFacts {
                    stack: stack.into(),
                    source_hash: hash,
                    declarations: parsed.clone(),
                    diagnostics: result.parse_issues[issue_start..].to_vec(),
                },
            );
        }
        for mut unit in parsed {
            driver.reset_projection(&mut unit);
            for p in active {
                p.restore(&mut unit);
            }
            unit.signals.classification = None;
            unit.role = Role::Unclassified;
            if !ids.insert(unit.id.clone()) {
                unit.id = format!("{}${}", unit.id, unit.file);
                ids.insert(unit.id.clone());
            }
            result.units.push(unit);
        }
    }
    for input in inputs {
        input.bind(&mut result.units);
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
    result.timings.files_us = clock.elapsed().as_micros() as u64;
    crate::analysis::pipeline::analyze(&mut result, index, &frameworks, profiles);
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
    crate::analysis::pipeline::project(&mut result, methods);
    result
}

pub use crate::analysis::pipeline::signature::{signature, GRAPH_REVISION};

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
