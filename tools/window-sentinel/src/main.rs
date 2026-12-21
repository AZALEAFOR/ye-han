//! window-sentinel — proves or disproves console windows during a QA scenario.
//!
//! Exit codes: 0 = no violation (or GUI for `subsystem`), 2 = violation (or not GUI), 1 = tool error.

mod pe;
mod procs;
mod record;
mod summarize;
mod util;

use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "\
window-sentinel record --watch <glob> [--watch <glob>...] [--third-party <glob>...]
                       [--seconds N] [--out report.jsonl] [--stop-file path]
                       [--ready-file path] [--strict] [--poll-ms 5]
window-sentinel subsystem <exe>
window-sentinel summarize <report.jsonl>

Exit codes: 0 no violation / GUI, 2 violation / not GUI, 1 tool error.";

fn parse_record(args: &[String]) -> Result<record::Opts, String> {
    let mut o = record::Opts {
        watch: Vec::new(),
        third_party: Vec::new(),
        seconds: 30.0,
        out: PathBuf::from("report.jsonl"),
        stop_file: None,
        ready_file: None,
        strict: false,
        poll_ms: 5,
    };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = |name: &str| {
            it.next()
                .cloned()
                .ok_or_else(|| format!("{name} needs a value"))
        };
        match a.as_str() {
            "--watch" => o.watch.push(val("--watch")?),
            "--third-party" => o.third_party.push(val("--third-party")?),
            "--seconds" => o.seconds = val("--seconds")?.parse().map_err(|_| "bad --seconds")?,
            "--out" => o.out = PathBuf::from(val("--out")?),
            "--stop-file" => o.stop_file = Some(PathBuf::from(val("--stop-file")?)),
            "--ready-file" => o.ready_file = Some(PathBuf::from(val("--ready-file")?)),
            "--poll-ms" => o.poll_ms = val("--poll-ms")?.parse().map_err(|_| "bad --poll-ms")?,
            "--strict" => o.strict = true,
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    if o.watch.is_empty() {
        return Err("at least one --watch <glob> is required".into());
    }
    Ok(o)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result: Result<bool, String> = match args.first().map(String::as_str) {
        Some("record") => parse_record(&args[1..])
            .and_then(record::run)
            .map(|v| v == 0),
        Some("summarize") => match args.get(1) {
            Some(p) => summarize::run(&PathBuf::from(p)).map(|v| v == 0),
            None => Err("summarize needs a report path".into()),
        },
        Some("subsystem") => match args.get(1) {
            Some(p) => pe::read_subsystem(&PathBuf::from(p))
                .map_err(|e| format!("{p}: {e}"))
                .map(|s| {
                    println!("{}\t{}", s.label(), p);
                    s == pe::Subsystem::Gui
                }),
            None => Err("subsystem needs an exe path".into()),
        },
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(1);
        }
    };
    match result {
        Ok(true) => ExitCode::from(0),
        Ok(false) => ExitCode::from(2),
        Err(e) => {
            eprintln!("window-sentinel: error: {e}");
            ExitCode::from(1)
        }
    }
}
