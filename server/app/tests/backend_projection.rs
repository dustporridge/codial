use codial_app::workflows::{projects::AddProject, workspace, Workspace};
use serde_json::{json, Value};
use std::fs;

#[test]
fn mixed_backends_survive_partial_rescan_and_refresh_contract_candidates() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    workspace::init(root, &[])?;
    let mut ws = Workspace::open(root.into())?;
    for (id,file,source) in [
        ("api","server.go","package api\nimport \"net/http\"\nfunc list(){}\nfunc main(){http.HandleFunc(\"/users\",list)}"),
        ("orders","lib.rs",r#"use axum::routing::get;
fn routes(){ Router::new().route("/orders",get(list)); }
async fn list(){}"#),
        ("gateway","index.ts",r#"import express from 'express';
const app=express();
async function load(){return fetch('/users')}
app.get('/proxy',load);"#)
    ]{
        let path=root.join(id);
        fs::create_dir(&path)?;
        fs::write(path.join(file),source)?;
        (ws,_)=ws.import_project(AddProject{path:path.to_string_lossy().into_owned(),id:Some(id.into()),name:None,stacks:None})?;
    }
    let cold = ws.scan()?;
    let chains = |v: &Value| {
        v["functionalChains"]
            .as_array()
            .unwrap()
            .iter()
            .map(|fc| {
                assert!(fc["boundaryFp"].is_string() && fc["topologyFp"].is_string());
                (
                    fc["projectId"].as_str().unwrap().to_owned(),
                    fc["boundaryFp"].clone(),
                )
            })
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    let first = chains(&cold);
    assert_eq!(first.len(), 3, "{}", cold["functionalChains"]);
    assert_eq!(
        cold["domains"]["contracts"][0]["status"], "candidate",
        "{}",
        cold["boundaries"]
    );
    assert_eq!(ws.sync_state(&cold, None)?["summary"]["l3Pending"], 3);
    fs::write(root.join("api/server.go"),"package api\nimport \"net/http\"\nfunc list(){}\nfunc main(){http.HandleFunc(\"GET /members\",list)}")?;
    let next = ws.scan_with(serde_json::from_value(json!({"projects":["api"]}))?)?;
    let after = chains(&next);
    assert_ne!(after["api"], first["api"]);
    assert_eq!(after["orders"], first["orders"]);
    assert_eq!(after["gateway"], first["gateway"]);
    assert_eq!(next["domains"]["contracts"], json!([]));
    assert_eq!(chains(&Workspace::open(root.into())?.load()?), after);
    Ok(())
}
