## Miyu 托盘程序（miyu-applet）

这个仓库是 Miyu 的托盘程序 `miyu-applet`：只有托盘图标，没有窗口。界面都在网页里，托盘调主程序的 `miyu web` 用浏览器打开。核心在 [miyu-agent/miyu](https://github.com/miyu-agent/miyu)，网页在 [miyu-agent/miyu-web](https://github.com/miyu-agent/miyu-web)。

桌面版的安装包由核心发版统一出：核心发版产出一份桌面版的暂存目录，`packaging/` 里的脚本照它把核心、网页和托盘打成各个系统的安装包。`pins.toml` 只记着 Windows 安装包另带的 PowerShell 7 的版本和校验值；核心、网页、终端界面、托盘用哪一版由核心仓库的 `heads.toml` 管。这个仓库不再自己发版。

### 常用命令

```bash
cargo fmt --check                                            # 格式
cargo clippy --workspace --all-targets --locked -- -D warnings   # clippy，警告当错
cargo test --workspace --locked --no-fail-fast               # 测试
python3 -m unittest discover -s packaging/tests              # 打包脚本的测试
cargo xtask licenses                                         # 第三方依赖的许可证，加了、升了依赖时跑
cargo xtask privacy                                          # 被跟踪的文本里有没有带真实用户名的路径
```

Linux 上编托盘要系统的托盘库，装哪些见 `.github/workflows/ci.yml` 里「装托盘要的系统库」那一步。

### 规矩

- **用核心**：只经门面 crate `miyu-client` 用核心（git 依赖），做三件事：找数据根、连核心看状态、拉起核心。别的事调装在旁边的主程序（`miyu web`、`miyu core stop`）。不依赖网页的 crate。缺的东西在核心或网页的仓库提，不在托盘里另写一份。
- **协议**：协议、事件的形状以核心仓库的 `docs/zh/reference/` 和 `internal/blueprint/` 为准；网页软件的命令以网页仓库的 `docs/blueprint/web-ui.md` 为准。
- **代码**：每个 `.rs` 文件不超过 500 行，测试也算；clippy `-D warnings`；不吞错误，不写 `let _ =`、`.ok()` 把错误扔掉。
- **测试**：改了行为先写一条能证明问题的测试，修之前它是红的，修完变绿。真跑起来测时，数据根用沙箱（`MIYU_HOME` 指到单独的目录），不碰 `~/.miyu`，不重启别人在用的核心；密钥和地址只放在命令里，不写进文件。托盘第一次启动会自己打开浏览器，测试时注意。
- **施工单和图纸**：图纸在 `docs/blueprint/app.md`（`desktop.md` 是原来窗口版外壳的，留作历史）；改了行为先改图纸。一步一张施工单，放在 `docs/construction/`，格式照核心仓库 `internal/construction/README.md`；施工单、图纸和代码进同一个提交。
- **提交信息**：和核心仓库一致，见核心 AGENTS.md「施工的规矩」一节。标题写 `<类型>(<范围>): <这次改动的效果，说人话> (<编号>)`，类型是 `feat`、`fix`、`perf`、`refactor`、`docs`、`test`、`chore` 之一；编号是这一步的施工编号 `AP-<n>`，没有的不写括号。标题不写只有内部才懂的说法，也不写实现细节。正文三段：为什么、改了什么、怎么验。一件事一个提交；已经推了的不改。
- **给人看的字**：三种语言，中文是正本，住在资源文件里，不写死在代码里；说法照通用软件的短句。
- **安全**：仓库是公开的，被 git 跟踪的文本里不写带真实用户名的路径、本机的临时目录、密钥和内网地址。推之前跑 `cargo xtask privacy`（CI 也跑）；测试要用家目录时，写 `xtask/src/privacy.rs` 里列的虚构名字。加第三方依赖之前先看许可证：仓库是 AGPL-3.0-or-later，依赖要能和它合在一起发。
- **平台**：Linux、macOS（M 系列）、Windows 都要编得过、测试过。和平台有关的关在边界上，代码问「这里能不能做」，不问「这是不是 macOS」。
- **回复**：用提问的人的语言回复。
