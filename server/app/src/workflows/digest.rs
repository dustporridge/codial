//! Structured L0/L1 digests, bounded on-demand source excerpts, and compact layer status.
use super::{
    query::{items, method_key},
    Workspace,
};
use anyhow::{ensure, Context, Result};
use codial_classifier::review::fingerprint;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

const MAX_EXCERPT_LINES: usize = 80;
const MAX_EXCERPT_BYTES: usize = 4096;

use codial_classifier::digest::{method_digest, unit_neighbors};
impl Workspace {
    pub fn unit_digest(
        &self,
        data: &Value,
        unit_id: &str,
        method_filter: Option<&str>,
        args: &Value,
    ) -> Result<Value> {
        let u = items(data, "units")
            .iter()
            .find(|u| u["id"] == unit_id)
            .context("未找到指定代码单元")?;
        let (mut incoming, mut outgoing) = unit_neighbors(data);
        let all_methods = items(u, "methods");
        let page = |field: &str, default: usize, min: usize, max: usize| -> Result<usize> {
            let Some(v) = args.get(field) else {
                return Ok(default);
            };
            v.as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .filter(|n| (min..=max).contains(n))
                .with_context(|| format!("invalid {field}"))
        };
        let offset = page("methodOffset", 0, 0, usize::MAX)?;
        let limit = page("methodLimit", 24, 1, 50)?;
        let call_offset = page("callOffset", 0, 0, usize::MAX)?;
        let call_limit = page("callLimit", 12, 1, 50)?;
        let matched: Vec<_> = all_methods
            .iter()
            .filter(|m| method_filter.is_none_or(|f| method_key(m) == f || m["name"] == f))
            .collect();
        let total_methods = matched.len();
        let methods: Vec<_> = matched
            .into_iter()
            .skip(offset)
            .take(limit)
            .map(|m| method_digest(u, unit_id, m, call_offset, call_limit))
            .collect();
        let end = offset.min(total_methods) + methods.len();
        let truncated = methods.len() < total_methods;
        let fields: Vec<String> = items(u, "fields")
            .iter()
            .map(|f| {
                format!(
                    "{}: {}",
                    f["name"].as_str().unwrap_or(""),
                    f["type"].as_str().unwrap_or("")
                )
            })
            .collect();
        let routes: Vec<String> = items(u, "routes")
            .iter()
            .map(|r| {
                format!(
                    "{} {} -> {}",
                    r["method"].as_str().unwrap_or(""),
                    r["path"].as_str().unwrap_or(""),
                    r["handler"].as_str().unwrap_or("")
                )
            })
            .collect();
        let explain = self
            .review_read(
                "classify/explain",
                &HashMap::from([("unitId".into(), unit_id.to_owned())]),
                data,
            )
            .ok();
        let (callers, total_callers) = incoming.remove(unit_id).unwrap_or_default();
        let (callees, total_callees) = outgoing.remove(unit_id).unwrap_or_default();
        let mut out = json!({
            "unitId": unit_id,
            "evidenceRef": {"kind":"unit","id":unit_id},
            "ruleTrace":codial_classifier::diagnostics::trace(u),
            "projectId": u["projectId"],
            "stack": u["stack"],
            "fqn": u["fqn"],
            "symbol": u["symbol"],
            "kind": u["kind"],
            "role": u["role"],
            "fingerprint": fingerprint(u),
            "annotations": items(&u["signals"], "annotations"),
            "superTypes": items(&u["signals"], "superTypes"),
            "fields": fields,
            "routes": routes,
            "methods": methods,
            "totalMethods": total_methods,
            "truncated": truncated,"nextMethodOffset":(end<total_methods).then_some(end),
            "strongCallers": callers,
            "totalStrongCallers": total_callers,
            "strongCallersTruncated": total_callers > 12,
            "strongCallees": callees,
            "totalStrongCallees": total_callees,
            "strongCalleesTruncated": total_callees > 12,
        });
        if let Some(doc) = u["doc"].as_str().filter(|s| !s.is_empty()) {
            out["doc"] = json!(doc);
        }
        if let Some(exp) = explain {
            out["decisions"] = exp["decisions"].clone();
            out["methodDecisions"] = exp["methodDecisions"].clone();
            out["staleOverride"] = exp["staleOverride"].clone();
        }
        Ok(out)
    }

