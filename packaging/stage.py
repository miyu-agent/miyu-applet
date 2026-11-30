#!/usr/bin/env python3
# 搭安装包的内容（施工 AP-25；原来 DT-6、AP-5 自己编核心、网页）：吃核心仓库 release.yml 出的桌面版暂存目录（核心施工 RL-8），
# 照 Tauri 打包工具要的样子放进 dist/。核心、网页、托盘三个程序都由核心的发版一次编好，这里不编、不取别的仓库。
#
# 暂存目录：产物 stage-desktop-<系统> 里的 stage-desktop-<系统>.tar（打成 tar 是为了保住执行位）解开的一层 desktop-<系统>/：
#   miyu、miyu-sandbox、miyu-extract、miyu-watchdog（只 Unix）、miyu-tui、miyu-web、miyu-applet  程序平放，Windows 带 .exe
#   resources/                        核心登记了的资源，加网页包 packages/webui/、终端界面的包 packages/tui/（都不带 bin/）
#   licenses/{miyu,miyu-tui,miyu-web,miyu-applet}/  四份许可证和第三方许可证清单
# 桌面版是「全家桶」（2026-11-30 项目主人定，施工 AP-28）：macOS、Windows 的安装包另带终端界面，所以这里一定要有它。
# 搭出来的：
#   dist/binaries/<程序>-<目标三元组>[.exe]  核心的几个程序和终端界面 miyu-tui：Tauri 的 externalBin，装在托盘程序旁边（macOS 的
#                                           Contents/MacOS/），名字去掉三元组；核心照 miyu 旁边找到 miyu-tui（packages.rs 的 locate）
#   dist/resources/                         暂存的 resources/；网页程序放回 packages/webui/bin/；licenses/ 挪进来、加一份 README.txt；
#                                           只 Windows：官方的 PowerShell 7 zip 版解开放 pwsh/（施工 AP-5），核心先找它
#   dist/install.toml                       只 Windows：channel = "msi"，装在 miyu.exe 旁边，核心的 miyu upgrade 照它认是 MSI 装的
#   <--applet-to>/miyu-applet[.exe]         托盘程序：tauri bundle 照 mainBinaryName 从 target/release/ 拿（默认就放那里）
#
#   python3 packaging/stage.py --from <暂存目录或 .tar> --triple <rustc 的 host> --out dist
import argparse, hashlib, io, pathlib, shutil, sys, tarfile, tempfile, tomllib, urllib.request, zipfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
# 核心带的程序（核心的主会话 2026-10-30 定）：主程序、沙盒助手、抽字的小程序。
CORE_PROGRAMS = ['miyu', 'miyu-sandbox', 'miyu-extract']
# 看门的小程序（核心 LW-28）只在 Unix 上带：Windows 上核心进作业对象，不要它。
UNIX_PROGRAMS = ['miyu-watchdog']
# 网页包的编号，也是资源目录 packages/ 下那个文件夹的名字。
WEB_PACKAGE = 'webui'
# 终端界面的包的编号（施工 AP-28）：程序 miyu-tui 和核心的程序一样放在 miyu 旁边，不进 packages/tui/bin/。
TUI_PACKAGE = 'tui'
TUI_PROGRAM = 'miyu-tui'
# 四份许可证：暂存目录 licenses/ 下要有的（施工 AP-5：缺一份就不出包；AP-28 加终端界面那一份）。
LICENSES = {
    'miyu-applet': ['LICENSE', 'THIRD-PARTY-LICENSES.txt'],
    'miyu': ['LICENSE', 'LICENSES', 'THIRD-PARTY-LICENSES.txt'],
    'miyu-tui': ['LICENSE', 'THIRD-PARTY-LICENSES.txt'],
    'miyu-web': ['LICENSE', 'THIRD-PARTY-LICENSES.txt'],
}
# MSI 装法的安装标记（核心 internal/blueprint/cli/upgrade.md「安装标记」）。
INSTALL_TOML = '# Installed from the Miyu desktop MSI.\nchannel = "msi"\n'


def core_programs(triple):
    """这个目标的安装包带核心的哪几个程序。"""
    return CORE_PROGRAMS + ([] if 'windows' in triple else UNIX_PROGRAMS)


def bundled_programs(triple):
    """放进 externalBin 的程序：核心的几个，加终端界面（施工 AP-28）。"""
    return core_programs(triple) + [TUI_PROGRAM]


def opened(source, scratch):
    """暂存目录：给的是 .tar 的解进 scratch，里面要正好一层目录；给的是目录的照原样。"""
    if source.is_dir():
        return source
    if not source.is_file():
        sys.exit(f'没有暂存目录：{source}')
    with tarfile.open(source) as tar:
        tar.extractall(scratch, filter='tar')
    tops = [p for p in scratch.iterdir() if p.is_dir()]
    if len(tops) != 1:
        sys.exit(f'{source} 里该是一层 desktop-<系统>/，现在是 {sorted(p.name for p in tops)}')
    return tops[0]


def copy_program(stage, name, exe, dest):
    src = stage / f'{name}{exe}'
    if not src.is_file():
        sys.exit(f'暂存目录里没有 {src.name}：先看核心的 dist 出了什么')
    dest.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(src, dest)


