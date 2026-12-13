#!/usr/bin/env python3
# 发版的版本号换成各种安装包认的写法（施工 AP-12，组件独立发版方案 A）。版本号照核心设计 59「版本号」：
# 年.月.这个月第几版（从 0 起、月和序号不补零），预发布加 -rc.N，例如 2026.12.0、2026.12.1、2026.12.1-rc.1。
# 方案 A：Windows MSI 的 ProductVersion 与 macOS .app 的 CFBundleShortVersionString 跟随核心发布标签（去掉开头的 v），
# 不再要求和托盘 Cargo.toml 同号；只有 miyu-applet --version 保持托盘自身版本。
#   MSI：主版本、次版本最大 255，第三段最大 65535，预发布那段只能是纯数字（tauri-bundler msi/mod.rs 的 validate_wix_version），
#        2026 过不去。单给一个号（bundle.windows.wix.version）：年减 2000、月、第几版×100 加上 rc 号（正式版写 99）。
#        2026.11.0-rc.1 → 26.11.1，2026.11.0 → 26.11.99，2026.11.1 → 26.11.199。MSI 升级只比前三段，这样排得对；
#        rc 号最多 98，一个月最多 654 版，年份到 2255。
#   dmg：CFBundleShortVersionString 照核心版本原样写入。
#   deb、rpm、pacman 包不归这里（施工 AP-25）：核心仓库的发版用 nfpm、makepkg 打，版本由核心的 xtask 换（核心 RL-9）。
#
#   python3 packaging/version.py --check                                  换算的几个例子对不对
#   python3 packaging/version.py --set 2026.11.0-rc.1                     试打：改 Cargo.toml、Cargo.lock、tauri.conf.json 的版本（不提交）
#   python3 packaging/version.py --tag v2026.12.1                         按核心发布标签校验并只改 tauri.conf.json（不改 Cargo.toml）
#   python3 packaging/version.py --overlay windows [--tag TAG] --out F    打包时多叠的一份 Tauri 配置
#   python3 packaging/version.py --expect msi|macos [--tag TAG]           包里该是什么版本（核对用）
import argparse, json, pathlib, re, sys, tomllib

ROOT = pathlib.Path(__file__).resolve().parent.parent
CALENDAR = re.compile(r'^([1-9]\d{3})\.([1-9]|1[0-2])\.(0|[1-9]\d*)(?:-rc\.([1-9]\d*))?$')


def cargo_version():
    return tomllib.loads((ROOT / 'Cargo.toml').read_text(encoding='utf-8'))['package']['version']


def tauri_version():
    return json.loads((ROOT / 'tauri.conf.json').read_text(encoding='utf-8'))['version']


def split(version):
    """(去掉预发布的版本, 预发布那段)；没有预发布的是 None。"""
    base, _, pre = version.partition('-')
    return base, pre or None


def wix(version):
    """MSI 的版本：年.月.第几版的换算；别的写法交 Tauri 自己换（None）。"""
    m = CALENDAR.match(version)
    if not m:
        return None
    year, month, n, rc = int(m[1]), int(m[2]), int(m[3]), m[4]
    if not (2000 <= year <= 2255 and 1 <= month <= 12):
        sys.exit(f'{version}：年要在 2000～2255、月要在 1～12')
    if rc is not None and not 1 <= int(rc) <= 98:
        sys.exit(f'{version}：rc 号要在 1～98（MSI 第三段的末两位，99 留给正式版）')
    build = n * 100 + (int(rc) if rc is not None else 99)
    if build > 65535:
        sys.exit(f'{version}：一个月最多 654 版（MSI 第三段最大 65535）')
    return f'{year - 2000}.{month}.{build}'


def parse_tag(tag):
    """校验核心发布标签 v<年.月.序号> 或 v<年.月.序号>-rc.N（方案 A：不要求和托盘 Cargo.toml 同号）。"""
    if not tag.startswith('v'):
        sys.exit(f'标签 {tag} 不对：要以 v 开头（例如 v2026.12.0 或 v2026.12.1-rc.1）')
    version = tag[1:]
    if not CALENDAR.match(version):
        sys.exit(f'标签 {tag} 不对：要 v<年.月.序号>（正式）或 v<年.月.序号>-rc.N（演练），月和序号不补零')
    wix(version)  # 年、月、rc 号与当月版次范围照 MSI 规则校验
    return version


def overlay(platform, version):
    if platform == 'windows':
        w = wix(version)
        data = {'version': version}
        if w:
            data['bundle'] = {'windows': {'wix': {'version': w}}}
        return data
    if platform == 'macos':
        return {'version': version}
    return {}


