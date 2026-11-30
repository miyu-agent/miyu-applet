//! 「检查更新…」（施工 AP-26，图纸 `app.md` 第 4 条；2026-11-30 项目主人定 D-9：只在菜单里点了才查，不定时查）：托盘自己不下载、
//! 不装，照它一贯的做法交给主程序（核心 UP-6）。
//!
//! 1. 在后台线程里跑 `miyu upgrade --check --format json`（托盘自己是预发布版的另加 `--prerelease`），读那一行
//!    `{"current","latest","channel","self","command"}`。
//! 2. 没有新版：消息框说已是最新。
//! 3. 有新版、`miyu upgrade` 自己升得了（`self`）：系统原生的对话框问升不升。点了升级：起 `miyu upgrade --yes --reopen`，跟托盘
//!    脱开（Unix 另开进程组，Windows 不挂控制台、新进程组），输出写进数据根的 `var/log/upgrade.log`；托盘自己退出（升级完由
//!    `--reopen` 重新打开它；Windows 的 MSI 装完自己打开）。
//! 4. 有新版、自己升不了（AUR、Homebrew，没有安装标记的）：消息框写要敲的那条命令，没有命令的写去哪下。
//! 5. 查不成的（主程序找不到、超时、退出码不是 0、读不懂）：出错的消息框，带 `miyu` 标准错误的最后几行。

use std::fs::File;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use crate::actions::Ctx;
use crate::app::Event;
use crate::program::{self, Ran, RunError};
use crate::text::{Text, key};
use crate::{actions, log};

/// 查最多等多久：要读一次 GitHub 的发行版订阅、下一份校验和清单。
const CHECK_LIMIT: Duration = Duration::from_secs(60);

/// `miyu upgrade --check --format json` 的那一行（核心 `internal/blueprint/cli/upgrade.md`「只看不升」）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checked {
    /// 现在这一版。
    pub current: String,
    /// 比现在新的最新一版；没有的是空的。
    pub latest: Option<String>,
    /// `miyu upgrade` 能不能自己升（`self`）。
    pub upgrades_itself: bool,
    /// 要人敲的命令；没有安装标记的是空的。
    pub command: Option<String>,
}

/// 查完以后要做的。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Next {
    /// 已是最新：说一句。
    UpToDate(String),
    /// 有新版、能自己升：问升不升。
    Offer {
        /// 现在这一版。
        current: String,
        /// 新的那一版。
        latest: String,
    },
    /// 有新版、自己升不了：说要敲的命令（没有的说去哪下）。
    Tell {
        /// 现在这一版。
        current: String,
        /// 新的那一版。
        latest: String,
        /// 要敲的命令。
        command: Option<String>,
    },
}

impl Checked {
    /// 读那一行：`current`、`self` 必须有，`latest`、`command` 可以是 `null`。
    ///
    /// # Errors
    /// 不是 JSON、少了必须有的。
    pub fn parse(line: &str) -> Result<Checked, String> {
        let value: serde_json::Value =
            serde_json::from_str(line).map_err(|error| format!("{error}: {line}"))?;
        let text = |name: &str| value[name].as_str().map(str::to_owned);
        Ok(Checked {
            current: text("current").ok_or_else(|| format!("no current: {line}"))?,
            latest: text("latest"),
            upgrades_itself: value["self"]
                .as_bool()
                .ok_or_else(|| format!("no self: {line}"))?,
            command: text("command"),
        })
    }

    /// 照这一行定下一步。
    pub fn next(self) -> Next {
        match (self.latest, self.upgrades_itself) {
            (None, _) => Next::UpToDate(self.current),
            (Some(latest), true) => Next::Offer {
                current: self.current,
                latest,
            },
            (Some(latest), false) => Next::Tell {
                current: self.current,
                latest,
                command: self.command,
            },
        }
    }
}

/// 预发布版的托盘（`2026.11.0-rc.6` 这样）查的时候连预发布一起算：演练装的人升到下一个 rc。
pub fn prerelease(version: &str) -> bool {
    version.contains('-')
}

/// 查的参数。
pub fn check_args(version: &str) -> Vec<&'static str> {
    let mut args = vec!["upgrade", "--check", "--format", "json"];
    if prerelease(version) {
        args.push("--prerelease");
    }
    args
}

/// 升级的参数：不问（托盘已经问过了），做完重新打开托盘。
pub fn upgrade_args(version: &str) -> Vec<&'static str> {
    let mut args = vec!["upgrade", "--yes", "--reopen"];
    if prerelease(version) {
        args.push("--prerelease");
    }
    args
}

/// 照跑完的结果读那一行；没成的交回给人看的一句。
///
/// # Errors
/// 退出码不是 0、超时、起不来、印的不是那一行。
pub fn read(got: &Result<Ran, RunError>, text: &Text) -> Result<Checked, String> {
    match got {
        Ok(ran) if ran.code == Some(0) => {
            let out = String::from_utf8_lossy(&ran.stdout);
            let line = out
                .lines()
                .rfind(|line| !line.trim().is_empty())
                .unwrap_or_default();
            Checked::parse(line)
        }
        Ok(ran) => Err(program::tail(&ran.stderr)),
        Err(RunError::Timeout) => Err(text.get(key::TIMEOUT).to_owned()),
        Err(RunError::Spawn(error) | RunError::Wait(error)) => Err(error.to_string()),
    }
}

