# 搭安装包的内容（packaging/stage.py --from，施工 AP-25）：拿一份假的桌面版暂存目录（核心 RL-8 的样子）整趟跑一遍；
# 过渡用的 packaging/desktop_stage.py 拿替身的核心、网页检出搭暂存目录，接着 stage.py 吃得下。
#   python3 -m unittest discover -s packaging/tests
import os, pathlib, subprocess, sys, tarfile, tempfile, unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent.parent
TRIPLE = 'x86_64-unknown-linux-gnu'
# 网页仓库 tools/pack-web.py 里列的页面（照网页 origin/main 的那一份）
PAGES = ['index.html', 'manifest.webmanifest', 'distro.json', 'src', 'styles', 'packages', 'resources', 'vendor']
PROGRAMS = ['miyu', 'miyu-sandbox', 'miyu-extract', 'miyu-watchdog', 'miyu-tui', 'miyu-web', 'miyu-applet']

sys.path.insert(0, str(ROOT / 'packaging'))
import stage  # noqa: E402


def write(path, text=''):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding='utf-8')


def program(path):
    write(path, '#!/bin/sh\n')
    path.chmod(0o755)


def desktop(root, skip=()):
    """核心 RL-8 的桌面版暂存目录：程序平放，resources/ 带网页包（不带 bin/），licenses/ 三份。"""
    for name in PROGRAMS:
        program(root / name)
    write(root / 'resources' / 'README.md')
    write(root / 'resources' / 'packages' / 'webui' / 'package.toml', '[package]\nid = "webui"\n')
    if 'tui' not in skip:
        write(root / 'resources' / 'packages' / 'tui' / 'package.toml', '[package]\nid = "tui"\n')
    for part, names in stage.LICENSES.items():
        for name in names:
            if f'{part}/{name}' in skip:
                continue
            write(root / 'licenses' / part / name / 'Apache-2.0.txt' if name == 'LICENSES' else root / 'licenses' / part / name)


def run(script, *args):
    return subprocess.run([sys.executable, str(ROOT / 'packaging' / script), *map(str, args)], capture_output=True, text=True)


def files(root):
    return sorted(str(p.relative_to(root)) for p in root.rglob('*') if p.is_file())