    pub fn source_excerpt(
        &self,
        data: &Value,
        unit_id: &str,
        method_filter: Option<&str>,
        reason: &str,
    ) -> Result<Value> {
        ensure!(
            !reason.trim().is_empty(),
            "调用 codial_source_excerpt 必须填写 reason，说明缺少哪项结构化依据"
        );
        let u = items(data, "units")
            .iter()
            .find(|u| u["id"] == unit_id)
            .context("未找到指定代码单元")?;
        let pid = u["projectId"].as_str().context("单元缺少 projectId")?;
        let rel_file = u["file"].as_str().context("单元缺少文件路径")?;
        let proj = self
            .config
            .projects
            .iter()
            .find(|p| p.id.0 == pid)
            .context("单元所属工程不存在")?;
        let proj_root = {
            let p = PathBuf::from(&proj.path);
            if p.is_absolute() {
                p
            } else {
                self.root.join(p)
            }
        };
        let canon_root = fs::canonicalize(&proj_root).context("工程目录不可访问")?;
        let full_path = fs::canonicalize(proj_root.join(rel_file)).context("源文件不可访问")?;
        ensure!(
            full_path.starts_with(&canon_root),
            "禁止读取工程目录之外的文件"
        );
        let content = fs::read_to_string(&full_path).context("读取源文件失败")?;
        let all_lines: Vec<&str> = content.lines().collect();
        let total_file_lines = all_lines.len();

        let (start_line, end_line) = if let Some(mkey) = method_filter {
            let m = items(u, "methods")
                .iter()
                .find(|m| method_key(m) == mkey || m["name"] == mkey)
                .with_context(|| format!("单元 `{unit_id}` 中未找到方法 `{mkey}`"))?;
            let s = m["span"]["startLine"].as_u64().unwrap_or(1) as usize;
            let e = m["span"]["endLine"].as_u64().unwrap_or(s as u64 + 40) as usize;
            (s.saturating_sub(3).max(1), e.min(total_file_lines))
        } else {
            let s = u["span"]["startLine"].as_u64().unwrap_or(1) as usize;
            let e = (s + 49).min(total_file_lines);
            (s.max(1), e)
        };

        let slice_start = start_line.saturating_sub(1).min(total_file_lines);
        let slice_end = end_line.min(total_file_lines);
        let raw_span_lines = slice_end.saturating_sub(slice_start);
        let mut buf = String::new();
        let mut returned = 0usize;
        let mut truncated = false;
        for (idx, line) in all_lines[slice_start..slice_end].iter().enumerate() {
            if returned >= MAX_EXCERPT_LINES {
                truncated = true;
                break;
            }
            let formatted = format!("{:>4} | {line}\n", start_line + idx);
            if buf.len() + formatted.len() > MAX_EXCERPT_BYTES {
                truncated = true;
                break;
            }
            buf.push_str(&formatted);
            returned += 1;
        }
        Ok(json!({
            "unitId": unit_id,
            "method": method_filter,
            "startLine": start_line,
            "endLine": start_line + returned.saturating_sub(1),
            "linesReturned": returned,
            "totalSpanLines": raw_span_lines,
            "truncated": truncated,
            "reason": reason.trim(),
            "excerpt": buf
        }))
    }