/// 一句话里的 `{名字}` 换成值。
pub fn fill(line: &str, values: &[(&str, &str)]) -> String {
    values.iter().fold(line.to_owned(), |line, (name, value)| {
        line.replace(&format!("{{{name}}}"), value)
    })
}

/// 「检查更新…」点了。
pub fn check(ctx: &Ctx) {
    let ctx = ctx.clone();
    let spawned = std::thread::Builder::new()
        .name("update".into())
        .spawn(move || check_now(&ctx));
    if let Err(error) = spawned {
        log::line(&format!("could not start update: {error}"));
    }
}

/// 同 [`check`]，在调的这个线程里做。
fn check_now(ctx: &Ctx) {
    let Some(miyu) = ctx.miyu.as_deref() else {
        actions::tell(&ctx.text, key::NO_PROGRAM, "");
        return;
    };
    let version = env!("CARGO_PKG_VERSION");
    let got = program::run(miyu, &check_args(version), CHECK_LIMIT);
    log::line(&format!(
        "update check: {:?}",
        got.as_ref().map(|ran| ran.code)
    ));
    let checked = match read(&got, &ctx.text) {
        Ok(checked) => checked,
        Err(why) => {
            actions::tell(&ctx.text, key::UPDATE_FAILED, &why);
            return;
        }
    };
    match checked.next() {
        Next::UpToDate(current) => info(
            &ctx.text,
            &fill(ctx.text.get(key::UPDATE_LATEST), &[("current", &current)]),
        ),
        Next::Tell {
            current,
            latest,
            command,
        } => {
            let lead = fill(
                ctx.text.get(key::UPDATE_AVAILABLE),
                &[("latest", &latest), ("current", &current)],
            );
            let how = match command {
                Some(command) => format!("{}\n{command}", ctx.text.get(key::UPDATE_COMMAND)),
                None => ctx.text.get(key::UPDATE_DOWNLOAD).to_owned(),
            };
            info(&ctx.text, &format!("{lead}\n\n{how}"));
        }
        Next::Offer { current, latest } => {
            let lead = fill(
                ctx.text.get(key::UPDATE_AVAILABLE),
                &[("latest", &latest), ("current", &current)],
            );
            if offered(
                &ctx.text,
                &format!("{lead}\n\n{}", ctx.text.get(key::UPDATE_ASK)),
            ) {
                upgrade(ctx, miyu, version);
            }
        }
    }
}

/// 起 `miyu upgrade --yes --reopen`、托盘退出；起不来的说一句，托盘留着。
fn upgrade(ctx: &Ctx, miyu: &Path, version: &str) {
    let log_file = ctx
        .root
        .as_ref()
        .map(|root| root.logs().join("upgrade.log"));
    match launch(miyu, &upgrade_args(version), log_file.as_deref()) {
        Ok(()) => {
            log::line("upgrade started, the tray leaves and comes back when it is done");
            ctx.post.send(Event::Exit);
        }
        Err(error) => {
            log::line(&format!("upgrade not started: {error}"));
            actions::tell(&ctx.text, key::UPGRADE_FAILED, &error.to_string());
        }
    }
}

/// 起主程序、跟托盘脱开、不等它：标准输入接空，输出写进 `log_file`（没有的接空）。
fn launch(miyu: &Path, args: &[&str], log_file: Option<&Path>) -> std::io::Result<()> {
    let mut command = program::command(miyu);
    command.args(args).stdin(Stdio::null());
    match log_file.map(File::create).transpose()? {
        Some(file) => {
            command.stdout(file.try_clone()?).stderr(file);
        }
        None => {
            command.stdout(Stdio::null()).stderr(Stdio::null());
        }
    }
    detach(&mut command);
    // 不等它：它跑的时候托盘已经退了。
    command.spawn().map(drop)
}

/// Unix：另开一个进程组，托盘退出、会话里的信号都不连带它。
#[cfg(unix)]
fn detach(command: &mut Command) {
    use std::os::unix::process::CommandExt;
    command.process_group(0);
}

/// Windows：不挂控制台、新进程组（`DETACHED_PROCESS`、`CREATE_NEW_PROCESS_GROUP`）。
#[cfg(windows)]
fn detach(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    command.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
}

/// 说一句（消息框，只有「确定」）。在后台线程里调。
fn info(text: &Text, message: &str) {
    let shown = rfd::MessageDialog::new()
        .set_title(text.get(key::UPDATE))
        .set_description(message)
        .set_level(rfd::MessageLevel::Info)
        .set_buttons(rfd::MessageButtons::Ok)
        .show();
    log::line(&format!("update said: {shown:?}"));
}

/// 问升不升：点了「升级」的交回真。在后台线程里调。
fn offered(text: &Text, message: &str) -> bool {
    let upgrade = text.get(key::UPDATE_UPGRADE).to_owned();
    let shown = rfd::MessageDialog::new()
        .set_title(text.get(key::UPDATE))
        .set_description(message)
        .set_level(rfd::MessageLevel::Info)
        .set_buttons(rfd::MessageButtons::OkCancelCustom(
            upgrade.clone(),
            text.get(key::UPDATE_LATER).to_owned(),
        ))
        .show();
    log::line(&format!("upgrade offered: {shown:?}"));
    matches!(
        shown,
        rfd::MessageDialogResult::Ok | rfd::MessageDialogResult::Yes
    ) || shown == rfd::MessageDialogResult::Custom(upgrade)
}

#[cfg(test)]
mod tests;
