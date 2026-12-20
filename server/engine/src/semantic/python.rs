//! Project-scoped framework bindings. Cached syntax is immutable input to this pass.
use super::*;

fn qualified(u: &CodeUnit, key: &str) -> Option<String> {
    let mut hits = u.signals.imports.iter().filter(|b| b.local == key);
    let b = hits.next()?;
    if hits.next().is_some() {
        return None;
    }
    let depth = b.source.bytes().take_while(|c| *c == b'.').count();
    let mut module = u.file.strip_suffix(".py")?.replace('/', ".");
    for _ in 0..depth {
        module = module.rsplit_once('.')?.0.into();
    }
    let path = if depth == 0 {
        b.source.clone()
    } else {
        format!("{module}.{}", &b.source[depth..])
            .trim_end_matches('.')
            .to_owned()
    };
    Some(if b.imported == "*" {
        path
    } else {
        format!("{path}.{}", b.imported)
    })
}

pub(crate) fn classify(graph: &Graph, units: &mut [CodeUnit], links: &mut Vec<Link>) {
    if !units.iter().any(|u| u.signals.python.is_some()) {
        return;
    }
    let mut classes = HashMap::new();
    for (i, u) in units
        .iter()
        .enumerate()
        .filter(|(_, u)| u.stack == "python" && u.kind == "class")
    {
        classes
            .entry(u.fqn.clone())
            .and_modify(|v| *v = None)
            .or_insert(Some(i));
    }
    let lookup = |u: &CodeUnit, key: &str| {
        let path = qualified(u, key).unwrap_or_else(|| {
            format!("{}.{key}", u.file.trim_end_matches(".py").replace('/', "."))
        });
        match (classes.get(&path), classes.get(&format!("src.{path}"))) {
            (Some(v), None) | (None, Some(v)) => *v,
            _ => None,
        }
    };
    let mut exceptions = HashSet::new();
    let mut settings = HashSet::new();
    let mut orm = HashSet::new();
    let mut children: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut queue = VecDeque::new();
    for (i, u) in units
        .iter()
        .enumerate()
        .filter(|(_, u)| u.signals.python.is_some())
    {
        for base in &u.signals.super_types {
            match qualified(u, base).as_deref() {
                Some("sqlalchemy.orm.DeclarativeBase") => {
                    orm.insert(i);
                }
                Some(
                    "pydantic_settings.BaseSettings"
                    | "pydantic.BaseSettings"
                    | "pydantic.BaseModel",
                ) => {
                    settings.insert(i);
                }
                None if matches!(
                    base.as_str(),
                    "Exception"
                        | "ValueError"
                        | "RuntimeError"
                        | "LookupError"
                        | "TypeError"
                        | "OSError"
                        | "KeyError"
                        | "BaseException"
                ) && lookup(u, base).is_none()
                    && !u.signals.imports.iter().any(|b| b.local == *base) =>
                {
                    exceptions.insert(i);
                }
                _ => {
                    if let Some(parent) = lookup(u, base) {
                        children.entry(parent).or_default().push(i);
                    }
                }
            }
        }
    }
    for family in [&mut orm, &mut exceptions, &mut settings] {
        queue.extend(family.iter().copied());
        while let Some(i) = queue.pop_front() {
            for &child in children.get(&i).into_iter().flatten() {
                if family.insert(child) {
                    queue.push_back(child);
                }
            }
        }
    }
    // A registered subclass may supply parameters only. Resolve inherited
    // behavior through a unique parent, stopping on ambiguous multiple bases.
    let mut inherited = HashSet::new();
    let mut work = VecDeque::new();
    for (i, u) in units
        .iter()
        .enumerate()
        .filter(|(_, u)| u.signals.python.is_some())
    {
        if u.methods
            .iter()
            .any(|m| !m.name.starts_with("__") && !m.calls.is_empty())
        {
            work.push_back(i);
        }
    }
    while let Some(parent) = work.pop_front() {
        for &child in children.get(&parent).into_iter().flatten() {
            if units[child].methods.is_empty()
                && units[child].signals.super_types.len() == 1
                && inherited.insert(child)
            {
                work.push_back(child);
            }
        }
    }
    let resolver = crate::resolve::Resolver::new(units);
    let providers = crate::frameworks::fastapi::dependency::bind(units, &resolver, links);
    let exits = crate::integrations::python_resources::resolve(
        units,
        &resolver,
        &orm,
        lookup,
        qualified,
        crate::frameworks::fastapi::dependency::route_bound,
    );
    crate::integrations::python_resources::apply(units, exits);
    for (i, u) in units.iter_mut().enumerate() {
        let Some(facts) = &u.signals.python else {
            continue;
        };
        u.signals.function_method = None;
        let (role, evidence) = if u.routes.iter().any(|r| r.method != "SCRIPT") {
            (
                Role::Component {
                    layer: Layer::Entry,
                },
                "route",
            )
        } else if facts.script_line.is_some() {
            (
                Role::Component {
                    layer: Layer::Entry,
                },
                "script_guard",
            )
        } else if facts.data_declaration || settings.contains(&i) {
            (Role::Data, "data_contract")
        } else if orm.contains(&i) && facts.table.is_some() {
            (Role::Data, "mapped_table")
        } else if orm.contains(&i) && u.methods.is_empty() {
            (Role::Support, "declarative_base")
        } else if exceptions.contains(&i) {
            (Role::Support, "exception_hierarchy")
        } else if facts.namespace_only {
            (Role::Support, "namespace_only")
        } else if !facts.registry_writes.is_empty() {
            (Role::Support, "registry_factory")
        } else {
            (Role::Unclassified, "insufficient_evidence")
        };
        u.role = role;
        u.signals.python.as_mut().unwrap().role_evidence = Some(evidence.into());
    }
    bind_registrations(units, links, &inherited);
    classify_behavior(graph, units);
    crate::frameworks::fastapi::dependency::classify_providers(units, &providers);
}

