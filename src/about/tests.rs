use super::*;

use crate::text::Lang;

#[test]
fn the_core_version_drops_the_program_name() {
    assert_eq!(core_version(b"miyu 0.0.0\n"), Some("0.0.0".into()));
    assert_eq!(core_version(b"1.2.3"), Some("1.2.3".into()));
    assert_eq!(core_version(b""), None);
    assert_eq!(core_version(b"miyu \n"), None);
}

#[test]
fn the_web_version_comes_from_the_package_table() {
    let manifest = "[package]\nversion = \"0.4.1\"\nid = \"webui\"\n";
    assert_eq!(web_version(manifest), Some("0.4.1".into()));
    assert_eq!(web_version("[package]\nid = \"x\"\n"), None);
    assert_eq!(web_version("version = \"1\"\n"), None);
}

/// 三样各一行，不写提交号（施工 AP-27）；不知道的写「未知」。
#[test]
fn the_message_lists_the_three_versions_only() {
    let text = Text::of(Lang::Zh);
    let message = describe(&text, "0.1.0", Some("0.0.0"), None);
    assert_eq!(message, "托盘: 0.1.0\n核心: 0.0.0\n网页: 未知");
    assert!(!message.contains('@'));
}
