//! 「检查更新…」（施工 AP-26）：读核心 `miyu upgrade --check --format json` 的那一行、定下一步、拼参数、填字。消息框、真的升级在
//! 真机上看（rc.6 以后）。

use super::*;
use crate::text::Lang;

fn ran(code: i32, stdout: &str, stderr: &str) -> Result<Ran, RunError> {
    Ok(Ran {
        code: Some(code),
        stdout: stdout.as_bytes().to_vec(),
        stderr: stderr.as_bytes().to_vec(),
    })
}

/// 照核心 UP-6 印的那一行读（键的先后不论）：有新版能自己升的问，自己升不了的说命令，没有标记的说去哪下，没有新版的说已是最新。
#[test]
fn the_check_line_decides_what_comes_next() {
    let text = Text::of(Lang::Zh);
    let read_one = |line: &str| {
        read(&ran(0, &format!("{line}\n"), ""), &text)
            .unwrap()
            .next()
    };
    assert_eq!(
        read_one(
            r#"{"channel":"deb","command":"miyu upgrade","current":"2026.11.0","latest":"2026.11.1","self":true}"#
        ),
        Next::Offer {
            current: "2026.11.0".into(),
            latest: "2026.11.1".into()
        }
    );
    assert_eq!(
        read_one(
            r#"{"channel":"aur","command":"paru -Syu","current":"2026.11.0","latest":"2026.11.1","self":false}"#
        ),
        Next::Tell {
            current: "2026.11.0".into(),
            latest: "2026.11.1".into(),
            command: Some("paru -Syu".into())
        }
    );
    assert_eq!(
        read_one(
            r#"{"channel":null,"command":null,"current":"2026.11.0","latest":"2026.11.1","self":false}"#
        ),
        Next::Tell {
            current: "2026.11.0".into(),
            latest: "2026.11.1".into(),
            command: None
        }
    );
    assert_eq!(
        read_one(
            r#"{"channel":"script","command":"miyu upgrade","current":"2026.11.1","latest":null,"self":true}"#
        ),
        Next::UpToDate("2026.11.1".into())
    );
}

/// 查不成的交回给人看的一句：`miyu` 的报错、超时、读不懂的那一行。
#[test]
fn a_failed_check_says_why() {
    let text = Text::of(Lang::En);
    assert_eq!(
        read(&ran(1, "", "miyu: GitHub answered HTTP 429\n"), &text),
        Err("miyu: GitHub answered HTTP 429".to_string())
    );
    assert_eq!(
        read(&Err(RunError::Timeout), &text),
        Err(text.get(key::TIMEOUT).to_string())
    );
    let broken = read(&ran(0, "already up to date (2026.11.0)\n", ""), &text).unwrap_err();
    assert!(broken.contains("already up to date"), "{broken}");
    let partial = read(&ran(0, r#"{"latest":null}"#, ""), &text).unwrap_err();
    assert!(partial.contains("no current"), "{partial}");
}

/// 预发布版的托盘连预发布一起查、一起升；升级不问（托盘问过了），做完重新打开托盘。
#[test]
fn the_arguments_follow_the_tray_version() {
    assert_eq!(
        check_args("2026.11.0"),
        ["upgrade", "--check", "--format", "json"]
    );
    assert_eq!(
        check_args("2026.11.0-rc.6"),
        ["upgrade", "--check", "--format", "json", "--prerelease"]
    );
    assert_eq!(upgrade_args("2026.11.0"), ["upgrade", "--yes", "--reopen"]);
    assert_eq!(
        upgrade_args("2026.11.0-rc.6"),
        ["upgrade", "--yes", "--reopen", "--prerelease"]
    );
}

/// 三种语言的字里，版本换得进去，不留 `{…}`。
#[test]
fn every_language_fills_in_the_versions() {
    for lang in [Lang::Zh, Lang::En, Lang::Ja] {
        let text = Text::of(lang);
        for line_key in [key::UPDATE_LATEST, key::UPDATE_AVAILABLE] {
            let line = fill(
                text.get(line_key),
                &[("current", "2026.11.0"), ("latest", "2026.11.1")],
            );
            assert!(line.contains("2026.11."), "{lang:?} {line_key}: {line}");
            assert!(!line.contains('{'), "{lang:?} {line_key}: {line}");
        }
    }
}