    pub fn layer_status(&self, data: &Value, project_id: Option<&str>) -> Result<Value> {
        let reviews = codial_classifier::storage::reviews::load(&self.root)?;
        let graph = super::workbench_view::project(data, &self.config);
        let projected = super::projected_config(data, &self.config);
        let changes = codial_classifier::incremental::ChangeSet::evaluate(
            data,
            &graph,
            &reviews,
            &projected.extra,
            project_id,
        );
        let mut projects_summary = Vec::new();
        let mut human_pending = 0usize;
        let mut rule_conflicts = 0usize;
        let mut l3_pending = 0usize;
        let mut l3_human = 0usize;
        let mut total_units = 0usize;
        let mut parse_issues = 0usize;
        let mut review_queue_total = 0u64;
        let mut unclassified = 0usize;
        let mut low_confidence = 0usize;
        let mut stale_overrides = 0usize;
        let mut conflicted_methods = 0usize;
        let mut upstream_feedback = 0usize;
        let mut total_chains = 0usize;
        let mut confirmed_modules = 0usize;
        let mut auto_modules = 0usize;
        let mut module_drafts = 0usize;

        for p in &self.config.projects {
            let pid = p.id.0.as_str();
            let Some(change) = changes.projects.get(pid) else {
                continue;
            };
            let p_l1_pending = change.l1.pending as u64;
            review_queue_total += p_l1_pending;
            let count = |tag: &str| {
                change
                    .l1
                    .reason_counts
                    .get(tag)
                    .copied()
                    .unwrap_or_default()
            };
            unclassified += change.l1.unclassified;
            low_confidence += change.l1.low_confidence;
            stale_overrides += count("stale-override");
            rule_conflicts += count("rule-conflict");
            conflicted_methods += count("conflicted-methods");
            upstream_feedback += count("upstream-feedback");
            human_pending += change.l1.human_pending;
            l3_pending += change.l3.pending;
            l3_human += change.l3.human_pending;
            let p_units = change.l1.total_units;
            let p_parse = items(data, "parseIssues")
                .iter()
                .filter(|i| i["projectId"] == pid)
                .count();
            let p_chains = change.l3.total_chains;
            let p_confirmed = change.l3.confirmed_modules;
            let p_auto = change.l3.auto_modules;
            let p_draft = self
                .config
                .extra
                .get("moduleDrafts")
                .and_then(|v| v.get(pid))
                .is_some();
            total_units += p_units;
            parse_issues += p_parse;
            total_chains += p_chains;
            confirmed_modules += p_confirmed;
            auto_modules += p_auto;
            if p_draft {
                module_drafts += 1;
            }
            projects_summary.push(json!({
                "projectId": pid,
                "name": p.name.as_deref().unwrap_or(pid),
                "totalUnits": p_units,
                "parseIssues": p_parse,
                "facts":codial_classifier::facts::Facts::new(data,pid).summary(),
                "l1Pending": p_l1_pending,"reasonCounts":change.l1.reason_counts,
                "l1HumanPending": change.l1.human_pending,
                "l3Pending": change.l3.pending,
                "totalChains": p_chains,
                "confirmedModules": p_confirmed,
                "autoModules": p_auto,
                "hasPendingDraft": p_draft
            }));
        }

        let business_domains = items(&graph, "businessDomains").len();
        let pending_bd = graph.get("pending");
        let feedback_count = self
            .config
            .extra
            .get("layerFeedback")
            .and_then(Value::as_array)
            .map(|arr| arr.iter().filter(|f| f["status"] != "resolved").count())
            .unwrap_or(0);
        Ok(json!({
            "projectId": project_id,
            "projects": projects_summary,
            "l0": {
                "totalUnits": total_units,
                "parseIssues": parse_issues
            },
            "l1": {
                "reviewQueueTotal": review_queue_total,
                "humanPending": human_pending,
                "ruleConflicts": rule_conflicts,
                "unclassified": unclassified,
                "lowConfidence": low_confidence,
                "staleOverrides": stale_overrides,
                "conflictedMethods": conflicted_methods,
                "upstreamFeedback": upstream_feedback
            },
            "l3": {
                "pending": l3_pending,
                "humanPending": l3_human,
                "totalChains": total_chains,
                "confirmedModules": confirmed_modules,
                "autoModules": auto_modules,
                "pendingDrafts": module_drafts
            },
            "l5": {
                "pending": changes.l5.unassigned.len() + changes.l5.dirty.len(),
                "humanPending": changes.l5.human.len(),
                "businessDomains": business_domains,
                "hasPendingDraft": pending_bd.is_some(),
                "pendingStale": pending_bd.and_then(|p| p["stale"].as_bool()).unwrap_or(false)
            },
            "openFeedback": feedback_count
        }))
    }
}
