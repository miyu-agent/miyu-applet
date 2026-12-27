//! 给调用的那一头的回话：交给系统了印一行 `shown`，没成的不印。一条通知只定一次，先定的算：自己弹的时候等点击的和看弹没弹出来的是两个
//! 线程，谁先知道谁定，不会印两行，也不会说了没弹成以后又印 `shown`。

use std::io::Write;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// 定成了什么。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// 还不知道。
    Unknown,
    /// 交给系统了。
    Shown,
    /// 没弹成。
    Failed,
}

/// 一条通知的回话。
pub struct Receipt(Mutex<Inner>);

struct Inner {
    outcome: Outcome,
    out: Box<dyn Write + Send>,
}

impl Receipt {
    /// `out` 是印 `shown` 的地方（标准输出）。
    pub fn new(out: impl Write + Send + 'static) -> Self {
        Self(Mutex::new(Inner {
            outcome: Outcome::Unknown,
            out: Box::new(out),
        }))
    }

    /// 交给系统了：还没定的印 `shown`、刷出去。
    pub fn shown(&self) {
        let mut inner = self.inner();
        if inner.outcome != Outcome::Unknown {
            return;
        }
        inner.outcome = Outcome::Shown;
        if writeln!(inner.out, "shown")
            .and_then(|()| inner.out.flush())
            .is_err()
        {
            // 那一头已经不看了：通知照样在屏幕上，接着等人点。
        }
    }

    /// 没弹成：还没定的定成没成，交回定下来的是什么。
    #[cfg_attr(
        not(target_os = "macos"),
        allow(dead_code, reason = "只有 macOS 自己弹")
    )]
    pub fn failed(&self) -> Outcome {
        let mut inner = self.inner();
        if inner.outcome == Outcome::Unknown {
            inner.outcome = Outcome::Failed;
        }
        inner.outcome
    }

    /// 现在定成了什么。
    #[cfg_attr(
        not(target_os = "macos"),
        allow(dead_code, reason = "只有 macOS 自己弹")
    )]
    pub fn outcome(&self) -> Outcome {
        self.inner().outcome
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
