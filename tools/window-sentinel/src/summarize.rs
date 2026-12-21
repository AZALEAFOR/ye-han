//! `summarize` mode: human-readable digest of a report.jsonl.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde_json::Value;

fn s(v: &Value, k: &str) -> String {
    match v.get(k) {
        Some(Value::String(x)) => x.clone(),
        Some(Value::Null) | None => "-".into(),
        Some(other) => other.to_string(),
    }
}

/// Returns the number of violations found.
pub fn run(path: &Path) -> Result<u64, String> {
    let text =
        fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let mut recs = Vec::new();
    for (i, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let v: Value = serde_json::from_str(line).map_err(|e| format!("line {}: {e}", i + 1))?;
        recs.push(v);
    }
    let start = recs.iter().find(|r| r["type"] == "start");
    let end = recs.iter().find(|r| r["type"] == "end");
    let mut by_type: BTreeMap<String, u64> = BTreeMap::new();
    for r in &recs {
        *by_type.entry(s(r, "type")).or_default() += 1;
    }

    println!("== window-sentinel report: {}", path.display());
    if let Some(st) = start {
        println!(
            "watch={} third_party={} strict={} poll_ms={} started={} ignored(self+launchers)={} {}",
            st["watch"],
            st["third_party"],
            st["strict"],
            st["poll_ms"],
            s(st, "utc"),
            st["ignored_pids"],
            st["ignored_names"]
        );
    }
    match end {
        Some(e) => println!(
            "ended={} reason={} duration_ms={} polls={} poll_gap avg/max={}/{} ms snapshot avg/max={}/{} ms",
            s(e, "utc"), s(e, "reason"), e["t_ms"], e["polls"], e["poll_gap_avg_ms"], e["poll_gap_max_ms"],
            e["snapshot_avg_ms"], e["snapshot_max_ms"]
        ),
        None => println!("WARNING: no end record (recording interrupted?)"),
    }
    println!("-- record counts");
    for (k, n) in &by_type {
        println!("   {k:<24} {n}");
    }

    let mut class_counts: BTreeMap<(String, String), u64> = BTreeMap::new();
    for r in recs.iter().filter(|r| r["type"] == "window") {
        let cat = s(r, "category");
        if cat == "tree" || cat == "third_party" {
            *class_counts.entry((cat, s(r, "class"))).or_default() += 1;
        }
    }
    println!("-- window events of the watched tree (category, class -> events)");
    if class_counts.is_empty() {
        println!("   (none)");
    }
    for ((cat, class), n) in &class_counts {
        println!("   {cat:<12} {class:<40} {n}");
    }

    println!("-- processes started in the watched tree");
    let mut any = false;
    for r in recs
        .iter()
        .filter(|r| r["type"] == "process_start" || r["type"] == "baseline_tree_process")
    {
        let cat = s(r, "category");
        if cat != "tree" && cat != "third_party" {
            continue;
        }
        any = true;
        let tag = if r["type"] == "baseline_tree_process" {
            "already running"
        } else {
            "started"
        };
        println!(
            "   t={:>10} ms  pid={:<6} ppid={:<6} {:<12} {:<28} {}  ({tag})",
            r["t_ms"],
            r["pid"],
            r["ppid"],
            cat,
            s(r, "name"),
            s(r, "path")
        );
    }
    if !any {
        println!("   (none — was the watched program actually started? check --watch)");
    }

    let violations: Vec<&Value> = recs.iter().filter(|r| r["type"] == "violation").collect();
    println!("-- VIOLATIONS: {}", violations.len());
    for v in &violations {
        println!(
            "   t={:>10} ms {} kind={} pid={} name={} class={} visible={} image={}",
            v["t_ms"],
            s(v, "utc"),
            s(v, "kind"),
            v["pid"],
            s(v, "name"),
            s(v, "class"),
            s(v, "visible"),
            match (v.get("image"), v.get("path")) {
                (Some(Value::String(i)), _) => i.clone(),
                (_, Some(Value::String(p))) => p.clone(),
                _ => "-".into(),
            }
        );
    }
    let review: Vec<&Value> = recs
        .iter()
        .filter(|r| r["type"] == "foreign_console_window")
        .collect();
    println!(
        "-- console windows OUTSIDE the watched tree (manual review): {}",
        review.len()
    );
    for v in &review {
        println!(
            "   t={:>10} ms event={} class={} pid={} name={} image={}",
            v["t_ms"],
            s(v, "event"),
            s(v, "class"),
            v["pid"],
            s(v, "name"),
            s(v, "image")
        );
    }
    let third: Vec<&Value> = recs
        .iter()
        .filter(|r| r["type"] == "third_party_console")
        .collect();
    println!("-- third-party console activity (not our violation; path cannot be marked end-to-end passed): {}", third.len());
    for v in &third {
        println!(
            "   t={:>10} ms pid={} name={} class={} image/path={}",
            v["t_ms"],
            v["pid"],
            s(v, "name"),
            s(v, "class"),
            if v.get("image").is_some() {
                s(v, "image")
            } else {
                s(v, "path")
            }
        );
    }
    let gone = by_type.get("window_gone").copied().unwrap_or(0);
    if gone > 0 {
        println!("-- note: {gone} window event(s) referred to windows already destroyed when processed (class unknown); see process records for attribution");
    }
    let verdict = if !violations.is_empty() {
        "FAIL"
    } else if !third.is_empty() {
        "PASS for our tree, but third-party console activity: this path is NOT end-to-end passed"
    } else if !review.is_empty() {
        "PASS for our tree, but console windows outside the tree need manual review"
    } else {
        "PASS (no violation)"
    };
    println!("== verdict: {verdict}");
    Ok(violations.len() as u64)
}
