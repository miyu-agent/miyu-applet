//! 「关于 Miyu」（图纸 `app.md` 第 4 条）：托盘、核心、网页三样的版本，系统原生的消息框里写出来。
//!
//! - 托盘：这个程序编的时候的版本。
//! - 核心：`miyu --version` 回的那一行。
//! - 网页：核心软件包列表里 `webui` 那一项（2026-11-12 起包编号不带 `miyu-`）的版本（连着核心时托盘记着的，[`crate::link::Report::Web`]），就是核心真用的那一份：
//!   出厂的、系统源加装的（`/usr/share/miyu/packages/`）、装上的（数据根 `opt/`），核心照层挑（核心设计 60，2026-11-05：分包以后
//!   核心的资源目录挪到 `/usr/lib/miyu/`，照资源目录读不到系统源装的网页）。没连上过核心的退回资源目录里网页包清单的 `version`
//!   （打包时写进去的）。
//!
//! 不写编译时钉的提交号（施工 AP-27，2026-11-30 项目主人定）：那不是正在跑的那一份，核心是 Homebrew、安装脚本装的或者被新核心接管过
//! 时就对不上，长提交号在消息框里还折成好几行。

use std::path::Path;

use crate::program;
use crate::text::{Text, key};

/// 网页包的编号：软件包列表里它的 `package`，资源目录 `packages/` 下它的文件夹名（`packaging/stage.py` 的 `WEB_PACKAGE`）。
pub const WEB_PACKAGE: &str = "webui";

/// `miyu --version` 回的：第一行去掉开头的程序名（`miyu 0.0.0` → `0.0.0`）。空的交 `None`。
pub fn core_version(stdout: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(stdout);
    let mut words = text.lines().next()?.split_whitespace().peekable();
    if words.peek() == Some(&"miyu") {
        words.next();
    }
    let version = words.collect::<Vec<_>>().join(" ");
    (!version.is_empty()).then_some(version)
}

/// 网页包清单里 `[package]` 的 `version`。
pub fn web_version(manifest: &str) -> Option<String> {
    let table = manifest.parse::<toml::Table>().ok()?;
    Some(
        table
            .get("package")?
            .as_table()?
            .get("version")?
            .as_str()?
            .to_owned(),
    )
}

/// 拼消息框里的字：一样一行，不知道的写「未知」。
pub fn describe(text: &Text, app: &str, core: Option<&str>, web: Option<&str>) -> String {
    let unknown = text.get(key::ABOUT_UNKNOWN);
    [
        (key::ABOUT_APP, Some(app)),
        (key::ABOUT_CORE, core),
        (key::ABOUT_WEB, web),
    ]
    .iter()
    .map(|(name, version)| format!("{}: {}", text.get(name), version.unwrap_or(unknown)))
    .collect::<Vec<_>>()
    .join("\n")
}

/// 照这台机器找齐三样，拼好。`web` 是连着核心时记下的网页版本，没有的照资源目录找。要调一次 `miyu --version`，在后台线程里调。
pub fn gather(text: &Text, miyu: Option<&Path>, web: Option<String>) -> String {
    let core =
        miyu.and_then(
            |miyu| match program::run(miyu, program::VERSION, program::VERSION_LIMIT) {
                Ok(ran) if ran.code == Some(0) => core_version(&ran.stdout),
                Ok(ran) => {
                    crate::log::line(&format!("miyu --version exited {:?}", ran.code));
                    None
                }
                Err(error) => {
                    crate::log::line(&format!("miyu --version: {error:?}"));
                    None
                }
            },
        );
    let web = web.or_else(|| web_manifest().as_deref().and_then(web_version));
    describe(
        text,
        env!("CARGO_PKG_VERSION"),
        core.as_deref(),
        web.as_deref(),
    )
}

/// 资源目录里网页包的清单；资源目录照核心找它的办法找（程序旁边的 `resources/`、上一级的 `share/miyu/`……）。
fn web_manifest() -> Option<String> {
    let env = miyu_client::places::Env::current();
    let resources = miyu_client::places::ResourceRoot::locate(&env).ok()?;
    let path = resources
        .path()
        .join("packages")
        .join(WEB_PACKAGE)
        .join("package.toml");
    std::fs::read_to_string(path).ok()
}

#[cfg(test)]
mod tests;
