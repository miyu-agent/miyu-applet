#!/usr/bin/env python3
# 过渡用（施工 AP-25，AP-27 撤）：照核心 RL-8 的桌面版暂存目录的样子，从自己编好的核心、网页、托盘搭一份 desktop-<系统>/，
# 交给 packaging/stage.py --from。核心的发版接手打安装包（核心 RL-10）以前，这个仓库自己的「打包」流水线照它试打，
# 顺带把 stage.py --from 那条路在 macOS、Windows 上真跑一遍。样子见 stage.py 开头。
#
# 网页包的文件夹照网页仓库 tools/pack-web.py 装好的样子：清单照原样（version 要和网页的工作区版本一样，没写的补上），
# web.json、matugen/ 原样，许可证（仓库根的 LICENSE、webui/ 的第三方许可证清单）放包的根上，pages/ 是 web-demo 里给浏览器的
# 那几样（照 pack-web.py 列的 PAGES，审计 #082），程序不放进去（平放在暂存目录的顶上，stage.py 放回 bin/）。
# 终端界面（施工 AP-28，桌面版是全家桶）：程序 miyu-tui 平放；仓库的 tui/ 加根上的 LICENSE、THIRD-PARTY-LICENSES.txt 放进
# resources/packages/tui/（同核心 heads.toml 写的搭法）。
#   python3 packaging/desktop_stage.py --core <核心检出> --web <网页检出> --tui <终端检出> --triple <三元组> --out stage/desktop
import argparse, ast, pathlib, re, shutil, sys, tomllib

ROOT = pathlib.Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / 'packaging'))
import stage  # noqa: E402  程序的名单、网页包的编号和 stage.py 共用一份

WEB_PACKAGE = stage.WEB_PACKAGE


def web_pages(web):
    """网页包带哪些页面文件：照网页仓库 tools/pack-web.py 里的 PAGES（只读那一行的字面量，不跑它）。"""
    script = web / 'tools' / 'pack-web.py'
    tree = ast.parse(script.read_text(encoding='utf-8'), str(script))
    for node in tree.body:
        if isinstance(node, ast.Assign) and any(isinstance(t, ast.Name) and t.id == 'PAGES' for t in node.targets):
            pages = ast.literal_eval(node.value)
            if isinstance(pages, list) and pages and all(isinstance(p, str) for p in pages):
                return pages
    sys.exit(f'{script} 里没有 PAGES = [...]：先找网页的会话')


def workspace_version(root):
    text = (root / 'Cargo.toml').read_text(encoding='utf-8')
    found = re.search(r'^\[workspace\.package\]\n(?:.*\n)*?version\s*=\s*"([^"]+)"', text, re.M)
    if not found:
        sys.exit(f'{root}/Cargo.toml 的 [workspace.package] 里没有 version')
    return found.group(1)


def with_version(manifest, version):
    written = tomllib.loads(manifest).get('package', {}).get('version')
    if written is not None:
        if written != version:
            sys.exit(f'{WEB_PACKAGE}/package.toml 的 version {written!r} 和网页的工作区版本 {version!r} 不一样：先找网页的会话')
        return manifest
    head = re.search(r'^\[package\]\n', manifest, re.M)
    if not head:
        sys.exit(f'{WEB_PACKAGE}/package.toml 里没有 [package]')
    return manifest[:head.end()] + f'version = "{version}"\n' + manifest[head.end():]


def copy(src, dest):
    if src.is_dir():
        shutil.copytree(src, dest)
    elif src.is_file():
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(src, dest)
    else:
        sys.exit(f'少了 {src}')


def web_package(web, package):
    source = web / WEB_PACKAGE
    package.mkdir(parents=True)
    manifest = with_version((source / 'package.toml').read_text(encoding='utf-8'), workspace_version(web))
    tomllib.loads(manifest)
    (package / 'package.toml').write_text(manifest, encoding='utf-8')
    copy(source / 'web.json', package / 'web.json')
    copy(source / 'matugen', package / 'matugen')
    copy(source / 'THIRD-PARTY-LICENSES.txt', package / 'THIRD-PARTY-LICENSES.txt')
    copy(web / 'LICENSE', package / 'LICENSE')
    for name in web_pages(web):
        copy(web / 'web-demo' / name, package / 'pages' / name)


def main():
    ap = argparse.ArgumentParser(description='过渡用：搭一份桌面版暂存目录')
    ap.add_argument('--core', required=True, type=pathlib.Path, help='核心的检出')
    ap.add_argument('--web', required=True, type=pathlib.Path, help='网页的检出')
    ap.add_argument('--tui', required=True, type=pathlib.Path, help='终端界面的检出')
    ap.add_argument('--triple', required=True)
    ap.add_argument('--out', required=True, type=pathlib.Path)
    ap.add_argument('--core-built', type=pathlib.Path, help='核心编好的程序在哪，不写照 <核心检出>/target/release')
    ap.add_argument('--web-built', type=pathlib.Path, help='网页软件编好的程序在哪，不写照 <网页检出>/target/release')
    ap.add_argument('--tui-built', type=pathlib.Path, help='终端界面编好的程序在哪，不写照 <终端检出>/target/release')
    ap.add_argument('--applet-built', type=pathlib.Path, default=ROOT / 'target' / 'release', help='托盘程序编好在哪')
    args = ap.parse_args()

    exe = '.exe' if 'windows' in args.triple else ''
    out = args.out.resolve()
    if out.exists():
        shutil.rmtree(out)
    core_built = args.core_built or args.core / 'target' / 'release'
    for name in stage.core_programs(args.triple):
        copy(core_built / f'{name}{exe}', out / f'{name}{exe}')
    copy((args.web_built or args.web / 'target' / 'release') / f'miyu-web{exe}', out / f'miyu-web{exe}')
    copy(args.applet_built / f'miyu-applet{exe}', out / f'miyu-applet{exe}')
    tui_built = args.tui_built or args.tui / 'target' / 'release'
    copy(tui_built / f'{stage.TUI_PROGRAM}{exe}', out / f'{stage.TUI_PROGRAM}{exe}')
    shutil.copytree(args.core / 'resources', out / 'resources')
    web_package(args.web, out / 'resources' / 'packages' / WEB_PACKAGE)
    tui = out / 'resources' / 'packages' / stage.TUI_PACKAGE
    copy(args.tui / stage.TUI_PACKAGE, tui)
    for name in ('LICENSE', 'THIRD-PARTY-LICENSES.txt'):
        copy(args.tui / name, tui / name)
    licenses = out / 'licenses'
    for part, root in (('miyu-applet', ROOT), ('miyu', args.core), ('miyu-tui', args.tui), ('miyu-web', args.web)):
        for name in stage.LICENSES[part]:
            src = root / (f'{WEB_PACKAGE}/{name}' if part == 'miyu-web' and name != 'LICENSE' else name)
            copy(src, licenses / part / name)
    print(f'desktop stage in {out}')


if __name__ == '__main__':
    main()
