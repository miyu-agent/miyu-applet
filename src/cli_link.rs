//! 「安装命令行工具…」（施工 AP-28，图纸 `app.md` 第 4 条；2026-11-30 项目主人定，照 VS Code 的「Install 'code' command in PATH」）：
//! 只在 macOS 出。桌面版是全家桶，`Miyu.app` 里带着 `miyu` 和终端界面，可是 `.app` 里的程序不在终端的 `PATH` 上；点了把
//! `/usr/local/bin/miyu` 链到 `Miyu.app` 里的 `miyu`。
//!
//! 先看一眼再动手（[`plan`]）：
//! 1. `/usr/local/bin/miyu` 已经指向自己的：说已经装好了。
//! 2. `PATH` 和 Homebrew 的两个目录（`/opt/homebrew/bin`、`/usr/local/bin`）里有 Homebrew 装的 `miyu`（真实位置在 `/opt/homebrew/`
//!    下或者 `Cellar/` 里）：说「你已经用 Homebrew 装了 miyu，终端里会用它」，不另链。
//! 3. `/usr/local/bin/miyu` 是一个不是链接的文件：不覆盖，说一句。
//! 4. 别的：用系统的管理员密码框（`osascript` 的 `do shell script … with administrator privileges`）跑
//!    `mkdir -p /usr/local/bin && ln -sfn <Miyu.app 里的 miyu> /usr/local/bin/miyu`；密码框点了取消的不说话。

use std::path::{Path, PathBuf};

/// 链接的位置。
pub const LINK: &str = "/usr/local/bin/miyu";

/// Homebrew 放程序的两个目录（Apple 芯片、Intel）：`PATH` 里没有的也看。
const BREW_BINS: [&str; 2] = ["/opt/homebrew/bin", "/usr/local/bin"];

/// 菜单和对话框的字（`resources/text/*.toml`）。
pub mod key {
    pub const MENU: &str = "menu.cli";
    pub const INSTALLED: &str = "cli.installed";
    pub const HOMEBREW: &str = "cli.homebrew";
    pub const OCCUPIED: &str = "cli.occupied";
    pub const DONE: &str = "cli.done";
    pub const PROMPT: &str = "cli.prompt";
    pub const FAILED: &str = "error.cli";
}

/// 看了以后要做的。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Plan {
    /// 已经链到自己了。
    Installed,
    /// Homebrew 装的 `miyu`（这一个）：终端里会用它，不另链。
    Homebrew(PathBuf),
    /// `/usr/local/bin/miyu` 是一个不是链接的文件：不覆盖。
    Occupied,
    /// 要链。
    Link,
}

/// 看磁盘的几样：测试换替身。
pub trait Disk {
    /// 链接指向哪里；不是链接、没有的没有。
    fn read_link(&self, path: &Path) -> Option<PathBuf>;
    /// 解开所有链接的真实位置；没有的没有。
    fn canonical(&self, path: &Path) -> Option<PathBuf>;
}

/// 定下要做的：`own` 是 `Miyu.app` 里的 `miyu`，`path` 是 `PATH` 里的目录。
pub fn plan(own: &Path, path: &[PathBuf], disk: &dyn Disk) -> Plan {
    let own_real = disk.canonical(own).unwrap_or_else(|| own.to_path_buf());
    let link = Path::new(LINK);
    if disk
        .read_link(link)
        .is_some_and(|to| to == own || to == own_real)
        || disk.canonical(link).is_some_and(|real| real == own_real)
    {
        return Plan::Installed;
    }
    let dirs = path
        .iter()
        .cloned()
        .chain(BREW_BINS.iter().map(PathBuf::from));
    for candidate in dirs.map(|dir| dir.join("miyu")) {
        let Some(real) = disk.canonical(&candidate) else {
            continue;
        };
        if real != own_real && homebrew(&real) {
            return Plan::Homebrew(candidate);
        }
    }
    match disk.canonical(link).is_some() && disk.read_link(link).is_none() {
        true => Plan::Occupied,
        false => Plan::Link,
    }
}

