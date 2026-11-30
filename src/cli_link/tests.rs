//! 「安装命令行工具…」（施工 AP-28）：看磁盘定下做什么、交给 `osascript` 的那一句、取消怎么认。真的密码框在 Mac 真机上看。

use std::collections::HashMap;

use super::*;

/// 假的磁盘：`links` 是链接指向哪，`real` 是真实位置。
#[derive(Default)]
struct Fake {
    links: HashMap<PathBuf, PathBuf>,
    real: HashMap<PathBuf, PathBuf>,
}

impl Fake {
    fn link(mut self, from: &str, to: &str, real: &str) -> Fake {
        self.links.insert(from.into(), to.into());
        self.real.insert(from.into(), real.into());
        self
    }
    fn file(mut self, path: &str) -> Fake {
        self.real.insert(path.into(), path.into());
        self
    }
}

impl Disk for Fake {
    fn read_link(&self, path: &Path) -> Option<PathBuf> {
        self.links.get(path).cloned()
    }
    fn canonical(&self, path: &Path) -> Option<PathBuf> {
        self.real.get(path).cloned()
    }
}

const OWN: &str = "/Applications/Miyu.app/Contents/MacOS/miyu";

fn path(dirs: &[&str]) -> Vec<PathBuf> {
    dirs.iter().map(PathBuf::from).collect()
}

#[test]
fn a_link_to_this_app_is_already_installed() {
    let disk = Fake::default().file(OWN).link(LINK, OWN, OWN);
    assert_eq!(
        plan(Path::new(OWN), &path(&["/usr/bin"]), &disk),
        Plan::Installed
    );
}

/// Homebrew 装的 miyu 在 PATH 里、或者在它的两个目录里：不另链。Intel 的 /usr/local/bin/miyu 是 Homebrew 的链接也算。
#[test]
fn a_homebrew_miyu_is_left_to_be_used() {
    let arm = Fake::default().file(OWN).link(
        "/opt/homebrew/bin/miyu",
        "../Cellar/miyu-core/1/bin/miyu",
        "/opt/homebrew/Cellar/miyu-core/1/bin/miyu",
    );
    assert_eq!(
        plan(Path::new(OWN), &path(&["/usr/bin"]), &arm),
        Plan::Homebrew("/opt/homebrew/bin/miyu".into()),
        "PATH 里没有 /opt/homebrew/bin 也看"
    );
    let intel = Fake::default().file(OWN).link(
        LINK,
        "../Cellar/miyu-core/1/bin/miyu",
        "/usr/local/Cellar/miyu-core/1/bin/miyu",
    );
    assert_eq!(
        plan(Path::new(OWN), &[], &intel),
        Plan::Homebrew(LINK.into())
    );
}

/// 安装脚本装在家目录的、别的不是 Homebrew 的 miyu 不挡；/usr/local/bin/miyu 是别人的普通文件的不覆盖，是指向别处的链接的换掉。
#[test]
fn otherwise_it_links_unless_a_plain_file_is_in_the_way() {
    let script = Fake::default().file(OWN).link(
        "/Users/alice/.local/bin/miyu",
        "../lib/miyu/miyu",
        "/Users/alice/.local/lib/miyu/miyu",
    );
    assert_eq!(
        plan(Path::new(OWN), &path(&["/Users/alice/.local/bin"]), &script),
        Plan::Link
    );
    let occupied = Fake::default().file(OWN).file(LINK);
    assert_eq!(plan(Path::new(OWN), &[], &occupied), Plan::Occupied);
    let stale = Fake::default().file(OWN).link(
        LINK,
        "/Applications/Old Miyu.app/Contents/MacOS/miyu",
        "/Applications/Old Miyu.app/Contents/MacOS/miyu",
    );
    assert_eq!(plan(Path::new(OWN), &[], &stale), Plan::Link);
    assert_eq!(
        plan(Path::new(OWN), &[], &Fake::default().file(OWN)),
        Plan::Link
    );
}

/// 交给 osascript 的那一句：路径经 quoted form of 转成 shell 的引号，AppleScript 字面量里的 \ 和 " 转义。
#[test]
fn the_script_quotes_the_path_for_applescript_and_the_shell() {
    let got = script(
        Path::new("/Applications/My \"Miyu\".app/Contents/MacOS/miyu"),
        "Miyu 要链接 \\ 命令",
    );
    assert_eq!(
        got,
        "do shell script \"mkdir -p /usr/local/bin && ln -sfn \" & quoted form of \"/Applications/My \\\"Miyu\\\".app/Contents/MacOS/miyu\" & \" /usr/local/bin/miyu\" with prompt \"Miyu 要链接 \\\\ 命令\" with administrator privileges"
    );
    assert!(cancelled("execution error: User canceled. (-128)\n"));
    assert!(!cancelled(
        "execution error: The operation couldn’t be completed. (-60005)\n"
    ));
}