def stage_pwsh(pin, triple, dest, fetch=None):
    """Windows：官方的 PowerShell zip 下载下来、核对校验值、解进资源目录的 pwsh/（施工 AP-5，原来外壳的 DT-9）。
    校验值照 pins.toml，对不上的停，不出包。fetch 是测试换掉下载用的。"""
    if dest.exists():
        sys.exit(f'核心的资源目录里已经有 {dest.name}/：先问核心的会话')
    arch = 'arm64' if triple.startswith('aarch64') else 'x64'
    version, want = pin['version'], pin[f'win-{arch}']
    url = f'https://github.com/PowerShell/PowerShell/releases/download/v{version}/PowerShell-{version}-win-{arch}.zip'
    data = (fetch or download)(url)
    got = hashlib.sha256(data).hexdigest()
    if got != want:
        sys.exit(f'PowerShell {version} win-{arch} 的校验值不对：{got}，pins.toml 里是 {want}')
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        archive.extractall(dest)
    # zip 里自带 MIT 的 LICENSE.txt 和 ThirdPartyNotices.txt，原样留在 pwsh/ 里（licenses/README.txt 指过去）
    for name in ('pwsh.exe', 'LICENSE.txt', 'ThirdPartyNotices.txt'):
        if not (dest / name).is_file():
            sys.exit(f'{url} 解开以后没有 {name}')
    print(f'PowerShell {version} win-{arch} -> {dest}')


def download(url):
    with urllib.request.urlopen(url, timeout=600) as response:
        return response.read()


PWSH_NOTE = """
Windows only: PowerShell 7 is bundled in ../pwsh/ with its own LICENSE.txt (MIT) and ThirdPartyNotices.txt.
"""


LICENSES_README = """Licenses of the software in this Miyu package.

miyu-applet/   the tray app (miyu-applet): LICENSE (AGPL-3.0-or-later) and THIRD-PARTY-LICENSES.txt
miyu/       the core (miyu, miyu-sandbox, miyu-extract and these resources): LICENSE (AGPL-3.0-or-later),
            LICENSES/ (Apache-2.0 for the parts listed in the core's README) and THIRD-PARTY-LICENSES.txt
miyu-tui/   the terminal interface (miyu-tui, packages/tui): LICENSE (AGPL-3.0-or-later) and THIRD-PARTY-LICENSES.txt
miyu-web/   the web app (packages/webui): LICENSE (AGPL-3.0-or-later) and THIRD-PARTY-LICENSES.txt
"""


def stage_licenses(src, dest, windows):
    """暂存目录的 licenses/ 挪进资源目录的 licenses/（装好以后的位置不变，施工 AP-5），加一份 README.txt：缺一份就停，
    不出没有清单的包。"""
    if dest.exists():
        sys.exit(f'核心的资源目录里已经有 {dest.name}/：先问核心的会话')
    for part, names in LICENSES.items():
        for name in names:
            if not (src / part / name).exists():
                sys.exit(f'暂存目录里少了 licenses/{part}/{name}：安装包要带它（施工 AP-5）')
    shutil.copytree(src, dest)
    (dest / 'README.txt').write_text(LICENSES_README + (PWSH_NOTE if windows else ''), encoding='utf-8')


def main():
    ap = argparse.ArgumentParser(description='搭 Miyu 安装包的内容')
    ap.add_argument('--from', dest='source', required=True, type=pathlib.Path,
                    help='核心发版出的桌面版暂存目录 desktop-<系统>/，或者装着它的 stage-desktop-<系统>.tar')
    ap.add_argument('--triple', required=True, help='目标三元组，比如 x86_64-pc-windows-msvc')
    ap.add_argument('--out', required=True, type=pathlib.Path)
    ap.add_argument('--applet-to', type=pathlib.Path, default=ROOT / 'target' / 'release',
                    help='托盘程序放哪：tauri bundle 照它找（默认 target/release）')
    args = ap.parse_args()

    windows = 'windows' in args.triple
    exe = '.exe' if windows else ''
    out = args.out.resolve()
    if out.exists():
        shutil.rmtree(out)
    with tempfile.TemporaryDirectory() as scratch:
        stage = opened(args.source.resolve(), pathlib.Path(scratch))
        for name in bundled_programs(args.triple):
            copy_program(stage, name, exe, out / 'binaries' / f'{name}-{args.triple}{exe}')
        resources = out / 'resources'
        shutil.copytree(stage / 'resources', resources)
        if not (resources / 'packages' / TUI_PACKAGE / 'package.toml').is_file():
            sys.exit(f'暂存目录的资源里没有 packages/{TUI_PACKAGE}/package.toml：桌面版要带终端界面（施工 AP-28）')
        package = resources / 'packages' / WEB_PACKAGE
        if not (package / 'package.toml').is_file():
            sys.exit(f'暂存目录的资源里没有 packages/{WEB_PACKAGE}/package.toml')
        copy_program(stage, 'miyu-web', exe, package / 'bin' / f'miyu-web{exe}')
        stage_licenses(stage / 'licenses', resources / 'licenses', windows)
        copy_program(stage, 'miyu-applet', exe, args.applet_to / f'miyu-applet{exe}')
    if windows:
        pins = tomllib.loads((ROOT / 'pins.toml').read_text(encoding='utf-8'))
        stage_pwsh(pins['pwsh'], args.triple, resources / 'pwsh')
        (out / 'install.toml').write_text(INSTALL_TOML, encoding='utf-8', newline='\n')
    print(f'staged into {out}')


if __name__ == '__main__':
    main()
