//! 「安装命令行工具…」「移除命令行工具…」（施工 AP-28、AP-29，图纸 `app.md` 第 4 条；2026-11-30 项目主人定，照 VS Code 的
//! 「Install 'code' command in PATH」）：只在 macOS 出。桌面版是全家桶，`Miyu.app` 里带着 `miyu` 和终端界面，可是 `.app` 里的程序
//! 不在终端的 `PATH` 上；装了把 `/usr/local/bin/miyu` 链到 `Miyu.app` 里的 `miyu`，移除了删掉这个链接。
//!
//! 先看一眼磁盘（[`plan`]）：
//! 1. `/usr/local/bin/miyu` 已经指向自己的：装好了，菜单那一项显示「移除命令行工具…」，别的都显示「安装命令行工具…」（[`Shown`]）。
//! 2. `PATH` 和 Homebrew 的两个目录（`/opt/homebrew/bin`、`/usr/local/bin`）里有 Homebrew 装的 `miyu`（真实位置在 `/opt/homebrew/`
//!    下或者 `Cellar/` 里）：说「你已经用 Homebrew 装了 miyu，终端里会用它」，不另链。
//! 3. `/usr/local/bin/miyu` 是一个不是链接的文件：不覆盖，说一句。
//! 4. 自己是被系统挪到 `AppTranslocation` 下跑的（从下载的地方直接打开、带隔离标记的 `.app`，AP-29）：链过去的路径重启后就没了，
//!    不链，请人先把 Miyu 拖到「应用程序」。
//! 5. 别的：要链。
//!
//! 点了照菜单显示的和磁盘上的定下做什么（[`act`]）：两边对不上的照磁盘办。要动磁盘的用系统的管理员密码框（`osascript` 的
//! `do shell script … with administrator privileges`）跑：装是 `mkdir -p /usr/local/bin && ln -sfn <Miyu.app 里的 miyu>
//! /usr/local/bin/miyu`，移除是 `rm -f /usr/local/bin/miyu`（只删这个链接）。密码框点了取消的不说话。做完再看一次磁盘，菜单照它改。

use std::path::{Path, PathBuf};

/// 链接的位置。
pub const LINK: &str = "/usr/local/bin/miyu";

/// Homebrew 放程序的两个目录（Apple 芯片、Intel）：`PATH` 里没有的也看。
const BREW_BINS: [&str; 2] = ["/opt/homebrew/bin", "/usr/local/bin"];

/// 系统把带隔离标记的 `.app` 挪去跑的地方（`/private/var/folders/…/AppTranslocation/<编号>/d/Miyu.app`）里的那一级目录。
const TRANSLOCATION: &str = "AppTranslocation";

/// 菜单和对话框的字（`resources/text/*.toml`）。
pub mod key {
    pub const MENU: &str = "menu.cli";
    pub const MENU_REMOVE: &str = "menu.cli_remove";
    pub const INSTALLED: &str = "cli.installed";
    pub const HOMEBREW: &str = "cli.homebrew";
    pub const OCCUPIED: &str = "cli.occupied";
    pub const TRANSLOCATED: &str = "cli.translocated";
    pub const DONE: &str = "cli.done";
    pub const PROMPT: &str = "cli.prompt";
    pub const REMOVE_PROMPT: &str = "cli.remove_prompt";
    pub const REMOVED: &str = "cli.removed";
    pub const GONE: &str = "cli.gone";
    pub const FAILED: &str = "error.cli";
    pub const REMOVE_FAILED: &str = "error.cli_remove";
}

/// 看了以后知道的。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Plan {
    /// 已经链到自己了。
    Installed,
    /// Homebrew 装的 `miyu`（这一个）：终端里会用它，不另链。
    Homebrew(PathBuf),
    /// `/usr/local/bin/miyu` 是一个不是链接的文件：不覆盖。
    Occupied,
    /// 自己在 `AppTranslocation` 下跑：链过去的路径重启后就没了，不链。
    Translocated,
    /// 要链。
    Link,
}

/// 菜单那一项显示的。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Shown {
    /// 「安装命令行工具…」。
    #[default]
    Install,
    /// 「移除命令行工具…」。
    Remove,
}

