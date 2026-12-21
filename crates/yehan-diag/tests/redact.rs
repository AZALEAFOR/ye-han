use std::borrow::Cow;

use yehan_diag::{parse_line, redact};

fn r(s: &str) -> String {
    redact(s).into_owned()
}

const CASES: &[(&str, &str)] = &[
    // untouched
    ("已找到游戏，正在启动", "已找到游戏，正在启动"),
    ("版本 2.13.1 已就绪", "版本 2.13.1 已就绪"),
    (
        "2026-12-22T08:00:00.123456Z  INFO yehan_core: 状态 phase=idle",
        "2026-12-22T08:00:00.123456Z  INFO yehan_core: 状态 phase=idle",
    ),
    (
        "pid=12345 耗时 850ms 端口 443",
        "pid=12345 耗时 850ms 端口 443",
    ),
    (
        "D:\\Desktop\\第五人格登陆器\\target\\a05",
        "D:\\Desktop\\第五人格登陆器\\target\\a05",
    ),
    (
        "E:\\FeverApps\\dwrg\\dwrg.exe",
        "E:\\FeverApps\\dwrg\\dwrg.exe",
    ),
    (
        "toolchain 1.100.1-x86_64-pc-windows-msvc",
        "toolchain 1.100.1-x86_64-pc-windows-msvc",
    ),
    (
        "https://example.com/api/v1/users/profile/settings",
        "https://example.com/api/v1/users/profile/settings",
    ),
    (
        "CREATE_NO_WINDOW_FLAG_FOR_CHILD_PROCESSES",
        "CREATE_NO_WINDOW_FLAG_FOR_CHILD_PROCESSES",
    ),
    ("gameId 73，渠道 bilibili", "gameId 73，渠道 bilibili"),
    // URLs
    (
        "打开 fevergames://mygame/?gameId=73",
        "打开 fevergames://mygame/?<redacted>",
    ),
    (
        "https://a.example.com/login?ticket=abc&uid=9#frag 之后",
        "https://a.example.com/login?<redacted> 之后",
    ),
    (
        "see https://x.test/p#section",
        "see https://x.test/p?<redacted>",
    ),
    // e-mail
    (
        "账号 someone.name+tag@example.co.uk 登录",
        "账号 <email> 登录",
    ),
    // phone & long digits
    ("手机13812345678已绑定", "手机<phone>已绑定"),
    ("call 15900001111.", "call <phone>."),
    ("uid=1234567 订单 98765432109876", "uid=<n> 订单 <n>"),
    ("ts=1766400000000", "ts=<n>"),
    ("12345678901 不是手机号", "<n> 不是手机号"),
    // tokens
    (
        "token=eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9",
        "token=<token>",
    ),
    (
        "hex 9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08",
        "hex <token>",
    ),
    (
        "b64 dGhpcyBpcyBhIHNlY3JldCB2YWx1ZQ/x+abc12==",
        "b64 <token>",
    ),
    (
        "uuid 550e8400-e29b-41d4-a716-446655440000 ok",
        "uuid <token> ok",
    ),
    // user profile
    (
        "C:\\Users\\张三\\AppData\\Roaming\\com.yehan.launcher",
        "C:\\Users\\<user>\\AppData\\Roaming\\com.yehan.launcher",
    ),
    ("c:/users/Bob Smith/Desktop", "c:/users/<user>/Desktop"),
    ("C:\\Users\\张三 的目录", "C:\\Users\\<user> 的目录"),
    (
        "path=C:\\\\Users\\\\li\\\\x",
        "path=C:\\\\Users\\\\<user>\\\\x",
    ),
    (
        "C:\\Users\\Administrator\\AppData",
        "C:\\Users\\<user>\\AppData",
    ),
];

#[test]
fn redaction_table() {
    for (input, expected) in CASES {
        assert_eq!(&r(input), expected, "input: {input}");
    }
}

#[test]
fn idempotent() {
    let extra = [
        "zz-1234567ab12-cd34-ef56-ab78-cd90-ef12",
        "a@b.cc?x=1 https://u:p@h.test/?q=13812345678",
        "C:\\Users\\<user>\\x ?<redacted> <token> <n> <phone> <email>",
        "",
        "   ",
    ];
    for input in CASES.iter().map(|c| c.0).chain(extra) {
        let once = r(input);
        assert_eq!(r(&once), once, "input: {input}");
    }
}

#[test]
fn borrowed_when_clean() {
    assert!(matches!(redact("纯中文日志 2.13.1"), Cow::Borrowed(_)));
    assert!(matches!(
        redact("ts 2026-12-22T08:00:00.1Z"),
        Cow::Borrowed(_)
    ));
}

#[test]
fn parses_own_format() {
    let l = parse_line("2026-12-22T08:00:00.123456Z  INFO yehan_store: 已写入备份 file=yehan-manual-1766400000000.db\n");
    assert_eq!(l.at, "2026-12-22T08:00:00.123456Z");
    assert_eq!(l.level, "INFO");
    assert_eq!(l.target, "yehan_store");
    assert_eq!(l.message, "已写入备份 file=yehan-manual-<n>.db");

    let l =
        parse_line("2026-12-22T08:00:00.123456Z ERROR login{id=3}: yehan_core::flow: 失败: 超时");
    assert_eq!(l.level, "ERROR");
    assert_eq!(l.target, "yehan_core::flow");
    assert_eq!(l.message, "失败: 超时");

    for bad in [
        "garbage line",
        "2026-12-22 INFO x: y",
        "2026-12-22T08:00:00.123456Z LOUD x: y",
        "续行 13812345678",
    ] {
        let l = parse_line(bad);
        assert!(
            l.at.is_empty() && l.level.is_empty() && l.target.is_empty(),
            "{bad}"
        );
        assert!(!l.message.contains("13812345678"));
    }
}