// Python context manager protocol is structural. Do not demote classes
// that also expose a public API or have stronger resource evidence.
fn lifecycle_only(u: &CodeUnit) -> bool {
    u.kind == "class"
        && u.methods.iter().all(|m| m.name.starts_with('_'))
        && [("__enter__", "__exit__"), ("__aenter__", "__aexit__")]
            .iter()
            .any(|(enter, exit)| {
                u.methods.iter().any(|m| m.name == *enter)
                    && u.methods.iter().any(|m| m.name == *exit)
            })
}

fn classify_behavior(graph: &Graph, units: &mut [CodeUnit]) {
    for (i, u) in units.iter_mut().enumerate() {
        if u.signals.python.is_none() || u.role != Role::Unclassified {
            continue;
        }
        // Require orchestration in one method, not unrelated operations in the same file.
        for (j, m) in u.methods.iter().enumerate() {
            let outgoing = graph
                .edges
                .get(&(i, Some(j)))
                .into_iter()
                .flatten()
                .filter(|(k, n)| *k != i && n.is_some())
                .collect::<HashSet<_>>();
            if outgoing.len() >= 2 && m.size.as_ref().is_some_and(|s| s.branches > 0) {
                u.signals.function_method = Some(m.key().into());
                u.signals.python.as_mut().unwrap().role_evidence = Some("orchestration".into());
                u.role = Role::Component {
                    layer: Layer::Function,
                };
                break;
            }
        }
        if u.role == Role::Unclassified && !u.exit_points.is_empty() {
            u.signals.python.as_mut().unwrap().role_evidence = Some("resource_access".into());
            u.role = Role::Component {
                layer: Layer::Foundation,
            };
        } else if u.role == Role::Unclassified && lifecycle_only(u) {
            u.role = Role::Support;
            u.signals.python.as_mut().unwrap().role_evidence = Some("context_manager".into());
        }
    }
}

fn bind_registrations(units: &mut [CodeUnit], links: &mut Vec<Link>, inherited: &HashSet<usize>) {
    let mut factories = HashMap::new();
    for u in units.iter() {
        let Some(facts) = &u.signals.python else {
            continue;
        };
        for (method, registry) in &facts.registry_writes {
            if u.methods.iter().filter(|m| m.name == *method).count() != 1 {
                continue;
            }
            factories.insert(
                format!("{}.{method}", u.fqn),
                (u.id.clone(), format!("{}.{registry}", u.fqn)),
            );
        }
    }
    for (i, u) in units
        .iter_mut()
        .enumerate()
        .filter(|(_, u)| u.kind == "class" && u.signals.python.is_some())
    {
        let mut registrations = vec![];
        for annotation in &u.signals.annotations {
            let Some((head, _)) = annotation.strip_prefix('@').and_then(|a| a.split_once('('))
            else {
                continue;
            };
            let Some(path) = qualified(u, head) else {
                continue;
            };
            let (source, registry) =
                match (factories.get(&path), factories.get(&format!("src.{path}"))) {
                    (Some(f), None) | (None, Some(f)) => f,
                    _ => continue,
                };
            if !registrations.contains(registry) {
                registrations.push(registry.clone());
                links.push(Link {
                    from: u.id.clone(),
                    to: source.clone(),
                    kind: "code".into(),
                    via: "registration".into(),
                    confidence: 1.0,
                });
            }
        }
        if u.role == Role::Unclassified
            && u.signals
                .super_types
                .iter()
                .any(|b| qualified(u, b).as_deref() == Some("typing.Protocol"))
        {
            u.role = Role::Support;
            u.signals.python.as_mut().unwrap().role_evidence = Some("protocol".into());
        }
        if u.role == Role::Unclassified
            && !registrations.is_empty()
            && (inherited.contains(&i)
                || u.methods
                    .iter()
                    .any(|m| !m.name.starts_with("__") && !m.calls.is_empty()))
        {
            u.signals.python.as_mut().unwrap().role_evidence = Some("registered_behavior".into());
            u.role = Role::Component {
                layer: Layer::Function,
            };
        }
        u.signals.python.as_mut().unwrap().registrations = registrations;
    }
}
