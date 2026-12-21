use std::fs;
use std::io::{Read, Write};
use std::path::Path;

use yehan_core::contract::*;
use yehan_diag::{export_bundle, recent_lines, RedactingWriter};

fn report() -> DiagnosticsReport {
    DiagnosticsReport {
        env: EnvInfo {
            app_version: "0.1.0".into(),
            os: "Windows 10".into(),
            webview2: Some("131.0".into()),
            arch: "x86_64".into(),
            scale_factor: Some(1.25),
        },
        install: InstallationReport {
            status: InstallStatus::Ready,
            game_dir: Some("E:\\FeverApps\\dwrg".into()),
            exe_path: None,
            source: Some(InstallSource::CommonPath),
            signature_ok: true,
            issues: vec![],
            platform: PlatformReport {
                status: PlatformStatus::Ready,
                launcher_path: None,
                protocol_registered: true,
                game_id: 73,
            },
            checked_at: 1,
        },
        network: NetworkState::Online,
        health: DataHealth::Healthy,
        profile_count: 2,
        providers_summary: vec![("official".into(), VerificationStatus::Verified)],
        recent: vec![],
    }
}

fn write_logs(dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    fs::write(
        dir.join("yehan.2026-12-20.log"),
        "2026-12-20T01:00:00.000001Z  INFO yehan_core: 第一天 a@b.com\n\
         这一行不是标准格式 13812345678\n",
    )
    .unwrap();
    fs::write(
        dir.join("yehan.2026-12-21.log"),
        "2026-12-21T01:00:00.000001Z  WARN yehan_platform: 第二天\n\
         \n\
         2026-12-21T02:00:00.000001Z ERROR yehan_store: 第三条 https://h.test/x?k=v\n",
    )
    .unwrap();
    fs::write(
        dir.join("yehan.2026-12-21.1.log"),
        "2026-12-21T03:00:00.000001Z  INFO yehan: 最后一条\n",
    )
    .unwrap();
    // Not ours: must be ignored by reader and exporter.
    fs::write(dir.join("yehan.db"), "SQLite format 3\0secret").unwrap();
    fs::write(dir.join("other.log"), "other 13812345678").unwrap();
}

#[test]
fn recent_lines_newest_files_first_chronological_result() {
    let tmp = tempfile::tempdir().unwrap();
    write_logs(tmp.path());
    let all = recent_lines(tmp.path(), 100);
    let msgs: Vec<_> = all.iter().map(|l| l.message.as_str()).collect();
    assert_eq!(
        msgs,
        vec![
            "第一天 <email>",
            "这一行不是标准格式 <phone>",
            "第二天",
            "第三条 https://h.test/x?<redacted>",
            "最后一条"
        ]
    );
    assert_eq!(all[1].level, "", "malformed line tolerated");
    assert_eq!(all[2].level, "WARN");
    assert_eq!(all[2].target, "yehan_platform");

    let last2 = recent_lines(tmp.path(), 2);
    assert_eq!(
        last2.iter().map(|l| l.message.as_str()).collect::<Vec<_>>(),
        vec!["第三条 https://h.test/x?<redacted>", "最后一条"]
    );
    assert!(recent_lines(tmp.path(), 0).is_empty());
    assert!(recent_lines(&tmp.path().join("missing"), 5).is_empty());
}

#[test]
fn export_bundle_contents_and_rules() {
    let tmp = tempfile::tempdir().unwrap();
    let logs = tmp.path().join("logs");
    write_logs(&logs);
    let out_dir = tmp.path().join("导出 目录");
    fs::create_dir_all(&out_dir).unwrap();

    let path = export_bundle(&logs, &report(), &out_dir.join("夜函诊断.zip")).unwrap();
    assert_eq!(path, out_dir.join("夜函诊断.zip"));
    let mut zip = zip::ZipArchive::new(fs::File::open(&path).unwrap()).unwrap();
    let mut names: Vec<String> = zip.file_names().map(str::to_string).collect();
    names.sort();
    assert_eq!(
        names,
        vec![
            "logs/yehan.2026-12-20.log",
            "logs/yehan.2026-12-21.1.log",
            "logs/yehan.2026-12-21.log",
            "report.json"
        ]
    );
    let mut first = String::new();
    zip.by_name("logs/yehan.2026-12-20.log")
        .unwrap()
        .read_to_string(&mut first)
        .unwrap();
    assert!(first.contains("<email>") && first.contains("<phone>"));
    assert!(!first.contains("a@b.com") && !first.contains("13812345678"));
    let mut json = String::new();
    zip.by_name("report.json")
        .unwrap()
        .read_to_string(&mut json)
        .unwrap();
    assert!(json.contains("\n  \"env\""), "pretty JSON");
    let parsed: DiagnosticsReport = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed, report());

    // no temp files left behind
    let leftovers: Vec<_> = fs::read_dir(&out_dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert_eq!(leftovers.len(), 1, "{leftovers:?}");

    // .zip appended, existing file replaced
    let p2 = export_bundle(&logs, &report(), &out_dir.join("bundle")).unwrap();
    assert_eq!(p2, out_dir.join("bundle.zip"));
    let p3 = export_bundle(&logs, &report(), &out_dir.join("bundle.zip")).unwrap();
    assert_eq!(p3, p2);

    // refuse destinations inside the log dir (incl. via `..` tricks)
    assert!(export_bundle(&logs, &report(), &logs.join("x.zip")).is_err());
    fs::create_dir_all(logs.join("sub")).unwrap();
    assert!(export_bundle(&logs, &report(), &logs.join("sub").join("x.zip")).is_err());
    assert!(export_bundle(
        &logs,
        &report(),
        &out_dir.join("..").join("logs").join("x.zip")
    )
    .is_err());
    assert!(!logs.join("x.zip").exists());
    // missing parent
    assert!(export_bundle(&logs, &report(), &tmp.path().join("nope").join("x.zip")).is_err());
}

#[test]
fn redacting_writer_redacts_before_disk() {
    use tracing_subscriber::fmt::MakeWriter;
    let tmp = tempfile::tempdir().unwrap();
    let w = RedactingWriter::new(tmp.path(), 1024, 7).unwrap();
    {
        let mut ew = w.make_writer();
        ew.write_all(b"2026-12-22T00:00:00.000001Z  INFO yehan: token=")
            .unwrap();
        ew.write_all(b"9f86d081884c7d659a2feaa0c55ad015a3bf4f1b\n")
            .unwrap();
    }
    let files = yehan_diag::rolling::list_log_files(tmp.path());
    let text = fs::read_to_string(&files[0]).unwrap();
    assert_eq!(
        text,
        "2026-12-22T00:00:00.000001Z  INFO yehan: token=<token>\n"
    );
}
