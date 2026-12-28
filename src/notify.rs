//! `miyu-applet --notify`（图纸 `app.md` 第 5 条）：替终端界面弹一条系统通知。只在 macOS 上有：终端界面自己弹（`osascript`）的算在
//! 「脚本编辑器」名下，点了没用；从应用包里的这个程序弹，系统算在 Miyu 名下，点了切回那个终端。终端界面先看应用包的 `Info.plist` 有
//! `MiyuNotify` 才来调：老的托盘不认识这个参数，会当成普通启动、打开浏览器。
//!
//! 标准输入是一条通知（[`Message`]），交给系统了就在标准输出印一行 `shown`（[`Receipt`]）；没弹成的在标准错误上写原因、非零退出，
//! 绝不走到普通启动。有托盘在跑的交给它弹、由它等人点（[`handoff`]）；没有的自己弹（`mac`），等人点，最多 [`KEEP`]。
//!
//! 只有真的弹、等点击要 macOS（`mac`），别的哪个系统上都编、都测。

use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};
use std::sync::Arc;

use miyu_client::places::{DataRoot, Env};

use crate::{folder, instance};

mod handoff;
#[cfg(target_os = "macos")]
#[expect(
    deprecated,
    reason = "notify-rust 用的就是 NSUserNotificationCenter（系统标成过时），问它弹没弹出来只能问同一个"
)]
mod mac;
mod message;
mod receipt;
#[cfg(any(target_os = "macos", test))]
mod waiting;

pub use handoff::listen;
pub use message::Message;
use receipt::Receipt;

/// 弹一条通知的参数。
const ARG: &str = "--notify";

/// 这个系统上有没有这个功能：没有的不弹、不盯交接的目录。
pub const SUPPORTED: bool = cfg!(target_os = "macos");

/// 参数写错、交来的不是一条通知的退出码（同 [`crate::program::USAGE`]）。
const USAGE: u8 = 2;

/// 切回终端用的系统命令。
const OPEN: &str = "/usr/bin/open";

/// 参数里有 `--notify`：写得对不对。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    /// 只有它一个。
    Run,
    /// 还带着别的，或者写成了 `--notify…`。
    Wrong,
}

/// 照参数（不带程序名）看是不是要弹一条通知。只要有一个以 `--notify` 开头就算，写错了也不当成普通启动。
pub fn asked(args: impl IntoIterator<Item = String>) -> Option<Asked> {
    let args: Vec<String> = args.into_iter().collect();
    if args == [ARG] {
        return Some(Asked::Run);
    }
    args.iter()
        .any(|arg| arg.starts_with(ARG))
        .then_some(Asked::Wrong)
}

/// 照办，交回退出码。
pub fn answer(asked: Asked) -> ExitCode {
    if asked == Asked::Wrong {
        complain("takes no other arguments");
        return ExitCode::from(USAGE);
    }
    if !SUPPORTED {
        complain("is only available on macOS");
        return ExitCode::FAILURE;
    }
    if !in_app() {
        complain("not running from Miyu.app");
        return ExitCode::FAILURE;
    }
    // 照托盘起来时的认法找数据根（`main`），认的是同一把锁。
    let root = DataRoot::locate(&Env::current()).ok();
    let key = instance::key(root.as_ref().map_or(Path::new(""), DataRoot::path));
    let receipt = Arc::new(Receipt::new(std::io::stdout()));
    let own = folder::own_here();
    let (input, own) = (std::io::stdin(), own.as_deref());
    match deliver(input, own, &key, &receipt, alone) {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            complain(&failure.why);
            ExitCode::from(failure.code)
        }
    }
}

/// 没弹成：退出码和原因。
#[derive(Debug, PartialEq, Eq)]
struct Failure {
    code: u8,
    why: String,
}

/// 读一条通知：有托盘在跑的交给它，它取走了就算弹了；没有的、没人取的自己弹（`alone`，由它印 `shown`）。
fn deliver(
    input: impl Read,
    own: Option<&Path>,
    key: &str,
    receipt: &Arc<Receipt>,
    alone: impl FnOnce(&Message, &Arc<Receipt>) -> Result<(), String>,
) -> Result<(), Failure> {
    let failed = |code| move |why| Failure { code, why };
    let message = Message::read(input).map_err(failed(USAGE))?;
    if let Some(own) = own
        && handoff::to_tray(own, key, &message, handoff::WAIT)
    {
        receipt.shown();
        return Ok(());
    }
    alone(&message, receipt).map_err(failed(1))
}

#[cfg(target_os = "macos")]
fn in_app() -> bool {
    mac::in_app()
}

#[cfg(not(target_os = "macos"))]
fn in_app() -> bool {
    false
}

#[cfg(target_os = "macos")]
fn alone(message: &Message, receipt: &Arc<Receipt>) -> Result<(), String> {
    mac::show(message, receipt)
}

#[cfg(not(target_os = "macos"))]
fn alone(_: &Message, _: &Arc<Receipt>) -> Result<(), String> {
    Err("is only available on macOS".to_owned())
}

/// 点了通知：切回那个终端（应用编号，[`Message`] 查过写法）。没有编号的什么都不做，不打开网页。
///
/// # Errors
/// 切不过去，带原因。
pub fn activate(terminal: Option<&str>) -> Result<(), String> {
    terminal.map_or(Ok(()), |id| {
        open(OPEN, id).map_err(|why| format!("could not switch to {id}: {why}"))
    })
}

/// `open -b <编号>`：参数一个一个给，不经过 shell。
fn open(program: &str, id: &str) -> Result<(), String> {
    let status = Command::new(program)
        .args(["-b", id])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|error| error.to_string())?;
    match status.success() {
        true => Ok(()),
        false => Err(status.to_string()),
    }
}

/// 在标准错误上说一句。印了 `shown` 以后调用的那一头多半已经关了管道：写不进去的不管（`eprintln!` 会因此崩掉）。
fn complain(why: &str) {
    if writeln!(std::io::stderr(), "miyu-applet {ARG}: {why}").is_err() {
        // 没人看了。
    }
}

#[cfg(test)]
mod tests;
