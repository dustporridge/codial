use codial_ui::*;

#[test]
fn ui_design_crud_revisions_pins_and_preview() {
    let dir = tempfile::tempdir().unwrap();
    let store = UiDesignStore::for_workspace(dir.path());

    assert!(store.list(None).unwrap().is_empty());

    let created = store
        .create(CreateUiDesignInput {
            title: "订单列表页".into(),
            kind: UiDesignKind::Page,
            source_type: UiSourceType::Prototype,
            project_id: Some("frontend".into()),
            target_unit_id: Some("frontend:src/pages/OrderList.tsx".into()),
            target_unit_name: Some("OrderList".into()),
            initial_html: Some("<div><h1>订单列表 v1</h1></div>".into()),
            initial_note: Some("初稿".into()),
            created_by: Some("agent".into()),
            ..Default::default()
        })
        .unwrap();

    assert_eq!(created.design.id, "ui-001");
    assert_eq!(created.design.current_revision, 1);
    assert_eq!(created.design.project_id.as_deref(), Some("frontend"));
    assert_eq!(created.revisions.len(), 1);
    assert!(created.current.as_ref().unwrap().html.contains("订单列表 v1"));

    let rev2 = store
        .save_revision(
            "ui-001",
            SaveUiRevisionInput {
                html: "<div><h1>订单列表 v2</h1></div>".into(),
                note: "增加筛选栏".into(),
                created_by: Some("agent".into()),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(rev2.design.current_revision, 2);
    assert_eq!(rev2.revisions.len(), 2);

    let pin = store
        .add_pin(
            "ui-001",
            CreateUiPinInput {
                revision: Some(2),
                x: 42.5,
                y: 18.0,
                selector: ".toolbar".into(),
                comment: "导出按钮放到最右侧".into(),
            },
        )
        .unwrap();
    assert_eq!(pin.id, "pin-0001");
    assert!(!pin.resolved);

    let updated_pin = store
        .update_pin(
            "ui-001",
            &pin.id,
            UpdateUiPinInput {
                resolved: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
    assert!(updated_pin.resolved);

    let updated = store
        .update(
            "ui-001",
            UpdateUiDesignInput {
                status: Some(UiDesignStatus::Approved),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(updated.design.status, UiDesignStatus::Approved);
    assert_eq!(updated.design.open_pin_count, 0);
    assert_eq!(updated.design.total_pin_count, 1);

    let html = render_preview_page(&updated);
    assert!(html.contains("订单列表页"));
    assert!(html.contains("frontend / OrderList"));

    let list_fe = store.list(Some("frontend")).unwrap();
    assert_eq!(list_fe.len(), 1);
    assert!(store.list(Some("backend")).unwrap().is_empty());

    store.delete_pin("ui-001", &pin.id).unwrap();
    store.delete("ui-001").unwrap();
    assert!(store.list(None).unwrap().is_empty());

    // Component custom Props persistence
    assert!(store
        .get_component_props("frontend", "src/components/Table.vue")
        .unwrap()
        .is_none());
    let saved = store
        .save_component_props(
            "frontend",
            "/src/components/Table.vue",
            &serde_json::json!({ "rows": [{ "id": 1, "name": "任务A" }] }),
        )
        .unwrap();
    assert_eq!(saved["rows"][0]["name"], "任务A");
    let loaded = store
        .get_component_props("frontend", "src\\components\\Table.vue")
        .unwrap()
        .unwrap();
    assert_eq!(loaded["rows"][0]["id"], 1);
}

#[test]
fn virtual_vite_component_sandbox_serves_real_frontend_component() {
    use std::io::{Read, Write};
    use std::net::TcpStream;
    use std::path::PathBuf;

    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("..");
    let web_root = repo_root.join("clients").join("web");
    let has_vite = repo_root
        .join("clients")
        .join("node_modules")
        .join("vite")
        .exists()
        || web_root.join("node_modules").join("vite").exists();
    if !web_root.is_dir() || !has_vite {
        return;
    }

    let mgr = SandboxManager::new();
    let res = mgr
        .preview_component(ComponentPreviewRequest {
            project_id: "codial-web".into(),
            project_root: web_root,
            file: "src/features/agent/Capabilities.tsx".into(),
            framework: None,
            props: None,
        })
        .expect("virtual vite sandbox should start for clients/web");

    assert!(res.ok);
    assert_eq!(res.framework, "react");
    assert_eq!(res.file, "/src/features/agent/Capabilities.tsx");
    assert!(res.url.contains("/__codial_preview?file=/src/features/agent/Capabilities.tsx"));

    // Verify preview HTML endpoint returns transformed Vite HTML
    let path_and_query = res
        .url
        .split_once(&format!("127.0.0.1:{}", res.port))
        .unwrap()
        .1;
    let mut stream = TcpStream::connect(("127.0.0.1", res.port)).unwrap();
    write!(
        stream,
        "GET {path_and_query} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\n\r\n",
        res.port
    )
    .unwrap();
    let mut body = String::new();
    stream.read_to_string(&mut body).unwrap();
    assert!(body.starts_with("HTTP/1.1 200"));
    assert!(body.contains("/@vite/client"));
    assert!(body.contains("virtual:codial-sandbox-mount-react"));

    // Verify virtual mount module is compiled and served by Vite as JS
    let mut stream2 = TcpStream::connect(("127.0.0.1", res.port)).unwrap();
    write!(
        stream2,
        "GET /@id/__x00__virtual:codial-sandbox-mount-react HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\n\r\n",
        res.port
    )
    .unwrap();
    let mut js = String::new();
    stream2.read_to_string(&mut js).unwrap();
    assert!(
        js.starts_with("HTTP/1.1 200"),
        "expected 200 from virtual mount module, got: {}",
        js.lines().next().unwrap_or("")
    );
    assert!(js.contains("CodialErrorBoundary"));

    // Verify headless screenshot produces a real PNG image and caches on second call
    if let Ok(shot) = mgr.screenshot_component(ComponentScreenshotRequest {
        project_id: "codial-web".into(),
        project_root: repo_root.join("clients").join("web"),
        file: "src/features/agent/Capabilities.tsx".into(),
        framework: None,
        props: None,
        width: Some(800),
        height: Some(500),
        refresh: true,
    }) {
        assert!(shot.ok);
        assert!(!shot.cached);
        let bytes = std::fs::read(&shot.image_path).unwrap();
        assert!(bytes.starts_with(&[0x89, b'P', b'N', b'G']), "expected valid PNG header");
        let shot2 = mgr
            .screenshot_component(ComponentScreenshotRequest {
                project_id: "codial-web".into(),
                project_root: repo_root.join("clients").join("web"),
                file: "src/features/agent/Capabilities.tsx".into(),
                framework: None,
                props: None,
                width: Some(800),
                height: Some(500),
                refresh: false,
            })
            .unwrap();
        assert!(shot2.cached);
    }

    assert_eq!(mgr.list().len(), 1);
    assert_eq!(mgr.stop(Some("codial-web")), 1);
    assert!(mgr.list().is_empty());
}

#[test]
#[ignore = "requires CODIAL_VUE_ROOT and CODIAL_VUE_COMPONENTS with relative component paths"]
fn real_vue_element_plus_dialog_and_table_render_cleanly() {
    let fe_root =
        std::path::PathBuf::from(std::env::var_os("CODIAL_VUE_ROOT").expect("CODIAL_VUE_ROOT"));
    assert!(fe_root.join("node_modules/element-plus").is_dir());
    let files = std::env::var("CODIAL_VUE_COMPONENTS").expect("CODIAL_VUE_COMPONENTS");
    let mgr = SandboxManager::new();
    for file in files.split(',').map(str::trim) {
        assert!(fe_root.join(file).is_file(), "missing component: {file}");
        let shot = mgr
            .screenshot_component(ComponentScreenshotRequest {
                project_id: "vue-reference".into(),
                project_root: fe_root.clone(),
                file: file.into(),
                framework: None,
                props: None,
                width: Some(960),
                height: Some(600),
                refresh: true,
            })
            .expect("vue element-plus component screenshot should succeed");
        println!("SHOT {file} => {}", shot.image_path);
        let bytes = std::fs::read(&shot.image_path).unwrap();
        assert!(bytes.starts_with(&[0x89, b'P', b'N', b'G']));
    }
    mgr.stop(Some("vue-reference"));
}
