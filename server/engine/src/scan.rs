use anyhow::{ensure, Context, Result};
use regex::Regex;
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs,
    path::Path,
};
use walkdir::WalkDir;

#[derive(Default)]
pub struct Analysis {
    pub units: Vec<Value>,
    pub entries: Vec<Value>,
    pub chains: Vec<Value>,
    pub links: Vec<Value>,
}

fn classify(java: bool, file: &str, text: &str) -> (&'static str, Value) {
    let component = |layer: &str| json!({"category":"component","layer":layer});
    if java {
        if text.contains("@RestController") || text.contains("@Controller") {
            return ("controller", component("entry"));
        }
        if text.contains("@Repository")
            || text.contains("@Mapper")
            || text.contains("extends JpaRepository")
        {
            return ("repository", component("foundation"));
        }
        if text.contains("@Service") {
            return ("service", component("function"));
        }
        if text.contains("@Entity") || text.contains("@TableName") {
            return ("po", json!({"category":"data"}));
        }
        if file.to_lowercase().ends_with("dto.java") {
            return ("dto", json!({"category":"data"}));
        }
        if text.contains("@Configuration") {
            return ("config", json!({"category":"support"}));
        }
    } else {
        if text.contains("createRouter(")
            || file.starts_with("router/")
            || file.contains("/router/")
        {
            return ("router", component("entry"));
        }
        if file.ends_with(".vue") {
            if file.split('/').any(|p| matches!(p, "views" | "pages")) {
                return ("view", component("function"));
            }
            return ("component", json!({"category":"support"}));
        }
        if text.contains("defineStore(") {
            return ("store", component("function"));
        }
        if text.contains("axios.") || text.contains("fetch(") {
            return ("api", component("foundation"));
        }
    }
    ("support", json!({"category":"unclassified"}))
}

fn source_files(root: &Path) -> impl Iterator<Item = walkdir::Result<walkdir::DirEntry>> {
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
                            | ".idea"
                            | ".gradle"
                    )
                )
        })
}

pub fn detect_stacks(root: &Path) -> Result<Vec<String>> {
    let mut java = false;
    let mut vue = false;
    for entry in source_files(root) {
        let entry = entry?;
        if !entry.file_type().is_file() {
            continue;
        }
        match entry.path().extension().and_then(|e| e.to_str()) {
            Some("java") => java = true,
            Some("vue" | "ts" | "js") => vue = true,
            _ => {}
        }
        if java && vue {
            break;
        }
    }
    let mut stacks = Vec::new();
    if java {
        stacks.push("java".to_owned());
    }
    if vue {
        stacks.push("vue".to_owned());
    }
    ensure!(!stacks.is_empty(), "没有识别到 Java 或 Vue 源文件");
    Ok(stacks)
}

