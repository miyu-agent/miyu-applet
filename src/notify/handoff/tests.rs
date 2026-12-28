use std::sync::mpsc::{Receiver, channel};

use super::super::tests::Own;
use super::*;
use crate::instance::Claim;

const LONG: Duration = Duration::from_secs(10);
const SHORT: Duration = Duration::from_millis(100);

fn message(title: &str) -> Message {
    Message::parse(
        serde_json::json!({"v": 1, "title": title})
            .to_string()
            .as_bytes(),
    )
    .unwrap()
}

/// 放一个写着 `at` 时刻的文件进去。
fn put(own: &Own, at: SystemTime, pid: u32, text: &[u8]) -> PathBuf {
    let dir = notes(&own.0);
    folder::private(&dir).unwrap();
    let path = dir.join(format!("{}-{pid}.json", nanos(at)));
    // 同真的那样先写旁边的再改名，不让人读到半截。
    let temporary = path.with_extension("tmp");
    std::fs::write(&temporary, text).unwrap();
    std::fs::rename(&temporary, &path).unwrap();
    path
}

/// 目录里除了锁文件还剩几个。
fn left(own: &Own) -> usize {
    std::fs::read_dir(notes(&own.0))
        .unwrap()
        .filter(|entry| entry.as_ref().unwrap().file_name() != LOCK)
        .count()
}

/// 扫一趟，交回取到的；没扫完的算失败。
fn swept(own: &Own, now: SystemTime) -> Vec<Message> {
    let got = std::cell::RefCell::new(Vec::new());
    assert!(scan(&notes(&own.0), now, |message| got
        .borrow_mut()
        .push(message)));
    got.into_inner()
}

fn tray(own: &Own) -> (RecommendedWatcher, Receiver<Message>) {
    let (send, receive) = channel();
    let watcher = listen(&own.0, move |message| {
        if send.send(message).is_err() {
            // 测试已经看完了。
        }
    })
    .unwrap();
    (watcher, receive)
}

#[test]
fn a_note_is_taken_once_and_leaves_nothing() {
    let own = Own::new("taken");
    let (_watching, got) = tray(&own);
    assert!(hand(&notes(&own.0), &message("一"), LONG).unwrap());
    assert_eq!(got.recv_timeout(LONG).unwrap(), message("一"));
    assert!(got.recv_timeout(SHORT).is_err(), "只弹一遍");
    assert_eq!(left(&own), 0);
}

#[test]
fn notes_in_a_burst_all_arrive() {
    let own = Own::new("burst");
    let (_watching, got) = tray(&own);
    for n in 0..12 {
        let text = message(&n.to_string()).to_json();
        put(&own, SystemTime::now(), n, text.as_bytes());
    }
    let mut titles: Vec<u32> = (0..12)
        .map(|_| got.recv_timeout(LONG).unwrap().title.parse().unwrap())
        .collect();
    titles.sort_unstable();
    assert_eq!(titles, (0..12).collect::<Vec<_>>());
}

/// 没人取（老托盘、托盘卡住了）：拿回来，托盘以后也看不到它。
#[test]
fn a_note_nobody_takes_is_taken_back() {
    let own = Own::new("back");
    assert!(!hand(&notes(&own.0), &message("一"), SHORT).unwrap());
    assert_eq!(left(&own), 0);
    assert_eq!(swept(&own, SystemTime::now()), []);
}

/// 到点的那一刻托盘正好来取：不管谁先，只有一头弹。两头都是锁里看到还在就算自己的、不看删没删成，所以锁不管用的话 Linux 上也会
/// 弹两遍（macOS 的 APFS 上原来就是：一边删、一边改名都成功）。
#[test]
fn a_note_is_never_shown_by_both_sides() {
    let own = Own::new("race");
    folder::private(&notes(&own.0)).unwrap();
    let (mut by_tray, mut by_helper) = (0, 0);
    for round in 0..1000 {
        let dir = notes(&own.0);
        let wait = Duration::from_millis(1);
        let helper = std::thread::spawn(move || hand(&dir, &message("一"), wait).unwrap());
        // 前后错开着来，多数落在到点的前后。
        std::thread::sleep(Duration::from_micros(800 + round % 40 * 15));
        let mut took = 0;
        while !helper.is_finished() {
            took += swept(&own, SystemTime::now()).len();
        }
        took += swept(&own, SystemTime::now()).len();
        let taken = helper.join().unwrap();
        assert_eq!(took, usize::from(taken), "第 {round} 回");
        match taken {
            true => by_tray += 1,
            false => by_helper += 1,
        }
    }
    println!("tray {by_tray}, helper {by_helper}");
    assert_eq!(left(&own), 0);
}