impl Shown {
    /// 照磁盘上的：链到自己的显示「移除」，别的显示「安装」。
    pub fn of(plan: &Plan) -> Self {
        match plan {
            Plan::Installed => Self::Remove,
            _ => Self::Install,
        }
    }

    /// 菜单字的键。
    pub fn key(self) -> &'static str {
        match self {
            Self::Install => key::MENU,
            Self::Remove => key::MENU_REMOVE,
        }
    }
}

/// 点了以后做的。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    /// 不动磁盘，说这一句（键）。
    Say(&'static str),
    /// 用密码框链上。
    Link,
    /// 用密码框删掉链接。
    Unlink,
}

/// 看磁盘的几样：测试换替身。
pub trait Disk {
    /// 链接指向哪里；不是链接、没有的没有。
    fn read_link(&self, path: &Path) -> Option<PathBuf>;
    /// 解开所有链接的真实位置；没有的没有。
    fn canonical(&self, path: &Path) -> Option<PathBuf>;
}

/// 看磁盘：`own` 是 `Miyu.app` 里的 `miyu`，`path` 是 `PATH` 里的目录。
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
    if disk.canonical(link).is_some() && disk.read_link(link).is_none() {
        Plan::Occupied
    } else if translocated(own) || translocated(&own_real) {
        Plan::Translocated
    } else {
        Plan::Link
    }
}

/// 点了菜单那一项：`shown` 是当时显示的，`plan` 是现在磁盘上的。显示「移除」可是已经没链到自己的照磁盘说没装（不替人装）；
/// 显示「安装」可是已经链好了的说装好了。
pub fn act(shown: Shown, plan: &Plan) -> Act {
    match (shown, plan) {
        (Shown::Remove, Plan::Installed) => Act::Unlink,
        (Shown::Remove, _) => Act::Say(key::GONE),
        (Shown::Install, Plan::Installed) => Act::Say(key::INSTALLED),
        (Shown::Install, Plan::Homebrew(_)) => Act::Say(key::HOMEBREW),
        (Shown::Install, Plan::Occupied) => Act::Say(key::OCCUPIED),
        (Shown::Install, Plan::Translocated) => Act::Say(key::TRANSLOCATED),
        (Shown::Install, Plan::Link) => Act::Link,
    }
}

/// 真实位置是不是 Homebrew 装的：在 `/opt/homebrew/` 下，或者在某个 `Cellar/` 里（Intel 的 `/usr/local/Cellar/`）。
fn homebrew(real: &Path) -> bool {
    real.starts_with("/opt/homebrew") || real.components().any(|part| part.as_os_str() == "Cellar")
}

/// 是不是在系统挪去的 `AppTranslocation` 下面。
fn translocated(path: &Path) -> bool {
    path.components()
        .any(|part| part.as_os_str() == TRANSLOCATION)
}

/// AppleScript 字符串字面量：转义 `\`、`"`。
fn literal(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

/// 交给 `osascript -e` 的那一句：提权跑 `mkdir -p`、`ln -sfn`，`own` 经 AppleScript 的 `quoted form of` 转成 shell 的引号，`prompt`
/// 是密码框里的那一句。两样都先照 AppleScript 字面量转义 `\`、`"`。
pub fn script(own: &Path, prompt: &str) -> String {
    format!(
        "do shell script \"mkdir -p /usr/local/bin && ln -sfn \" & quoted form of \"{}\" & \" {LINK}\" with prompt \"{}\" with administrator privileges",
        literal(&own.display().to_string()),
        literal(prompt),
    )
}

/// 移除交给 `osascript -e` 的那一句：提权跑 `rm -f /usr/local/bin/miyu`，只删这个链接，不碰目录。
pub fn unlink_script(prompt: &str) -> String {
    format!(
        "do shell script \"rm -f {LINK}\" with prompt \"{}\" with administrator privileges",
        literal(prompt),
    )
}

/// 密码框里点了取消：`osascript` 报 `User canceled. (-128)`。
pub fn cancelled(stderr: &str) -> bool {
    stderr.contains("(-128)")
}

#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
pub use mac::{click, look};

#[cfg(test)]
mod tests;