def check():
    cases = {
        '2026.11.0-rc.1': '26.11.1',
        '2026.11.0': '26.11.99',
        '2026.11.1': '26.11.199',
        '2026.12.0-rc.2': '26.12.2',
        '0.1.0': None,
    }
    for version, want in cases.items():
        got = wix(version)
        if got != want:
            sys.exit(f'{version}：换出来是 {got}，该是 {want}')
    # 排得对：MSI 照前三段的数比
    order = ['2026.11.0-rc.1', '2026.11.0-rc.2', '2026.11.0', '2026.11.1-rc.1', '2026.11.1', '2026.12.0-rc.1', '2027.1.0']
    keys = [tuple(int(x) for x in wix(v).split('.')) for v in order]
    if keys != sorted(keys) or len(set(keys)) != len(keys):
        sys.exit(f'MSI 的号排得不对：{list(zip(order, keys))}')
    print('换算的例子都对')


def set_version(version):
    """试打用：三处的版本换成 `version`，不提交。"""
    old = cargo_version()
    cargo = ROOT / 'Cargo.toml'
    text = cargo.read_text(encoding='utf-8')
    head = re.search(r'^\[package\]\n(?:.*\n)*?version = "[^"]*"', text, re.M)
    text = text[:head.start()] + re.sub(r'version = "[^"]*"$', f'version = "{version}"', head.group(0)) + text[head.end():]
    cargo.write_text(text, encoding='utf-8', newline='\n')
    lock = ROOT / 'Cargo.lock'
    text, n = re.subn(rf'(\[\[package\]\]\nname = "miyu-applet"\nversion = )"{re.escape(old)}"', rf'\1"{version}"', lock.read_text(encoding='utf-8'))
    if n != 1:
        sys.exit('Cargo.lock 里找不到 miyu-applet 那一项')
    lock.write_text(text, encoding='utf-8', newline='\n')
    conf = ROOT / 'tauri.conf.json'
    text, n = re.subn(r'("version": )"[^"]*"', rf'\1"{version}"', conf.read_text(encoding='utf-8'), count=1)
    if n != 1:
        sys.exit('tauri.conf.json 里没有 version')
    conf.write_text(text, encoding='utf-8', newline='\n')
    print(f'版本 {old} → {version}（Cargo.toml、Cargo.lock、tauri.conf.json）')


def set_tauri_version(version):
    """方案 A：只改 tauri.conf.json 的安装包版本，不动 Cargo.toml / Cargo.lock。"""
    conf = ROOT / 'tauri.conf.json'
    text, n = re.subn(r'("version": )"[^"]*"', rf'\1"{version}"', conf.read_text(encoding='utf-8'), count=1)
    if n != 1:
        sys.exit('tauri.conf.json 里没有 version')
    conf.write_text(text, encoding='utf-8', newline='\n')


def follow_tag(tag):
    """按核心发布标签设置安装包版本（方案 A）：正式与演练标签均可与托盘 Cargo.toml 不同号，只改 tauri.conf.json。"""
    version = parse_tag(tag)
    old = tauri_version()
    set_tauri_version(version)
    print(f'安装包版本随核心标签 {tag}：tauri.conf.json {old} → {version}（托盘 Cargo.toml 保持 {cargo_version()}）')


def main():
    # Windows 的控制台默认 cp1252，中文打不出来（2026-11-06 打包流水线在 Windows 上挂在这里）
    for stream in (sys.stdout, sys.stderr):
        stream.reconfigure(encoding='utf-8')
    ap = argparse.ArgumentParser(description='发版的版本号换成各种安装包认的写法')
    ap.add_argument('--check', action='store_true', help='换算的几个例子对不对')
    ap.add_argument('--set', metavar='版本', help='试打：改 Cargo.toml、Cargo.lock、tauri.conf.json 的版本')
    ap.add_argument('--tag', metavar='标签', help='核心发布标签（v<版本>）：单独使用时改 tauri.conf.json；配合 --overlay/--expect 直接按该标签换算')
    ap.add_argument('--overlay', choices=['macos', 'windows'], help='打包时多叠的一份 Tauri 配置')
    ap.add_argument('--out', help='--overlay 写到哪')
    ap.add_argument('--expect', choices=['msi', 'macos'], help='包里该是什么版本')
    args = ap.parse_args()
    if args.check:
        check()
    elif args.set:
        set_version(args.set)
    elif args.overlay:
        if not args.out:
            sys.exit('--overlay 要带 --out')
        version = parse_tag(args.tag) if args.tag else tauri_version()
        data = overlay(args.overlay, version)
        pathlib.Path(args.out).write_text(json.dumps(data, ensure_ascii=False) + '\n', encoding='utf-8', newline='\n')
        print(f'{args.out}：{json.dumps(data, ensure_ascii=False)}')
    elif args.expect:
        v = parse_tag(args.tag) if args.tag else tauri_version()
        print((wix(v) or v) if args.expect == 'msi' else v)
    elif args.tag:
        follow_tag(args.tag)
    else:
        ap.print_help()


if __name__ == '__main__':
    main()
