use super::*;

fn parse(text: &str) -> Result<Message, String> {
    Message::parse(text.as_bytes())
}

/// 绝对路径在每个系统上写法不一样。
fn picture() -> PathBuf {
    std::env::temp_dir().join("头像 1.png")
}

#[test]
fn a_whole_message_is_read_and_written_the_same() {
    let text = json!({
        "v": 1, "title": "小雨", "body": "修 CI · 回答完了", "image": picture(),
        "activate": "com.apple.Terminal", "tag": "s:done",
    })
    .to_string();
    let message = parse(&text).unwrap();
    assert_eq!(
        message,
        Message {
            title: "小雨".into(),
            body: "修 CI · 回答完了".into(),
            image: Some(picture()),
            activate: Some("com.apple.Terminal".into()),
            tag: "s:done".into(),
        }
    );
    assert_eq!(parse(&message.to_json()).unwrap(), message);
}

#[test]
fn nulls_and_missing_extras_still_make_a_message() {
    for text in [
        r#"{"v":1,"title":"t","body":"","image":null,"activate":null,"tag":""}"#,
        r#"{"v":1,"title":"t"}"#,
    ] {
        let message = parse(text).unwrap();
        assert_eq!((message.image, message.activate), (None, None));
    }
}

#[test]
fn what_is_not_a_message_is_refused() {
    for text in [
        "",
        "{",
        "[]",
        "null",
        r#"{"title":"t"}"#,
        r#"{"v":2,"title":"t"}"#,
        r#"{"v":"1","title":"t"}"#,
        r#"{"v":1}"#,
        r#"{"v":1,"title":""}"#,
        r#"{"v":1,"title":" \n"}"#,
        r#"{"v":1,"title":5}"#,
        r#"{"v":1,"title":"t","body":[]}"#,
        r#"{"v":1,"title":"t"} x"#,
    ] {
        assert!(parse(text).is_err(), "{text}");
    }
    assert!(Message::parse(&[0xff, 0xfe]).is_err());
}

#[test]
fn the_size_limit_counts_every_byte() {
    let sized = |size: u64| {
        let bare = r#"{"v":1,"title":"t","body":""}"#.len() as u64;
        let filler = "x".repeat((size - bare) as usize);
        format!(r#"{{"v":1,"title":"t","body":"{filler}"}}"#)
    };
    assert!(Message::read(sized(LIMIT).as_bytes()).is_ok());
    assert!(Message::read(sized(LIMIT + 1).as_bytes()).is_err());
    // 没完没了的也只读到上限。
    assert!(Message::read(std::io::repeat(b' ')).is_err());
}

#[test]
fn an_odd_application_or_picture_is_left_out() {
    for id in ["", "a b", "x;y", "../x", "a/b", "终端", "a\n", "a_b"] {
        let text = json!({"v": 1, "title": "t", "activate": id}).to_string();
        assert_eq!(parse(&text).unwrap().activate, None, "{id:?}");
    }
    let text = r#"{"v":1,"title":"t","activate":7,"image":"a.png"}"#;
    let message = parse(text).unwrap();
    assert_eq!((message.activate, message.image), (None, None));
}

#[test]
fn a_tag_cannot_break_a_log_line() {
    let text = r#"{"v":1,"title":"t","tag":"a\nb\u001b[1m"}"#;
    assert_eq!(parse(text).unwrap().tag, "ab[1m");
}

fn units(text: &str) -> usize {
    text.encode_utf16().count()
}

/// 首尾的空白系统不照存（真机上 `"第一行\n第二行\n"`、`"  前后空格  "` 都对不上），送去之前去掉；中间的照留。
#[test]
fn the_ends_are_trimmed_and_the_middle_is_kept() {
    let text =
        json!({"v": 1, "title": "  前后空格  ", "body": "第一行\n第二 \t行\r\n\n"}).to_string();
    let message = parse(&text).unwrap();
    assert_eq!(message.title, "前后空格");
    assert_eq!(message.body, "第一行\n第二 \t行");
    assert_eq!(tidy("a\u{1b}[1m\u{0}b", 80), "a[1mb");
    assert_eq!(tidy(" \n ", 80), "");
}

/// 太长的在字的边界上截短，算上「…」不超过上限；不长的一个字不动。
#[test]
fn long_text_is_cut_between_characters() {
    for one in ["字", "a", "😀", "é"] {
        let whole = one.repeat(40 / units(one));
        assert_eq!(tidy(&whole, 40), whole, "正好到上限的不动");
        let cut = tidy(&one.repeat(2000), 40);
        assert!(units(&cut) <= 40 && units(&cut) >= 38, "{cut}");
        assert!(
            cut.strip_suffix('…')
                .unwrap()
                .chars()
                .all(|c| one.contains(c)),
            "{cut}"
        );
    }
    let text = json!({"v": 1, "title": "字".repeat(500), "body": "😀".repeat(5000)}).to_string();
    let message = parse(&text).unwrap();
    assert_eq!(
        (units(&message.title), units(&message.body)),
        (TITLE, BODY - 1)
    );
    // 截在空白、连字符号（表情拼起来用的）后面的不留它。
    assert_eq!(tidy("ab   cdef", 6), "ab…");
    assert_eq!(tidy("ab\u{200d}cdef", 4), "ab…");
    // 托盘那边再认一遍还是这一条。
    assert_eq!(parse(&message.to_json()).unwrap(), message);
}
