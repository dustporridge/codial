use codial_app::workflows::{projects::AddProject, workspace, Workspace};
use serde_json::{json, Value};
use std::{collections::HashMap,fs,path::PathBuf};
use anyhow::Result;

const API:&str=r#"@RestController class Api { @GetMapping("/orders") public void list(){} }"#;
fn setup(code:&str)->Result<(tempfile::TempDir,PathBuf,Workspace)> {
    let dir=tempfile::tempdir()?;
    workspace::init(dir.path(),&[])?;
    let p=dir.path().join("backend");
    fs::create_dir(&p)?;
    let file=p.join("Api.java");
    fs::write(&file,code)?;
    let (ws,_) = Workspace::open(dir.path().into())?.import_project(AddProject {
        path:p.to_string_lossy().into_owned(),id:None,name:None,stacks:Some(vec!["java".into()])
    })?;
    Ok((dir,file,ws))
}
fn pending(ws:&Workspace)->Result<Value>{
    ws.module_plan("module_plan_context",&json!({"projectId":"backend","filter":"pending"}))
}
fn assign(ws:&Workspace, mid:&str)->Result<Workspace>{
    let page=pending(ws)?;
    assert_eq!(page["total"],1);
    let id=&page["chains"][0]["chainId"];
    let (next,_)=ws.configure("module_plan_propose",json!({"projectId":"backend","revision":page["revision"],"apply":true,
        "modules":[{"name":mid,"id":mid,"summary":"orders","rationale":"entry",
        "chainIds":[{"chainId":id,"name":"list"}],"evidence":[{"kind":"chain","id":id}]}]}),&ws.load()?)?;
    Ok(next)
}
fn row(ws:&Workspace,symbol:&str)->Result<Value>{
    let q=ws.review_read("classify/queue",&HashMap::from([("mode".into(),"all".into())]),&ws.load()?)?;
    Ok(q["items"].as_array().unwrap().iter().find(|u|u["symbol"]==symbol).unwrap().clone())
}
fn decision(r:&Value)->Value{
    json!({"target":{"unitId":r["unitId"]},"role":{"category":"support"},"fingerprint":r["fingerprint"],
    "evidence":[r["evidenceRef"]],"reason":"shared utility"})
}
#[test]
fn reopening_detects_equal_length_edit_even_with_restored_timestamp()->Result<()>{
    let (dir,file,ws)=setup(API)?;
    let ws=assign(&ws,"orders")?;
    assert_eq!(ws.sync_state(&ws.load()?,None)?["needsScan"],false);
    drop(ws);
    let timestamp=fs::metadata(&file)?.modified()?;
    fs::write(&file,API.replace("/orders","/stocks"))?;
    fs::OpenOptions::new().write(true).open(&file)?.set_modified(timestamp)?;
    let ws=Workspace::open(dir.path().into())?;
    let state=ws.sync_state(&ws.load()?,None)?;
    assert_eq!(state["scanProjects"],json!(["backend"]));
    assert_eq!(state["recommendedAction"],"scan");
    let synced=ws.sync_state(&ws.scan()?,None)?;
    assert_eq!(synced["needsScan"],false);
    assert_eq!(synced["summary"]["l3Changed"],1);
    Ok(())
}
#[test]
fn evidence_replay_cannot_refresh_a_stale_review()->Result<()>{
    let (_dir,file,ws)=setup("class Worker { Helper h; public void run(){ h.act(); } }")?;
    let helper=file.with_file_name("Helper.java");
    fs::write(&helper,"class Helper { public void act(){} }")?;
    ws.scan()?;
    let mut d=decision(&row(&ws,"Worker")?);
    d["evidence"]=json!([row(&ws,"Helper")?["evidenceRef"]]);
    let apply=|d:&Value|ws.agent_review("classify/units",json!({"decisions":[d]}));
    apply(&d)?;
    fs::write(&helper,"class Helper { public void act(){} public void refund(){} }")?;
    ws.scan()?;
    assert_eq!(row(&ws,"Worker")?["reasonTag"],"stale-override");
    assert!(apply(&d).is_err());
    let fresh=row(&ws,"Worker")?;
    assert_ne!(fresh["fingerprint"],d["fingerprint"]);
    assert_eq!(fresh["reasonTag"],"stale-override");
    d["fingerprint"]=fresh["fingerprint"].clone();
    apply(&d)?;
    assert_eq!(row(&ws,"Worker")?["reasonTag"],"confirmed");
    Ok(())
}

