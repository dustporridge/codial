use super::App;
pub use crate::impact::publish;
use std::{collections::BTreeMap, sync::Arc, time::Duration};

pub async fn watch(app: App) {
    let mut root = None;
    let mut baseline = BTreeMap::new();
    let mut pending = BTreeMap::new();
    loop {
        tokio::time::sleep(Duration::from_millis(1500)).await;
        let (ws, _facts) = app.current.read().await.clone();
        if ws.root.as_os_str().is_empty() {
            continue;
        }
        let same = root.as_ref() == Some(&ws.root);
        if !same {
            baseline.clear();
            pending.clear();
            root = Some(ws.root.clone());
        }
        let w = ws.clone();
        let scan = !app.read_only && !ws.projects.is_empty();
        let Ok(marks) = tokio::task::spawn_blocking(move || {
            let mut marks = BTreeMap::new();
            if scan {
                for p in &w.projects {
                    if let Ok(stamp) =
                        codial_workflows::runtime::workspace::source_stamp(&p.absolute_path)
                    {
                        marks.insert(p.id.0.clone(), stamp);
                    }
                }
            }
            marks
        })
        .await
        else {
            continue;
        };
        let mut dirty = vec![];
        for (id, stamp) in &marks {
            if baseline.entry(id.clone()).or_insert_with(|| stamp.clone()) == stamp {
                pending.remove(id);
                continue;
            }
            if pending.insert(id.clone(), stamp.clone()).as_ref() == Some(stamp) {
                dirty.push(id.clone());
            }
        }
        if dirty.is_empty() {
            continue;
        }
        let Ok(guard) = app.scanning.clone().try_lock_owned() else {
            continue;
        };
        let app_bg = app.clone();
        let dirty_ids = dirty.clone();
        let result = tokio::task::spawn_blocking(move || {
            let _guard = guard;
            let (ws, prev) = app_bg.current.blocking_read().clone();
            let options = codial_analysis::engine_facade::ScanOptions {
                projects: dirty_ids,
                ..Default::default()
            };
            let mut next = ws.scan_with(options)?;
            publish(&ws, &prev, &mut next);
            *app_bg.current.blocking_write() = (ws, Arc::new(next));
            app_bg.changes.send_replace(());
            Ok::<_, anyhow::Error>(())
        })
        .await;
        match result {
            Ok(Ok(())) => {
                for id in dirty {
                    baseline.insert(id.clone(), marks[&id].clone());
                    pending.remove(&id);
                }
            }
            e => {
                tracing::warn!(?e, "Automatic rescan failed; retaining snapshot");
                tokio::time::sleep(Duration::from_secs(4)).await;
            }
        }
    }
}
