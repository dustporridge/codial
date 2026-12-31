use super::App;
pub use crate::impact::publish;
use std::{collections::BTreeMap, sync::Arc, time::Duration};

pub async fn watch(app: App) {
    let mut root = None;
    let mut baseline = BTreeMap::<String, String>::new();
    let mut tick = 0;
    let mut pending = BTreeMap::new();
    loop {
        tokio::time::sleep(Duration::from_millis(1500)).await;
        let (ws, facts) = app.current.read().await.clone();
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
        tick = (tick + 1) % 40;
        let prior = baseline.clone();
        let retry = pending.clone();
        let scan = !app.read_only && !ws.projects.is_empty();
        let Ok(marks) = tokio::task::spawn_blocking(move || {
            let mut marks = BTreeMap::new();
            if scan {
                for p in &w.projects {
                    let id = &p.id.0;
                    if let Ok(meta) = codial_classifier::metadata_stamp(&p.absolute_path) {
                        let check = tick == 0 || prior.get(id) != Some(&meta) || retry.contains_key(id)
                            || !facts["sourceStamps"][id].is_string();
                        if check {
                            let Ok(stamp) = codial_classifier::source_stamp(&p.absolute_path) else { continue };
                            if facts["sourceStamps"][id] != stamp {
                                marks.insert(id.clone(), (meta, Some(stamp)));
                                continue;
                            }
                        }
                        marks.insert(id.clone(), (meta, None));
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
        for (id, (meta, changed)) in &marks {
            baseline.insert(id.clone(), meta.clone());
            let Some(stamp) = changed else {
                pending.remove(id);
                continue;
            };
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
        let expected = ws.root.clone();
        let dirty_ids = dirty.clone();
        let result = tokio::task::spawn_blocking(move || {
            let _guard = guard;
            let (ws, prev) = app_bg.current.blocking_read().clone();
            if ws.root != expected { return Ok(()); }
            let options = codial_classifier::ScanOptions {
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
                    baseline.remove(&id);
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
