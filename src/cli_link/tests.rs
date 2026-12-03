//! 「安装命令行工具…」「移除命令行工具…」（施工 AP-28、AP-29）：看磁盘定下做什么、菜单字、点了以后照两边做什么、交给 `osascript` 的
//! 那一句、取消怎么认。真的密码框在 Mac 真机上看。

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

/// 菜单字照磁盘：链到自己的显示「移除」，Homebrew、被占用、被挪去跑、没装的都显示「安装」。
#[test]
fn the_menu_says_remove_only_when_linked_to_this_app() {
    assert_eq!(Shown::of(&Plan::Installed), Shown::Remove);
    for plan in [
        Plan::Homebrew("/opt/homebrew/bin/miyu".into()),
        Plan::Occupied,
        Plan::Translocated,
        Plan::Link,
    ] {
        assert_eq!(Shown::of(&plan), Shown::Install, "{plan:?}");
    }
    assert_eq!(Shown::Install.key(), key::MENU);
    assert_eq!(Shown::Remove.key(), key::MENU_REMOVE);
    assert_eq!(
        Shown::default(),
        Shown::Install,
        "没看过磁盘的先显示「安装」"
    );
    let linked = Fake::default().file(OWN).link(LINK, OWN, OWN);
    assert_eq!(
        Shown::of(&plan(Path::new(OWN), &[], &linked)),
        Shown::Remove
    );
}

/// 点了照菜单显示的和磁盘上的定：只在链接还指向自己时删，显示「安装」的照旧装或说一句。
#[test]
fn removing_happens_only_while_the_link_is_ours() {
    assert_eq!(act(Shown::Remove, &Plan::Installed), Act::Unlink);
    for plan in [
        Plan::Homebrew(LINK.into()),
        Plan::Occupied,
        Plan::Translocated,
        Plan::Link,
    ] {
        assert_eq!(act(Shown::Remove, &plan), Act::Say(key::GONE), "{plan:?}");
    }
    assert_eq!(
        act(Shown::Install, &Plan::Installed),
        Act::Say(key::INSTALLED)
    );
    assert_eq!(
        act(Shown::Install, &Plan::Homebrew(LINK.into())),
        Act::Say(key::HOMEBREW)
    );
    assert_eq!(
        act(Shown::Install, &Plan::Occupied),
        Act::Say(key::OCCUPIED)
    );
    assert_eq!(
        act(Shown::Install, &Plan::Translocated),
        Act::Say(key::TRANSLOCATED)
    );
    assert_eq!(act(Shown::Install, &Plan::Link), Act::Link);
}

/// 菜单显示「移除」，点的时候链接已经没了（或者换成指向别处的）：不删、不替人装，说没装，菜单改回「安装」。
#[test]
fn a_link_gone_before_the_click_is_told_and_the_menu_flips_back() {
    let gone = Fake::default().file(OWN);
    let now = plan(Path::new(OWN), &[], &gone);
    assert_eq!(act(Shown::Remove, &now), Act::Say(key::GONE));
    assert_eq!(Shown::of(&now), Shown::Install);
    let elsewhere = Fake::default().file(OWN).link(
        LINK,
        "/Applications/Old Miyu.app/Contents/MacOS/miyu",
        "/Applications/Old Miyu.app/Contents/MacOS/miyu",
    );
    let now = plan(Path::new(OWN), &[], &elsewhere);
    assert_eq!(act(Shown::Remove, &now), Act::Say(key::GONE));
    assert_eq!(Shown::of(&now), Shown::Install);
}

/// 移除交给 osascript 的那一句：只删 /usr/local/bin/miyu 这个链接，不删目录；提示照 AppleScript 字面量转义。
#[test]
fn the_unlink_script_removes_only_the_link() {
    assert_eq!(
        unlink_script("移除 \"miyu\" \\ 链接"),
        "do shell script \"rm -f /usr/local/bin/miyu\" with prompt \"移除 \\\"miyu\\\" \\\\ 链接\" with administrator privileges"
    );
}

/// 被系统挪到 AppTranslocation 下跑的（路径里有，或者解开链接以后有）：不链，请人先拖进「应用程序」。
#[test]
fn a_translocated_app_is_not_linked() {
    const MOVED: &str =
        "/private/var/folders/ab/xyz/T/AppTranslocation/0A1B2C3D/d/Miyu.app/Contents/MacOS/miyu";
    let direct = Fake::default().file(MOVED);
    assert_eq!(plan(Path::new(MOVED), &[], &direct), Plan::Translocated);
    let via_var = Fake::default().link(
        "/var/folders/ab/xyz/T/AppTranslocation/0A1B2C3D/d/Miyu.app/Contents/MacOS/miyu",
        MOVED,
        MOVED,
    );
    assert_eq!(
        plan(
            Path::new(
                "/var/folders/ab/xyz/T/AppTranslocation/0A1B2C3D/d/Miyu.app/Contents/MacOS/miyu"
            ),
            &[],
            &via_var
        ),
        Plan::Translocated
    );
    let resolved = Fake::default().link("/Users/alice/Desktop/miyu", MOVED, MOVED);
    assert_eq!(
        plan(Path::new("/Users/alice/Desktop/miyu"), &[], &resolved),
        Plan::Translocated,
        "解开链接以后在 AppTranslocation 下的也算"
    );
    let brew = Fake::default().file(MOVED).link(
        "/opt/homebrew/bin/miyu",
        "../Cellar/miyu-core/1/bin/miyu",
        "/opt/homebrew/Cellar/miyu-core/1/bin/miyu",
    );
    assert_eq!(
        plan(Path::new(MOVED), &[], &brew),
        Plan::Homebrew("/opt/homebrew/bin/miyu".into()),
        "有 Homebrew 的照旧说 Homebrew"
    );
    let installed = Fake::default().file(OWN);
    assert_eq!(
        plan(Path::new(OWN), &[], &installed),
        Plan::Link,
        "「应用程序」里的照常链"
    );
}