pub fn project(id: &str, root: &Path, stacks: &[String]) -> Result<Analysis> {
    ensure!(
        root.is_dir(),
        "Project directory unavailable: {}",
        root.display()
    );
    let mut result = Analysis::default();
    let mut refs = Vec::new();
    let mut symbols: HashMap<String, Vec<usize>> = HashMap::new();
    let package = Regex::new(r"(?m)^\s*package\s+([\w.]+)\s*;")?;
    let token = Regex::new(r"\b[A-Z][\w$]*\b")?;
    let method =
        Regex::new(r"\b(?:public|private|protected)\s+(?:static\s+)?[\w<>,.?\[\] ]+\s+(\w+)\s*\(")?;
    let function = Regex::new(
        r"\b(?:function\s+(\w+)|(?:const|let)\s+(\w+)\s*=\s*(?:async\s*)?\([^)]*\)\s*=>)",
    )?;
    let mapping = Regex::new(
        r#"@(Get|Post|Put|Patch|Delete)Mapping\b(?:\s*\(\s*(?:(?:value|path)\s*=\s*)?"([^"]*)"[^)]*\))?[^{;]*?\b(\w+)\s*\([^{};]*\)\s*(?:throws [\w., ]+)?\{"#,
    )?;
    let prefix = Regex::new(r#"@RequestMapping\s*\(\s*(?:(?:value|path)\s*=\s*)?"([^"]*)""#)?;
    let page = Regex::new(
        r#"path\s*:\s*["']([^"']+)["'][^{}]*?component\s*:\s*(?:\(\)\s*=>\s*import\(["'](?:[^"']*/)?(\w+)\.vue|(\w+))"#,
    )?;
    let ignore = Regex::new(r"(?s)/\*.*?\*/|(?m:^\s*//[^\n]*)")?;
    let files = source_files(root);
    for entry in files {
        let entry = entry?;
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
        let stack = match ext {
            "java" => "java",
            "vue" | "ts" | "js" => "vue",
            _ => continue,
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
        let source = fs::read_to_string(path).with_context(|| file.clone())?;
        let text = ignore.replace_all(&source, " ");
        let java = stack == "java";
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        let fqn = package
            .captures(&text)
            .map(|c| format!("{}.{}", &c[1], name))
            .unwrap_or_else(|| name.to_string());
        let (kind, role) = classify(java, &file, &text);
        let uid = format!("{id}:{file}");
        let methods: Vec<_> = (if java { &method } else { &function })
            .captures_iter(&text)
            .filter_map(|c| {
                c.get(1)
                    .or_else(|| c.get(2))
                    .map(|m| json!({"name":m.as_str(),"params":[]}))
            })
            .collect();
        let mut routes = Vec::new();
        let mut references: Vec<String> = token
            .find_iter(&text)
            .map(|s| s.as_str().to_owned())
            .collect();
        if kind == "controller" {
            let base = prefix
                .captures(&text)
                .map(|c| c[1].trim_matches('/').to_owned())
                .unwrap_or_default();
            for c in mapping.captures_iter(&text) {
                let part = c.get(2).map_or("", |s| s.as_str()).trim_matches('/');
                let route = format!(
                    "/{}",
                    [base.as_str(), part]
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join("/")
                );
                routes.push(json!({"method":c[1].to_uppercase(),"path":route,"handler":&c[3]}));
            }
        } else if kind == "router" {
            for c in page.captures_iter(&text) {
                let handler = c.get(2).or_else(|| c.get(3)).unwrap().as_str();
                references.push(handler.to_owned());
                routes.push(json!({"method":"GET","path":&c[1],"handler":handler}));
            }
        }
        let i = result.units.len();
        symbols.entry(name.to_string()).or_default().push(i);
        refs.push(references);
        result.units.push(json!({"id":uid,"projectId":id,"file":file,"fqn":fqn,"symbol":name,
            "stack":stack,"role":role,"kind":kind,"belong":"primary","methods":methods,"routes":routes}));
    }
    let mut edges = vec![Vec::new(); result.units.len()];
    for (i, names) in refs.iter().enumerate() {
        let mut seen = HashSet::new();
        for name in names {
            let Some(hits) = symbols.get(name) else {
                continue;
            };
            let [j] = hits.as_slice() else { continue };
            if i == *j || !seen.insert(*j) || result.units[i]["stack"] != result.units[*j]["stack"]
            {
                continue;
            }
            edges[i].push(*j);
            result.links.push(
                json!({"from":result.units[i]["id"],"to":result.units[*j]["id"],
                "kind":"code","via":"symbol","confidence":0.6}),
            );
        }
    }
    // These are class-level candidates, not resolved method calls.
    for (i, unit) in result.units.iter().enumerate() {
        for (n, route) in unit["routes"].as_array().unwrap().iter().enumerate() {
            let frontend = unit["stack"] == "vue";
            let eid = format!("{}#{n}", unit["id"].as_str().unwrap());
            let label = format!(
                "{} {}",
                route["method"].as_str().unwrap(),
                route["path"].as_str().unwrap()
            );
            let entry = json!({"id":eid,"projectId":id,"stack":unit["stack"],"label":label,
                "kind":if frontend {"frontend-route"} else {"http"},"ownerUnitId":unit["id"],
                "handler":route["handler"],"method":route["method"],"path":route["path"]});
            let mut layers = Vec::new();
            let mut queue = VecDeque::from([i]);
            let mut visited = HashSet::from([i]);
            while let Some(k) = queue.pop_front() {
                let current = &result.units[k];
                let mut next = Vec::new();
                for &j in &edges[k] {
                    let target = &result.units[j];
                    if frontend && k == i && target["symbol"] != route["handler"] {
                        continue;
                    }
                    if !matches!(
                        target["role"]["layer"].as_str(),
                        Some("function" | "foundation")
                    ) {
                        continue;
                    }
                    if visited.insert(j) {
                        next.push(&target["id"]);
                        queue.push_back(j);
                    }
                }
                layers.push(
                    json!({"unitId":current["id"],"layer":current["role"]["layer"],
                    "file":current["file"],"label":current["fqn"],"next":next}),
                );
            }
            result.chains.push(
                json!({"id":format!("chain:{eid}"),"projectId":id,"entryId":eid,
                "stack":unit["stack"],"label":label,"path":route["path"],"method":route["method"],
                "trigger":entry,"layers":layers}),
            );
            result.entries.push(entry);
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn follows_unique_symbols_and_avoids_cycles() -> Result<()> {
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
        assert_eq!(a.chains[0]["path"], "/api/orders");
        assert_eq!(a.chains[0]["layers"].as_array().unwrap().len(), 3);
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
        assert_eq!(a.chains[0]["layers"][1]["layer"], "function");
        Ok(())
    }
}