class StageFrom(unittest.TestCase):
    def staged(self, source, tmp):
        done = run('stage.py', '--from', source, '--triple', TRIPLE, '--out', tmp / 'dist', '--applet-to', tmp / 'app')
        self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
        return tmp / 'dist'

    def test_a_desktop_stage_becomes_what_tauri_bundles(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp = pathlib.Path(tmp)
            desktop(tmp / 'desktop-linux-x86_64')
            dist = self.staged(tmp / 'desktop-linux-x86_64', tmp)
            self.assertEqual(sorted(p.name for p in (dist / 'binaries').iterdir()),
                             sorted(f'{n}-{TRIPLE}' for n in ('miyu', 'miyu-sandbox', 'miyu-extract', 'miyu-watchdog', 'miyu-tui')))
            got = files(dist / 'resources')
            for want in ('README.md', 'packages/webui/package.toml', 'packages/webui/bin/miyu-web', 'licenses/README.txt',
                         'licenses/miyu/LICENSES/Apache-2.0.txt', 'licenses/miyu-web/THIRD-PARTY-LICENSES.txt',
                         'licenses/miyu-applet/LICENSE', 'licenses/miyu-tui/THIRD-PARTY-LICENSES.txt',
                         'packages/tui/package.toml'):
                self.assertIn(want, got)
            self.assertNotIn('PowerShell', (dist / 'resources' / 'licenses' / 'README.txt').read_text())
            self.assertFalse((dist / 'install.toml').exists(), '只 Windows 带安装标记')
            self.assertFalse((dist / 'pins.txt').exists(), '钉的版本归核心的 heads.toml')
            self.assertTrue(os.access(tmp / 'app' / 'miyu-applet', os.X_OK), '托盘程序放到 tauri bundle 找的地方')

    def test_the_tar_from_the_core_release_keeps_the_programs_runnable(self):
        # 核心把暂存目录打成 tar 传，为的是保住执行位
        with tempfile.TemporaryDirectory() as tmp:
            tmp = pathlib.Path(tmp)
            desktop(tmp / 'src' / 'desktop-linux-x86_64')
            with tarfile.open(tmp / 'stage-desktop-linux-x86_64.tar', 'w') as tar:
                tar.add(tmp / 'src' / 'desktop-linux-x86_64', 'desktop-linux-x86_64')
            dist = self.staged(tmp / 'stage-desktop-linux-x86_64.tar', tmp)
            self.assertTrue(os.access(dist / 'binaries' / f'miyu-{TRIPLE}', os.X_OK))
            self.assertTrue(os.access(dist / 'resources' / 'packages' / 'webui' / 'bin' / 'miyu-web', os.X_OK))

    def test_a_missing_license_stops_the_package(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp = pathlib.Path(tmp)
            desktop(tmp / 'desktop', skip={'miyu-web/THIRD-PARTY-LICENSES.txt'})
            done = run('stage.py', '--from', tmp / 'desktop', '--triple', TRIPLE, '--out', tmp / 'dist', '--applet-to', tmp / 'app')
            self.assertNotEqual(done.returncode, 0)
            self.assertIn('licenses/miyu-web/THIRD-PARTY-LICENSES.txt', done.stderr)

    def test_the_desktop_bundle_needs_the_terminal_interface(self):
        # 施工 AP-28：桌面版是全家桶，暂存目录里没有终端界面的包、程序、许可证的都停
        for skip, said in (({'tui'}, 'packages/tui/package.toml'),
                           ({'miyu-tui/LICENSE'}, 'licenses/miyu-tui/LICENSE')):
            with tempfile.TemporaryDirectory() as tmp:
                tmp = pathlib.Path(tmp)
                desktop(tmp / 'desktop', skip=skip)
                done = run('stage.py', '--from', tmp / 'desktop', '--triple', TRIPLE, '--out', tmp / 'dist', '--applet-to', tmp / 'app')
                self.assertNotEqual(done.returncode, 0)
                self.assertIn(said, done.stderr)
        with tempfile.TemporaryDirectory() as tmp:
            tmp = pathlib.Path(tmp)
            desktop(tmp / 'desktop')
            (tmp / 'desktop' / 'miyu-tui').unlink()
            done = run('stage.py', '--from', tmp / 'desktop', '--triple', TRIPLE, '--out', tmp / 'dist', '--applet-to', tmp / 'app')
            self.assertNotEqual(done.returncode, 0)
            self.assertIn('miyu-tui', done.stderr)

    def test_the_watchdog_is_staged_on_unix_only(self):
        # 核心 LW-28：看门的小程序只在 Unix 上带，Windows 上核心进作业对象
        self.assertIn('miyu-watchdog', stage.core_programs('x86_64-unknown-linux-gnu'))
        self.assertIn('miyu-watchdog', stage.core_programs('aarch64-apple-darwin'))
        self.assertEqual(stage.core_programs('x86_64-pc-windows-msvc'), ['miyu', 'miyu-sandbox', 'miyu-extract'])

    def test_the_msi_marks_itself_for_miyu_upgrade(self):
        # 核心 upgrade.md「安装标记」：channel 写 msi，# 起的是注释
        lines = [l for l in stage.INSTALL_TOML.splitlines() if l and not l.startswith('#')]
        self.assertEqual(lines, ['channel = "msi"'])


def core(root):
    write(root / 'resources' / 'README.md')
    for name in ('miyu', 'miyu-sandbox', 'miyu-extract', 'miyu-watchdog'):
        program(root / 'target' / 'release' / name)
    write(root / 'LICENSE')
    write(root / 'LICENSES' / 'Apache-2.0.txt')
    write(root / 'THIRD-PARTY-LICENSES.txt')


def tui(root):
    write(root / 'tui' / 'package.toml', '[package]\nid = "tui"\n')
    write(root / 'LICENSE')
    write(root / 'THIRD-PARTY-LICENSES.txt')
    program(root / 'target' / 'release' / 'miyu-tui')


def web(root, pages):
    write(root / 'Cargo.toml', '[workspace.package]\nversion = "0.1.0"\n')
    write(root / 'webui' / 'package.toml', '[package]\nid = "webui"\nversion = "0.1.0"\n')
    write(root / 'webui' / 'web.json', '{}')
    write(root / 'webui' / 'matugen' / 'config.toml')
    write(root / 'webui' / 'THIRD-PARTY-LICENSES.txt')
    write(root / 'LICENSE')
    program(root / 'target' / 'release' / 'miyu-web')
    write(root / 'tools' / 'pack-web.py', f'import sys\nPAGES = {pages!r}\n')
    for name in pages:
        if '.' in name:
            write(root / 'web-demo' / name)
        else:
            write(root / 'web-demo' / name / 'a.txt')


class DesktopStage(unittest.TestCase):
    def stage(self, pages):
        with tempfile.TemporaryDirectory() as tmp:
            tmp = pathlib.Path(tmp)
            core(tmp / 'core')
            web(tmp / 'web', pages)
            tui(tmp / 'tui')
            program(tmp / 'app' / 'miyu-applet')
            done = run('desktop_stage.py', '--core', tmp / 'core', '--web', tmp / 'web', '--tui', tmp / 'tui', '--triple', TRIPLE,
                       '--out', tmp / 'desktop', '--applet-built', tmp / 'app')
            self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
            self.assertFalse((tmp / 'desktop' / 'resources' / 'packages' / 'webui' / 'bin').exists(), '程序平放，不进包')
            # 搭出来的照核心 RL-8 的样子：stage.py 吃得下
            done = run('stage.py', '--from', tmp / 'desktop', '--triple', TRIPLE, '--out', tmp / 'dist', '--applet-to', tmp / 'to')
            self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
            got = tmp / 'dist' / 'resources' / 'packages' / 'webui' / 'pages'
            return sorted(p.name for p in got.iterdir())

    def test_every_page_the_web_packs_is_staged(self):
        # 审计 #082：原来照自己写死的七样拷，漏了网页后来加的 manifest.webmanifest，装好的包里「安装为应用」读它 404
        self.assertEqual(self.stage(PAGES), sorted(PAGES))

    def test_a_page_the_web_adds_later_is_staged_too(self):
        self.assertEqual(self.stage(PAGES + ['icons']), sorted(PAGES + ['icons']))


if __name__ == '__main__':
    unittest.main()
