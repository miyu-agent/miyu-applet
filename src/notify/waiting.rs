//! 自己弹的那一条怎么等（`mac`）：库发出去以后一直等到人点了才回来，中间不说发出去了没有。所以另有一个线程问系统「这一条在不在」
//! （[`confirm`]），在了就印 `shown`；等的那一头回来了照 [`settle`] 办。平台的事由调用的给，这里只有先后和时限。

use std::time::{Duration, Instant};

use super::receipt::{Outcome, Receipt};

/// 多久还没在系统里看到就当没弹成：库自己等系统说「弹了」是 2 秒，每 0.5 秒看一次。两边谁先
/// 到都行：库先回来的是 [`Answer::Gone`]，等 [`confirm`] 定。
pub const CONFIRM: Duration = Duration::from_millis(2500);

/// 弹出以后最多等人点多久。
pub const KEEP: Duration = Duration::from_secs(10 * 60);

/// 隔多久问一次。
const POLL: Duration = Duration::from_millis(50);

/// 等的那一头回来了，带着什么。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// 点了。
    Clicked,
    /// 人关掉了。
    Closed,
    /// 不在了，没说为什么：过期了，或者根本没弹出来。
    Gone,
}

/// 发出去以后系统里多出来的是什么。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Seen {
    /// 一条都没多。
    Nothing,
    /// 多了，文字对不上（[`same`]）。
    Other,
    /// 多了，文字对得上。
    Ours,
}

/// 等到系统里有这一条（`delivered`），印 `shown`；别处先定了的照它。交回弹出来了没有。
///
/// 过了 `limit` 还没有对得上的：多出来了一条（[`Seen::Other`]）也算弹出来了，一条都没多才算没弹成。系统可能用没想到的方式改写文字
/// （删换行、删零宽字符、Unicode 规范化、从中间截短），误判成没弹成的话，同样的内容每次都弹两遍。代价是自己没弹成、同一时刻别的
/// `--notify` 或托盘弹成了一条时会误报，少见得多，接受。
pub fn confirm(receipt: &Receipt, mut delivered: impl FnMut() -> Seen, limit: Duration) -> bool {
    let started = Instant::now();
    while receipt.outcome() == Outcome::Unknown {
        let late = started.elapsed() >= limit;
        match delivered() {
            Seen::Ours => receipt.shown(),
            Seen::Other if late => receipt.shown(),
            Seen::Nothing if late => return receipt.failed() == Outcome::Shown,
            Seen::Other | Seen::Nothing => std::thread::sleep(POLL),
        }
    }
    receipt.outcome() == Outcome::Shown
}

/// 等的那一头回来了：点了、关了的一定弹出来过，点了的照 `click` 办；不在了的等 [`confirm`] 定。交回弹出来过没有。
pub fn settle(receipt: &Receipt, answer: Answer, click: impl FnOnce()) -> bool {
    match answer {
        Answer::Clicked => {
            receipt.shown();
            click();
        }
        Answer::Closed => receipt.shown(),
        Answer::Gone => {
            while receipt.outcome() == Outcome::Unknown {
                std::thread::sleep(POLL);
            }
        }
    }
    receipt.outcome() == Outcome::Shown
}

/// 系统里的那一份（`theirs`）是不是送去的这一份（`ours`）。系统存的不一定一字不差：真机上首尾带空白的、太长的都对不上了（送去之前已经
/// 收拾过，`message::tidy`，这里再放宽一层）。空白全去掉再比，系统那份是这份的开头就算，截短时末尾加没加省略号都行。
/// 还认不出的由 [`confirm`] 兜底。
pub fn same(ours: &str, theirs: &str) -> bool {
    let (ours, theirs) = (plain(ours), plain(theirs));
    if ours == theirs {
        return true;
    }
    let start = theirs.trim_end_matches(['…', '.']);
    !start.is_empty() && ours.starts_with(start)
}

/// 空白全去掉：换行换成空格的、整个删掉的都一样。
fn plain(text: &str) -> String {
    text.split_whitespace().collect()
}

/// 等满 `keep` 才回来，回来就该退了。到点时已经有了回应的（`answered`），等的那一头正在切回终端、照样要留一会儿，由它自己走完：再等
/// `finish`，它还没退（卡住了）才回来。
pub fn retire(answered: impl Fn() -> bool, keep: Duration, finish: Duration) {
    std::thread::sleep(keep);
    if answered() {
        std::thread::sleep(finish);
    }
}

#[cfg(test)]
mod tests;