/// 真实位置是不是 Homebrew 装的：在 `/opt/homebrew/` 下，或者在某个 `Cellar/` 里（Intel 的 `/usr/local/Cellar/`）。
fn homebrew(real: &Path) -> bool {
    real.starts_with("/opt/homebrew") || real.components().any(|part| part.as_os_str() == "Cellar")
}

/// 交给 `osascript -e` 的那一句：提权跑 `mkdir -p`、`ln -sfn`，`own` 经 AppleScript 的 `quoted form of` 转成 shell 的引号，`prompt`
/// 是密码框里的那一句。两样都先照 AppleScript 字面量转义 `\`、`"`。
pub fn script(own: &Path, prompt: &str) -> String {
    let literal = |text: &str| text.replace('\\', "\\\\").replace('"', "\\\"");
    format!(
        "do shell script \"mkdir -p /usr/local/bin && ln -sfn \" & quoted form of \"{}\" & \" {LINK}\" with prompt \"{}\" with administrator privileges",
        literal(&own.display().to_string()),
        literal(prompt),
    )
}

/// 密码框里点了取消：`osascript` 报 `User canceled. (-128)`。
pub fn cancelled(stderr: &str) -> bool {
    stderr.contains("(-128)")
}

/// 真的磁盘。
#[cfg(target_os = "macos")]
struct Real;

#[cfg(target_os = "macos")]
impl Disk for Real {
    fn read_link(&self, path: &Path) -> Option<PathBuf> {
        std::fs::read_link(path).ok()
    }
    fn canonical(&self, path: &Path) -> Option<PathBuf> {
        std::fs::canonicalize(path).ok()
    }
}

/// 「安装命令行工具…」点了：在后台线程里看、问、链，说结果。
#[cfg(target_os = "macos")]
pub fn install(ctx: &crate::actions::Ctx) {
    let ctx = ctx.clone();
    let spawned = std::thread::Builder::new()
        .name("cli-link".into())
        .spawn(move || install_now(&ctx));
    if let Err(error) = spawned {
        crate::log::line(&format!("could not start cli-link: {error}"));
    }
}

/// 同 [`install`]，在调的这个线程里做。
#[cfg(target_os = "macos")]
fn install_now(ctx: &crate::actions::Ctx) {
    use crate::actions::tell;
    let Some(own) = ctx.miyu.as_deref() else {
        tell(&ctx.text, crate::text::key::NO_PROGRAM, "");
        return;
    };
    let path: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).collect())
        .unwrap_or_default();
    let planned = plan(own, &path, &Real);
    crate::log::line(&format!("cli link: {planned:?}"));
    let said = match planned {
        Plan::Installed => key::INSTALLED,
        Plan::Homebrew(_) => key::HOMEBREW,
        Plan::Occupied => key::OCCUPIED,
        Plan::Link => {
            let run = std::process::Command::new("/usr/bin/osascript")
                .args(["-e", &script(own, ctx.text.get(key::PROMPT))])
                .output();
            match run {
                Ok(done) if done.status.success() => key::DONE,
                Ok(done) if cancelled(&String::from_utf8_lossy(&done.stderr)) => {
                    crate::log::line("cli link cancelled at the password prompt");
                    return;
                }
                Ok(done) => {
                    tell(&ctx.text, key::FAILED, &crate::program::tail(&done.stderr));
                    return;
                }
                Err(error) => {
                    tell(&ctx.text, key::FAILED, &error.to_string());
                    return;
                }
            }
        }
    };
    let shown = rfd::MessageDialog::new()
        .set_title("Miyu")
        .set_description(ctx.text.get(said))
        .set_level(rfd::MessageLevel::Info)
        .set_buttons(rfd::MessageButtons::Ok)
        .show();
    crate::log::line(&format!("cli link said {said}: {shown:?}"));
}

#[cfg(test)]
mod tests;