/// 锁一直被占着（托盘卡死在里面）：那一头按时说交出去了，不自己弹；托盘缓过来以后，过了多久都弹，只弹一遍。
#[test]
fn a_note_behind_a_stuck_lock_is_shown_late_and_once() {
    let own = Own::new("stuck");
    let dir = notes(&own.0);
    folder::private(&dir).unwrap();
    let held = Guard::take(&dir, SHORT).unwrap().unwrap();
    let started = Instant::now();
    assert!(hand(&dir, &message("一"), SHORT).unwrap());
    let took = started.elapsed();
    assert!(took >= SHORT + LOCK_WAIT, "{took:?}");
    assert!(took < SHORT + LOCK_WAIT * 2, "{took:?}");
    assert!(!scan(&dir, SystemTime::now(), |_| panic!("没有锁不取")));
    drop(held);
    let late = SystemTime::now() + Duration::from_secs(3600);
    assert_eq!(swept(&own, late), [message("一")]);
    assert_eq!(swept(&own, late), []);
    assert_eq!(left(&own), 0);
}

/// 锁只是占了一会儿：那一头等得到。托盘没取走的拿回来自己弹，取走了的算托盘的。
#[test]
fn a_lock_let_go_in_time_decides_as_usual() {
    for taken in [false, true] {
        let own = Own::new(if taken { "brief-taken" } else { "brief" });
        let dir = notes(&own.0);
        folder::private(&dir).unwrap();
        let held = Guard::take(&dir, SHORT).unwrap().unwrap();
        let helper = {
            let dir = dir.clone();
            std::thread::spawn(move || hand(&dir, &message("一"), SHORT / 2).unwrap())
        };
        std::thread::sleep(SHORT * 2);
        if taken {
            for entry in std::fs::read_dir(&dir).unwrap() {
                take(&entry.unwrap().path(), SystemTime::now());
            }
        }
        drop(held);
        assert_eq!(helper.join().unwrap(), taken);
        assert_eq!(left(&own), 0);
    }
}

/// 托盘来取时锁被占着：过一会儿再取，不用等下一条来。
#[test]
fn a_tray_that_finds_the_lock_taken_comes_back() {
    let own = Own::new("again");
    let dir = notes(&own.0);
    folder::private(&dir).unwrap();
    let held = Guard::take(&dir, SHORT).unwrap().unwrap();
    let (_watching, got) = tray(&own);
    assert!(hand(&dir, &message("一"), SHORT).unwrap());
    std::thread::sleep(LOCK_WAIT);
    assert!(got.try_recv().is_err());
    drop(held);
    assert_eq!(got.recv_timeout(LONG).unwrap(), message("一"));
    assert!(got.recv_timeout(SHORT).is_err());
}

/// 托盘起来时：旧的清掉、不补弹；刚放进来、那一头还在等的照样弹。
#[test]
fn a_starting_tray_clears_old_notes_and_keeps_the_fresh_one() {
    let own = Own::new("old");
    let now = SystemTime::now();
    let text = message("旧").to_json();
    put(&own, now - Duration::from_secs(60), 1, text.as_bytes());
    put(&own, now + Duration::from_secs(3600), 2, text.as_bytes());
    put(&own, now, 3, message("新").to_json().as_bytes());
    let (_watching, got) = tray(&own);
    assert_eq!(got.recv_timeout(LONG).unwrap(), message("新"));
    assert!(got.recv_timeout(SHORT).is_err());
    assert_eq!(left(&own), 0);
}

#[test]
fn half_written_and_leftover_files_wait_until_they_are_old() {
    let own = Own::new("temporary");
    let dir = notes(&own.0);
    folder::private(&dir).unwrap();
    for name in ["1-1.tmp", "1-1.keep"] {
        std::fs::write(dir.join(name), "x").unwrap();
    }
    assert_eq!(swept(&own, SystemTime::now()), []);
    assert_eq!(left(&own), 2);
    assert_eq!(swept(&own, SystemTime::now() + LEFTOVER * 2), []);
    assert_eq!(left(&own), 0);
}

