#!/usr/bin/env python3
"""
Zero-shot / calibration evaluator for pplx-decider-flash on Codial UnitClassifyInput v1 JSONL.

Usage:
  1) Export dataset from a Codial workspace:
       codial --root <workspace> export-classify --output dataset.jsonl
  2) Run evaluation against an OpenAI-compatible or Ollama endpoint:
       python tooling/eval_pplx_decider.py --dataset dataset.jsonl \
         --base-url http://localhost:11434/v1 \
         --model pplx-decider-flash \
         --out-report report.json
"""

import argparse
import json
import math
import os
import sys
import urllib.request
from collections import Counter, defaultdict

LABELS = ["entry", "function", "foundation", "data", "support"]

SYSTEM_PROMPT = (
    "You are an architectural classifier for multi-language software repositories. "
    "Given a JSON description of a single code unit (identity, objective facts, and graph context), "
    "classify it into exactly one of the 5 architectural roles:\n"
    "- entry: external trigger or boundary entry (HTTP controller/router, MQ consumer, cron/CLI trigger, UI route page)\n"
    "- function: core business logic or orchestration between entries and exits (service, use-case, domain processor)\n"
    "- foundation: outbound boundary/infrastructure adapter (DB mapper/repository, HTTP/RPC client, cache/MQ/storage client)\n"
    "- data: passive data carrier or schema (DTO, VO, Entity, Request/Response model, TypeScript interface, Pydantic BaseModel)\n"
    "- support: cross-cutting reusable helper, utility, config, middleware, shared UI component\n"
    "Respond ONLY with a JSON object containing probabilities for all 5 roles summing to 1.0: "
    '{"entry":0.0,"function":0.0,"foundation":0.0,"data":0.0,"support":0.0}'
)


def call_model(base_url: str, api_key: str, model: str, unit_input: dict, timeout: int = 30) -> dict:
    url = base_url.rstrip("/") + "/chat/completions"
    payload = {
        "model": model,
        "temperature": 0.0,
        "response_format": {"type": "json_object"},
        "messages": [
            {"role": "system", "content": SYSTEM_PROMPT},
            {"role": "user", "content": json.dumps(unit_input, ensure_ascii=False)},
        ],
    }
    headers = {"Content-Type": "application/json"}
    if api_key:
        headers["Authorization"] = f"Bearer {api_key}"
    req = urllib.request.Request(
        url,
        data=json.dumps(payload).encode("utf-8"),
        headers=headers,
        method="POST",
    )
    with urllib.request.urlopen(req, timeout=timeout) as resp:
        data = json.loads(resp.read().decode("utf-8"))
    content = data["choices"][0]["message"]["content"]
    raw = json.loads(content)
    probs = {k: float(raw.get(k, 0.0)) for k in LABELS}
    total = sum(max(v, 0.0) for v in probs.values())
    if total > 0:
        probs = {k: max(v, 0.0) / total for k, v in probs.items()}
    return probs


def compute_metrics(pairs: list[tuple[str, str]]) -> dict:
    if not pairs:
        return {"count": 0, "accuracy": 0.0, "macro_f1": 0.0, "per_class": {}}
    correct = sum(1 for y, p in pairs if y == p)
    per_class = {}
    f1s = []
    for label in LABELS:
        tp = sum(1 for y, p in pairs if y == label and p == label)
        fp = sum(1 for y, p in pairs if y != label and p == label)
        fn = sum(1 for y, p in pairs if y == label and p != label)
        prec = tp / (tp + fp) if (tp + fp) else 0.0
        rec = tp / (tp + fn) if (tp + fn) else 0.0
        f1 = (2 * prec * rec / (prec + rec)) if (prec + rec) else 0.0
        support = tp + fn
        per_class[label] = {
            "precision": round(prec, 4),
            "recall": round(rec, 4),
            "f1": round(f1, 4),
            "support": support,
        }
        if support > 0:
            f1s.append(f1)
    return {
        "count": len(pairs),
        "accuracy": round(correct / len(pairs), 4),
        "macro_f1": round(sum(f1s) / len(f1s), 4) if f1s else 0.0,
        "per_class": per_class,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description="Evaluate pplx-decider-flash on Codial JSONL")
    parser.add_argument("--dataset", required=True, help="Path to UnitClassifyInput v1 JSONL")
    parser.add_argument("--base-url", default=os.environ.get("CLASSIFIER_BASE_URL", "http://localhost:11434/v1"))
    parser.add_argument("--api-key", default=os.environ.get("CLASSIFIER_API_KEY", ""))
    parser.add_argument("--model", default=os.environ.get("CLASSIFIER_MODEL", "pplx-decider-flash"))
    parser.add_argument("--limit", type=int, default=0, help="Optional max samples to evaluate")
    parser.add_argument("--out-report", default="", help="Optional JSON report path")
    args = parser.parse_args()

    samples = []
    with open(args.dataset, "r", encoding="utf-8") as f:
        for line in f:
            line = line.strip()
            if not line:
                continue
            row = json.loads(line)
            if row.get("label") in LABELS:
                samples.append(row)
    if args.limit > 0:
        samples = samples[: args.limit]
    if not samples:
        print("No labeled samples found in dataset.", file=sys.stderr)
        return 1

    all_pairs = []
    by_lang = defaultdict(list)
    confusion = {y: Counter() for y in LABELS}
    detailed = []

    for idx, row in enumerate(samples, 1):
        unit_input = row["input"]
        gold = row["label"]
        meta = row.get("meta", {})
        lang = unit_input["identity"].get("language", "unknown")
        probs = call_model(args.base_url, args.api_key, args.model, unit_input)
        pred = max(LABELS, key=lambda k: probs[k])
        p1 = probs[pred]
        all_pairs.append((gold, pred))
        by_lang[lang].append((gold, pred))
        confusion[gold][pred] += 1
        detailed.append({
            "unitId": unit_input["identity"]["id"],
            "language": lang,
            "gold": gold,
            "pred": pred,
            "p1": round(p1, 4),
            "ruleRole": meta.get("ruleRole"),
            "ruleConfidence": meta.get("ruleConfidence", 0.0),
        })
        if idx % 20 == 0 or idx == len(samples):
            print(f"[{idx}/{len(samples)}] evaluated...", file=sys.stderr)

    # Sweep T_skip threshold curve (rule vs model routing)
    curve = []
    for t_skip in [0.70, 0.80, 0.85, 0.90, 0.95, 0.99]:
        routed_pairs = []
        called = 0
        for item in detailed:
            if item["ruleRole"] in LABELS and item["ruleConfidence"] >= t_skip:
                routed_pairs.append((item["gold"], item["ruleRole"]))
            else:
                called += 1
                routed_pairs.append((item["gold"], item["pred"]))
        m = compute_metrics(routed_pairs)
        curve.append({
            "t_skip": t_skip,
            "model_call_ratio": round(called / len(detailed), 4),
            "accuracy": m["accuracy"],
            "macro_f1": m["macro_f1"],
        })

    report = {
        "model": args.model,
        "overall": compute_metrics(all_pairs),
        "by_language": {lang: compute_metrics(pairs) for lang, pairs in sorted(by_lang.items())},
        "confusion_matrix": {y: {p: confusion[y][p] for p in LABELS} for y in LABELS},
        "threshold_curve": curve,
    }
    text = json.dumps(report, ensure_ascii=False, indent=2)
    if args.out_report:
        with open(args.out_report, "w", encoding="utf-8") as f:
            f.write(text)
        print(f"Report written to {args.out_report}")
    else:
        print(text)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
