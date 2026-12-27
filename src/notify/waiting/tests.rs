use std::cell::Cell;
use std::sync::Arc;

use super::super::tests::Out;
use super::*;

const SHORT: Duration = Duration::from_millis(120);

#[test]
fn shown_is_said_only_once_the_system_has_it() {
    let out = Out::default();
    let receipt = Receipt::new(out.clone());
    let asked = Cell::new(0);
    let shown = confirm(
        &receipt,
        || {
            assert_eq!(out.text(), "", "还没弹出来就说了");
            asked.set(asked.get() + 1);
            if asked.get() == 3 {
                Seen::Ours
            } else {
                Seen::Nothing
            }
        },
        Duration::from_secs(10),
    );
    assert!(shown);
    assert_eq!((asked.get(), out.text().as_str()), (3, "shown\n"));
}

#[test]
fn never_seen_is_a_failure_and_stays_one() {
    let out = Out::default();
    let receipt = Receipt::new(out.clone());
    assert!(!confirm(&receipt, || Seen::Nothing, SHORT));
    receipt.shown();
    assert_eq!(out.text(), "", "说了没弹成以后不再印");
    assert!(!settle(&receipt, Answer::Gone, || panic!("没点")));
}

/// 系统换了没想到的方式改写文字，对不上：多出来一条的，到点也算弹出来了；没到点的先等对得上的。
#[test]
fn a_new_note_with_other_words_counts_only_at_the_limit() {
    let out = Out::default();
    let receipt = Receipt::new(out.clone());
    let started = Instant::now();
    let shown = confirm(
        &receipt,
        || {
            assert_eq!(out.text(), "", "没到点就说了");
            Seen::Other
        },
        SHORT,
    );
    assert!(shown);
    assert!(started.elapsed() >= SHORT);
    assert_eq!(out.text(), "shown\n");
}

/// 多出来过、到点时又没有了的，不算。
#[test]
fn a_new_note_gone_by_the_limit_is_a_failure() {
    let out = Out::default();
    let receipt = Receipt::new(out.clone());
    let asked = Cell::new(false);
    let seen = || match asked.replace(true) {
        false => Seen::Other,
        true => Seen::Nothing,
    };
    assert!(!confirm(&receipt, seen, SHORT));
    assert_eq!(out.text(), "");
}

#[test]
fn a_click_before_anyone_looked_counts_as_shown() {
    let out = Out::default();
    let receipt = Receipt::new(out.clone());
    let clicked = Cell::new(false);
    assert!(settle(&receipt, Answer::Clicked, || clicked.set(true)));
    assert!(clicked.get());
    assert!(confirm(&receipt, || panic!("已经定了，不用再问"), SHORT));
    assert_eq!(out.text(), "shown\n", "只印一行");
}

#[test]
fn closing_does_not_click() {
    let out = Out::default();
    let receipt = Receipt::new(out.clone());
    assert!(settle(&receipt, Answer::Closed, || panic!("没点")));
    assert_eq!(out.text(), "shown\n");
}

/// 库说「不在了」分不出过期还是没弹出来：等看的那个线程定。
#[test]
fn gone_waits_for_the_one_who_looks() {
    let out = Out::default();
    let receipt = Arc::new(Receipt::new(out.clone()));
    let looking = {
        let receipt = Arc::clone(&receipt);
        std::thread::spawn(move || {
            std::thread::sleep(SHORT);
            confirm(&receipt, || Seen::Ours, SHORT)
        })
    };
    assert!(settle(&receipt, Answer::Gone, || panic!("没点")));
    assert!(looking.join().unwrap());
    assert_eq!(out.text(), "shown\n");
}

/// 和终端界面的约定：5 秒内要有结果（托盘没人取、等锁、再自己弹都算在内），留半秒以上起进程；等人点最多 10 分钟。
#[test]
fn the_limits_fit_what_the_terminal_waits_for() {
    use super::super::handoff;
    let slowest = handoff::WAIT + handoff::LOCK_WAIT + CONFIRM;
    assert!(slowest <= Duration::from_millis(4500), "{slowest:?}");
    // 托盘只取那一头还在等的：比那一头最多等的长，又比终端界面放弃得早。
    assert!(handoff::STALE >= (handoff::WAIT + handoff::LOCK_WAIT) * 2);
    assert!(handoff::STALE <= Duration::from_secs(3));
    assert_eq!(KEEP, Duration::from_secs(600));
}

/// 系统会去掉首尾的空白，长的会截短（怎么截的没看过）：都还认得是这一条。
#[test]
fn what_the_system_changed_is_still_the_same_note() {
    let long = "回答完了 ".repeat(100);
    let cut: String = long.chars().take(250).collect();
    let faces = "😀".repeat(600);
    for (ours, theirs) in [
        ("小雨", "小雨".to_owned()),
        ("第一行\n第二行\n", "第一行\n第二行".to_owned()),
        ("第一行\n第二行", "第一行 第二行".to_owned()),
        ("第一行\n第二行", "第一行第二行".to_owned()),
        ("a b　c", "abc".to_owned()),
        ("  前后空格  ", "前后空格".to_owned()),
        ("a\tb\r\nc", "a\tb\nc".to_owned()),
        (&long, cut.clone()),
        (&long, format!("{cut}…")),
        (&long, format!("{cut}...")),
        (&faces, "😀".repeat(512)),
        ("截过的…", "截过的…".to_owned()),
        ("等等...", "等等...".to_owned()),
        ("…", "…".to_owned()),
        ("", String::new()),
        ("", " \n".to_owned()),
    ] {
        assert!(same(ours, &theirs), "{ours:?} {theirs:?}");
    }
}

#[test]
fn another_note_is_not_taken_for_this_one() {
    for (ours, theirs) in [
        ("回答完了", "等你确认"),
        ("回答完了", "回答完了 2"),
        ("回答完了", ""),
        ("回答完了", "…"),
        ("回答完了", " "),
        ("", "回答完了"),
        ("", "…"),
        ("😀", "😁"),
    ] {
        assert!(!same(ours, theirs), "{ours:?} {theirs:?}");
    }
}

/// 到点了：没人理的就退；刚好有了回应的留够时间，让等的那一头切回终端、自己走完。
#[test]
fn an_answer_at_the_last_moment_gets_time_to_finish() {
    let took = |answered: bool| {
        let started = Instant::now();
        retire(|| answered, SHORT, SHORT * 3);
        started.elapsed()
    };
    assert!(took(false) < SHORT * 2);
    assert!(took(true) >= SHORT * 4);
}
