use std::sync::Mutex;
use std::time::Duration;

use super::*;
use crate::instance::Claim;

/// 收下印出来的字。
#[derive(Clone, Default)]
pub struct Out(Arc<Mutex<Vec<u8>>>);

impl Out {
    pub fn text(&self) -> String {
        String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
    }
}

impl Write for Out {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

const GOOD: &str = r#"{"v":1,"title":"小雨","body":"回答完了","image":null,"activate":"com.apple.Terminal","tag":"s:done"}"#;

/// 托盘自己目录的替身，用完删掉。
pub struct Own(pub std::path::PathBuf);

impl Own {
    pub fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("miyu-applet-notify-{name}-{}", std::process::id()));
        if dir.exists() {
            std::fs::remove_dir_all(&dir).unwrap();
        }
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Own {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.0) {
            eprintln!("could not remove {}: {error}", self.0.display());
        }
    }
}

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|arg| (*arg).to_owned()).collect()
}

#[test]
fn only_the_bare_argument_asks_for_a_notification() {
    assert_eq!(asked(args(&["--notify"])), Some(Asked::Run));
    for wrong in [
        &["--notify", "x"][..],
        &["--autostart", "--notify"],
        &["--notify", "--notify"],
        &["--notify=1"],
        &["--notify-now"],
    ] {
        assert_eq!(asked(args(wrong)), Some(Asked::Wrong), "{wrong:?}");
    }
    assert_eq!(asked(args(&[])), None);
    assert_eq!(asked(args(&["--autostart"])), None);
    assert_eq!(asked(args(&["--version"])), None);
}

/// 没有托盘在跑：自己弹，一次；不在托盘的目录里留东西。
#[test]
fn without_a_tray_it_is_shown_here() {
    let own = Own::new("alone");
    let out = Out::default();
    let receipt = Arc::new(Receipt::new(out.clone()));
    let mut shown = Vec::new();
    deliver(
        GOOD.as_bytes(),
        Some(&own.0),
        "k",
        &receipt,
        |message, receipt| {
            shown.push(message.clone());
            receipt.shown();
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(shown, [Message::parse(GOOD.as_bytes()).unwrap()]);
    assert_eq!(out.text(), "shown\n");
    assert_eq!(std::fs::read_dir(&own.0).unwrap().count(), 0);
}

/// 有托盘在跑：由它弹，这里不弹。
#[test]
fn with_a_tray_the_tray_shows_it() {
    let own = Own::new("tray");
    let Claim::First(_held) = instance::claim(&own.0, "k").unwrap() else {
        panic!("锁该拿得到");
    };
    let (send, receive) = std::sync::mpsc::channel();
    let _listening = listen(&own.0, move |message| send.send(message).unwrap()).unwrap();
    let out = Out::default();
    let receipt = Arc::new(Receipt::new(out.clone()));
    deliver(GOOD.as_bytes(), Some(&own.0), "k", &receipt, |_, _| {
        panic!("托盘已经弹了")
    })
    .unwrap();
    assert_eq!(out.text(), "shown\n");
    let got = receive.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(got, Message::parse(GOOD.as_bytes()).unwrap());
}

/// 坏的什么都不弹、不印 `shown`；弹的那一步没成的同样。
#[test]
fn a_failure_is_an_error_and_never_says_shown() {
    let out = Out::default();
    let receipt = Arc::new(Receipt::new(out.clone()));
    let bad = r#"{"v":1,"title":""}"#;
    let refused = deliver(bad.as_bytes(), None, "k", &receipt, |_, _| {
        panic!("坏的不弹")
    });
    assert_eq!(refused.unwrap_err().code, USAGE);
    let failed = deliver(
        GOOD.as_bytes(),
        None,
        "k",
        &receipt,
        |_, _| Err("no".into()),
    );
    assert_eq!(
        failed,
        Err(Failure {
            code: 1,
            why: "no".to_owned()
        })
    );
    assert_eq!(out.text(), "");
}

/// 参数一个一个给，不经过 shell；失败的说得出来。`sh -b <文件>` 正好也认 `-b`，拿它当替身：名字里的空格、分号原样到。
#[cfg(unix)]
#[test]
fn switching_back_passes_plain_arguments() {
    let own = Own::new("open");
    let script = own.0.join("a b;c");
    std::fs::write(&script, "printf '%s' \"$0\" > \"$0.out\"\n").unwrap();
    let id = script.to_str().unwrap();
    assert_eq!(open("/bin/sh", id), Ok(()));
    assert_eq!(
        std::fs::read_to_string(own.0.join("a b;c.out")).unwrap(),
        id
    );
    std::fs::write(&script, "exit 3\n").unwrap();
    assert!(open("/bin/sh", id).is_err());
    assert!(open("/nowhere/open", id).is_err());
    assert_eq!(activate(None), Ok(()), "没有编号的什么都不做");
}

/// macOS 的新通知接口（UserNotifications 框架）一下都不能碰，原因写在 `mac.rs` 开头：应用用它问过一次授权，旧接口发的就全部被拒，托盘
/// 自己的通知也跟着失效，而且回不去。源码里不许写它，也不许直接依赖它的绑定；notify-rust 的 `preview-macos-un` 走的也是它，同样
/// 不能开（开了锁文件里会多出它的后端 `mac-usernotifications`）。
#[test]
fn the_new_notification_interface_is_never_touched() {
    fn walk(dir: &Path, found: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            match path.is_dir() {
                true => walk(&path, found),
                false if path.extension().is_some_and(|ext| ext == "rs") => found.push(path),
                // 编辑器留下的、别的文件不看。
                false => {}
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    walk(&root.join("src"), &mut files);
    assert!(files.len() > 40, "没扫到源码");
    // 这份文件自己也被扫，名字拆开写。
    let words = [
        ["UNUser", "NotificationCenter"].concat(),
        ["objc2_user", "_notifications"].concat(),
        ["mac_user", "notifications"].concat(),
    ];
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap();
        for word in &words {
            assert!(!text.contains(word), "{} 里有 {word}", file.display());
        }
    }
    let manifest = std::fs::read_to_string(root.join("Cargo.toml")).unwrap();
    for word in [
        "objc2-user-notifications",
        "mac-usernotifications",
        "preview-macos-un",
    ] {
        let used = manifest
            .lines()
            .any(|line| !line.trim_start().starts_with('#') && line.contains(word));
        assert!(!used, "Cargo.toml 里用了 {word}");
    }
    let lock = std::fs::read_to_string(root.join("Cargo.lock")).unwrap();
    assert!(
        !lock.contains("mac-usernotifications"),
        "Cargo.lock 里有新接口的后端"
    );
}