#[test]
fn new_route_requires_its_own_confirmation_and_baseline()->Result<()>{
    let (_dir,file,ws)=setup(API)?;
    let ws=assign(&ws,"orders")?;
    let write=|route:&str|fs::write(&file,format!("{} @GetMapping(\"{route}\") public void admin(){{}} }}",API.trim_end_matches('}')));
    write("/billing")?;
    let state=ws.sync_state(&ws.scan()?,None)?;
    assert_eq!(state["summary"]["l3AutoInherited"],0);
    assert_eq!(state["summary"]["l3Pending"],1);
    let ws=assign(&ws,"billing")?;
    assert_eq!(pending(&ws)?["total"],0);
    write("/admin/reset")?;
    let state=ws.sync_state(&ws.scan()?,None)?;
    assert_eq!(state["summary"]["l3Changed"],1);
    assert_eq!(pending(&ws)?["total"],1);
    Ok(())
}

#[test]
fn reused_locator_does_not_steal_original_assignment()->Result<()>{
    let (dir,file,ws)=setup(API)?;
    let ws=assign(&ws,"orders")?;
    let original=pending(&ws)?;
    assert_eq!(original["total"],0);
    let renamed=API.replace("list","renamed");
    fs::write(&file,&renamed)?;
    ws.scan()?;
    assert_eq!(pending(&ws)?["total"],0);
    fs::write(&file,format!("{} @GetMapping(\"/refunds\") public void list(){{}} }}",renamed.trim_end_matches('}')))?;
    let current=ws.scan()?;
    let chains=current["functionalChains"].as_array().unwrap();
    assert_eq!(chains.len(),2);
    assert_ne!(chains[0]["stableId"],chains[1]["stableId"]);
    let page=pending(&ws)?;
    assert_eq!(page["total"],1);
    assert!(page["chains"][0]["chainId"].as_str().unwrap().ends_with("#list"));
    let ws=assign(&ws,"refunds")?;
    assert_eq!(pending(&ws)?["total"],0);
    let ws=Workspace::open(dir.path().into())?;
    for facts in [ws.load()?,ws.scan()?] {
        for (mid,suffix) in [("orders","#renamed"),("refunds","#list")] {
            let m=facts["domains"]["domains"].as_array().unwrap().iter().find(|m|m["id"]==mid).unwrap();
            assert!(m["chainIds"][0]["chainId"].as_str().unwrap().ends_with(suffix));
        }
    }
    Ok(())
}
#[test]
fn deleted_method_no_longer_queues_the_class_indefinitely()->Result<()>{
    let (_dir,file,ws)=setup("class Worker { public void run(){} public void other(){} }")?;
    let r=row(&ws,"Worker")?;
    let mut method=decision(&r);
    method["target"]["method"]=json!("run");
    method["role"]=json!({"category":"component","layer":"function"});
    ws.agent_review("classify/units",json!({"decisions":[decision(&r),method]}))?;
    fs::write(&file,"class Worker { public void other(){} }")?;
    ws.scan()?;
    let fresh=row(&ws,"Worker")?;
    assert_eq!(fresh["staleMethods"],json!([]));
    ws.agent_review("classify/units",json!({"decisions":[decision(&fresh)]}))?;
    let state=ws.sync_state(&ws.scan()?,None)?;
    assert_eq!(state["summary"]["orphanDecisions"],1);
    assert_eq!(state["summary"]["l1Pending"],0);
    Ok(())
}
#[test]
fn feedback_is_acknowledged_only_for_reviewed_targets_and_current_version()->Result<()>{
    let (dir,_,ws)=setup("class Worker {} class Other {}")?;
    let w=row(&ws,"Worker")?;
    let other=row(&ws,"Other")?;
    let submit=|ws:&Workspace,issue:&str|ws.submit_layer_feedback(json!({"fromLayer":"L3","toLayer":"L1","issue":issue,"targets":[w["evidenceRef"],other["evidenceRef"]]}),&ws.load()?);
    submit(&ws,"wrong role")?;
    let ws=Workspace::open(dir.path().into())?;
    let first=decision(&row(&ws,"Worker")?);
    submit(&ws,"check again")?;
    let ws=Workspace::open(dir.path().into())?;
    assert!(ws.agent_review("classify/units",json!({"decisions":[first]})).is_err());
    let d=decision(&row(&ws,"Worker")?);
    ws.agent_review("classify/units",json!({"validateOnly":true,"decisions":[d]}))?;
    assert_eq!(row(&ws,"Worker")?["reasonTag"],"upstream-feedback");
    let response=ws.agent_review("classify/units",json!({"decisions":[d]}))?;
    assert_eq!(response["resolvedFeedbackTargets"],2);
    ws.scan()?;
    assert_eq!(row(&ws,"Worker")?["reasonTag"],"confirmed");
    let o=row(&ws,"Other")?;
    assert_eq!(o["reasonTag"],"upstream-feedback");
    ws.agent_review("classify/units",json!({"decisions":[decision(&o)]}))?;
    let ws=Workspace::open(dir.path().into())?;
    let facts=ws.load()?;
    assert_eq!(ws.layer_status(&facts,None)?["openFeedback"],0);
    assert_eq!(ws.sync_state(&facts,None)?["summary"]["l1Pending"],0);
    Ok(())
}
#[test]
fn last_chain_gets_revision_checked_archive_task()->Result<()>{
    let (dir,file,ws)=setup(API)?;
    let ws=assign(&ws,"orders")?;
    fs::remove_file(&file)?;
    let state=ws.sync_state(&ws.scan()?,None)?;
    assert_eq!(state["needsAgent"],true);
    assert_eq!(state["recommendedAction"],"module_plan_cleanup");
    assert_eq!(state["summary"]["cleanupPending"],1);
    let page=pending(&ws)?;
    assert_eq!(page["total"],0);
    let mut args=json!({"projectId":"backend","revision":"stale","links":page["staleLinks"]});
    assert!(ws.module_plan("module_plan_cleanup",&args).is_err());
    args["revision"]=page["revision"].clone();
    fs::write(&file,API)?;
    ws.scan()?;
    assert!(ws.module_plan("module_plan_cleanup",&args).is_err());
    fs::remove_file(file)?;
    ws.scan()?;
    args["revision"]=pending(&ws)?["revision"].clone();
    assert_eq!(ws.module_plan("module_plan_cleanup",&args)?["archived"],1);
    let ws=Workspace::open(dir.path().into())?;
    assert_eq!(ws.sync_state(&ws.load()?,None)?["needsAgent"],false);
    assert_eq!(ws.config.extra["moduleArchive"][0]["modules"][0]["id"],"orders");
    Ok(())
}
#[test]
fn adding_logging_calls_does_not_invalidate_method_decision()->Result<()>{
    let (_dir,file,ws)=setup("class Worker { Helper h; public void run(){ h.act(); } }")?;
    let helper=file.with_file_name("Helper.java");
    fs::write(&helper,"class Helper { public void act(){} }")?;
    ws.scan()?;
    let r=row(&ws,"Worker")?;
    let h=row(&ws,"Helper")?;
    let mut method=decision(&r);
    method["target"]["method"]=json!("run");
    method["role"]=json!({"category":"component","layer":"function"});
    ws.agent_review("classify/units",json!({"decisions":[decision(&r),decision(&h),method]}))?;
    assert_eq!(ws.sync_state(&ws.load()?,None)?["summary"]["l1Pending"],0);
    fs::write(&file,"class Worker { Helper h; public void run(){ log.info(\"start\"); System.out.println(\"ok\"); h.act(); } }")?;
    let facts=ws.scan()?;
    assert_eq!(row(&ws,"Worker")?["staleMethods"],json!([]));
    assert_eq!(row(&ws,"Worker")?["reasonTag"],"confirmed");
    assert_eq!(ws.sync_state(&facts,None)?["summary"]["l1Pending"],0);
    fs::write(&file,"class Worker { Helper h; public void run(){ log.info(\"start\"); h.act(); billing.charge(); } }")?;
    let facts=ws.scan()?;
    assert_eq!(row(&ws,"Worker")?["staleMethods"],json!(["run"]));
    assert_eq!(row(&ws,"Worker")?["reasonTag"],"stale-override");
    assert_eq!(ws.sync_state(&facts,None)?["summary"]["l1Pending"],1);
    Ok(())
}
