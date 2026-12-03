//! macOS 上真的看磁盘、弹密码框、说结果；菜单字经界面线程改（[`crate::app::Event::Cli`]）。

use std::path::{Path, PathBuf};

use super::{Act, Disk, Plan, Shown, act, cancelled, key, plan, script, unlink_script};
use crate::actions::{Ctx, tell};
use crate::app::Event;

/// 真的磁盘。
struct Real;

impl Disk for Real {
    fn read_link(&self, path: &Path) -> Option<PathBuf> {
        std::fs::read_link(path).ok()
    }
    fn canonical(&self, path: &Path) -> Option<PathBuf> {
        std::fs::canonicalize(path).ok()
    }
}

/// `PATH` 里的目录。
fn search_path() -> Vec<PathBuf> {
    std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).collect())
        .unwrap_or_default()
}

/// 现在磁盘上是什么样；找不到主程序的当没装。
fn now(ctx: &Ctx) -> Option<Plan> {
    let own = ctx.miyu.as_deref()?;
    Some(plan(own, &search_path(), &Real))
}

/// 菜单那一项现在该显示哪个：托盘起来时、装或移除做完以后各看一次。
pub fn look(ctx: &Ctx) -> Shown {
    now(ctx).as_ref().map_or(Shown::Install, Shown::of)
}

/// 点了菜单那一项（当时显示 `shown`）：在后台线程里看、问、做，说结果。
pub fn click(ctx: &Ctx, shown: Shown) {
    let ctx = ctx.clone();
    let spawned = std::thread::Builder::new()
        .name("cli-link".into())
        .spawn(move || click_now(&ctx, shown));
    if let Err(error) = spawned {
        crate::log::line(&format!("could not start cli-link: {error}"));
    }
}

/// 做完以后说什么。
enum Then {
    /// 不说话（密码框点了取消）。
    Quiet,
    /// 说这一句（键）。
    Say(&'static str),
    /// 弹出错的消息框：头一句的键，下面的细节。
    Fail(&'static str, String),
}

/// 同 [`click`]，在调的这个线程里做。
fn click_now(ctx: &Ctx, shown: Shown) {
    let Some(own) = ctx.miyu.as_deref() else {
        tell(&ctx.text, crate::text::key::NO_PROGRAM, "");
        return;
    };
    let planned = plan(own, &search_path(), &Real);
    let todo = act(shown, &planned);
    crate::log::line(&format!("cli link: shown {shown:?}, {planned:?}, {todo:?}"));
    let then = match todo {
        Act::Say(said) => Then::Say(said),
        Act::Link => admin(
            &script(own, ctx.text.get(key::PROMPT)),
            key::DONE,
            key::FAILED,
        ),
        Act::Unlink => admin(
            &unlink_script(ctx.text.get(key::REMOVE_PROMPT)),
            key::REMOVED,
            key::REMOVE_FAILED,
        ),
    };
    // 做完（取消的、出错的、照磁盘说了一句的也一样）再看一次，菜单照磁盘改；先改菜单再弹框，弹框要等人点。
    ctx.post.send(Event::Cli(look(ctx)));
    match then {
        Then::Quiet => crate::log::line("cli link cancelled at the password prompt"),
        Then::Fail(lead, detail) => tell(&ctx.text, lead, &detail),
        Then::Say(said) => {
            let shown = rfd::MessageDialog::new()
                .set_title("Miyu")
                .set_description(ctx.text.get(said))
                .set_level(rfd::MessageLevel::Info)
                .set_buttons(rfd::MessageButtons::Ok)
                .show();
            crate::log::line(&format!("cli link said {said}: {shown:?}"));
        }
    }
}

/// 用管理员密码框跑 `script`：做成了说 `done`，取消的不说话，出错的弹 `failed`。
fn admin(script: &str, done: &'static str, failed: &'static str) -> Then {
    let run = std::process::Command::new("/usr/bin/osascript")
        .args(["-e", script])
        .output();
    match run {
        Ok(ran) if ran.status.success() => Then::Say(done),
        Ok(ran) if cancelled(&String::from_utf8_lossy(&ran.stderr)) => Then::Quiet,
        Ok(ran) => Then::Fail(failed, crate::program::tail(&ran.stderr)),
        Err(error) => Then::Fail(failed, error.to_string()),
    }
}