#[test]
fn bad_notes_are_removed_without_stopping_the_rest() {
    let own = Own::new("bad");
    let now = SystemTime::now();
    put(&own, now, 1, b"{");
    put(&own, now, 2, &vec![b' '; LIMIT as usize + 1]);
    let good = put(&own, now, 3, message("好").to_json().as_bytes());
    std::fs::write(notes(&own.0).join("x.json"), "{}").unwrap();
    assert_eq!(swept(&own, now), [message("好")]);
    assert!(is_gone(&good));
    assert_eq!(left(&own), 0);
}

/// 符号链接：删掉链接，不读、不动它指的文件。
#[cfg(unix)]
#[test]
fn a_symlink_is_removed_and_not_followed() {
    let own = Own::new("link");
    let outside = own.0.join("outside");
    std::fs::write(&outside, message("外面").to_json()).unwrap();
    let now = SystemTime::now();
    folder::private(&notes(&own.0)).unwrap();
    let link = notes(&own.0).join(format!("{}-1.json", nanos(now)));
    std::os::unix::fs::symlink(&outside, &link).unwrap();
    assert_eq!(swept(&own, now), []);
    assert!(is_gone(&link));
    assert!(outside.exists());
}

#[cfg(unix)]
#[test]
fn notes_are_readable_only_by_the_owner() {
    use std::os::unix::fs::PermissionsExt;
    let own = Own::new("mode");
    let dir = notes(&own.0);
    folder::private(&dir).unwrap();
    let file = dir.join("1-1.tmp");
    write_private(&file, b"x").unwrap();
    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!((mode(&dir), mode(&file)), (0o700, 0o600));
    drop(Guard::take(&dir, SHORT).unwrap());
    assert_eq!(mode(&dir.join(LOCK)), 0o600);
    assert!(write_private(&file, b"y").is_err(), "已经有的不盖");
}

/// 看托盘在不在：没有锁文件的不建，没人拿着的不算在；几个同时看的不互相当成托盘；看完托盘照样起得来。
#[test]
fn looking_for_the_tray_never_takes_its_place() {
    let own = Own::new("lock");
    assert!(!to_tray(&own.0, "k", &message("一"), SHORT));
    assert_eq!(std::fs::read_dir(&own.0).unwrap().count(), 0);
    let held = instance::claim(&own.0, "k").unwrap();
    assert!(instance::is_running(&own.0, "k").unwrap());
    assert!(!instance::is_running(&own.0, "other").unwrap());
    drop(held);
    let other = std::fs::File::open(own.0.join("k.lock")).unwrap();
    other.try_lock_shared().unwrap();
    assert!(!instance::is_running(&own.0, "k").unwrap());
    drop(other);
    assert!(matches!(
        instance::claim(&own.0, "k").unwrap(),
        Claim::First(_)
    ));
}

/// 锁有人拿着、没人取：一共不超过约定的 2 秒。
#[test]
fn a_tray_that_does_not_know_notes_is_given_up_on_in_time() {
    let own = Own::new("deaf");
    let _held = instance::claim(&own.0, "k").unwrap();
    let started = Instant::now();
    assert!(!to_tray(&own.0, "k", &message("一"), WAIT));
    assert!(started.elapsed() >= WAIT);
    assert_eq!(left(&own), 0);
}

/// 正好 64 KiB、没写 `image`、`body` 的（标题、正文会截短，拿 `tag` 撑大）：补上这几项再写就超过上限，托盘会当太大的删掉。不交接，自己弹。
#[test]
fn a_message_that_grows_past_the_limit_is_not_handed_over() {
    let own = Own::new("grown");
    let (_watching, got) = tray(&own);
    let bare = r#"{"v":1,"title":"t","tag":""}"#.len();
    let filler = "x".repeat(usize::try_from(LIMIT).unwrap() - bare);
    let text = format!(r#"{{"v":1,"title":"t","tag":"{filler}"}}"#);
    assert_eq!(text.len() as u64, LIMIT);
    let message = Message::parse(text.as_bytes()).unwrap();
    assert!(
        !hand(&notes(&own.0), &message, LONG).unwrap(),
        "交了，托盘弹不出来"
    );
    assert!(got.recv_timeout(SHORT).is_err());
    assert_eq!(left(&own), 0);
}
