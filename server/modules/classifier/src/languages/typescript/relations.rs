use crate::{
    analysis::graph::{Relation, Render},
    analysis::resolve::Resolver,
};
pub(super) fn collect(resolver: &Resolver, i: usize, emit: &mut dyn FnMut(Relation)) {
    let units = resolver.units;
    let u = &units[i];
    for (r, route) in u.routes.iter().enumerate() {
        if u.signals.annotations.iter().any(|a| a == "server-route") && route.component.is_none() {
            continue;
        }
        if let Some(j) = resolver.page(u, route) {
            emit(Relation::Page {
                route: r,
                target: j,
                handler: u.methods.iter().position(|m| m.name == route.path),
            });
        }
    }
    if let Some(f) = &u.signals.frontend {
        for (site, r) in f.requests.iter().enumerate() {
            let Some(binding) = &r.binding else { continue };
            let Some(import) = u.signals.imports.iter().find(|b| b.local == *binding) else {
                continue;
            };
            let Some(j) = resolver.module(u, &import.source) else {
                continue;
            };
            let Some(provider) = units[j].signals.frontend.as_ref() else {
                continue;
            };
            let export = if import.imported == "default" {
                provider.default_export.as_deref().unwrap_or("default")
            } else {
                &import.imported
            };
            if provider.http_clients.iter().any(|c| c == export) {
                emit(Relation::Client {
                    site,
                    target: j,
                    base: provider.client_bases.get(export).cloned(),
                });
            }
        }
        for import in &u.signals.imports {
            if u.signals.rendered.contains(&import.local) {
                let Some(j) = resolver.component(u, &import.source, &import.imported) else {
                    continue;
                };

                emit(Relation::Render(Render {
                    target: j,
                    bound: f.bound_children.contains(&import.local),
                    event: f.event_children.contains(&import.local),
                }));
            }
        }
        for w in &f.writes {
            if u.signals
                .imports
                .iter()
                .find(|b| b.local == w.binding)
                .and_then(|b| resolver.module(u, &b.source))
                .is_some_and(|j| matches!(units[j].kind.as_str(), "store" | "state-store"))
            {
                emit(Relation::Write(
                    u.methods.iter().position(|m| m.name == w.method),
                ));
            }
        }
    }
}
