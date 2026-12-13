# 安装包版本换算（packaging/version.py，方案 A）：安装包版本跟核心发布标签，不要求和托盘 Cargo.toml 同号。
#   python3 -m unittest discover -s packaging/tests
import importlib.util, json, pathlib, subprocess, sys, tempfile, unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent.parent
SPEC = importlib.util.spec_from_file_location('applet_version', ROOT / 'packaging' / 'version.py')
MOD = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(MOD)


class Version(unittest.TestCase):
    def test_wix_mapping_formal_and_rc(self):
        self.assertEqual(MOD.wix('2026.12.0'), '26.12.99')
        self.assertEqual(MOD.wix('2026.12.1-rc.1'), '26.12.101')
        self.assertEqual(MOD.wix('2026.12.1-rc.10'), '26.12.110')
        self.assertEqual(MOD.wix('2026.12.1'), '26.12.199')
        self.assertEqual(MOD.wix('2026.12.0-rc.98'), '26.12.98')

    def test_msi_upgrade_ordering(self):
        order = [
            '2026.12.0-rc.98',
            '2026.12.0',
            '2026.12.1-rc.1',
            '2026.12.1-rc.2',
            '2026.12.1-rc.10',
            '2026.12.1',
        ]
        keys = [tuple(int(part) for part in MOD.wix(v).split('.')) for v in order]
        self.assertEqual(keys, sorted(keys))
        self.assertEqual(len(set(keys)), len(keys))

    def test_overlay_for_macos_and_windows_follows_core_version(self):
        self.assertEqual(MOD.overlay('macos', '2026.12.1'), {'version': '2026.12.1'})
        self.assertEqual(MOD.overlay('macos', '2026.12.1-rc.1'), {'version': '2026.12.1-rc.1'})
        self.assertEqual(
            MOD.overlay('windows', '2026.12.1-rc.1'),
            {'version': '2026.12.1-rc.1', 'bundle': {'windows': {'wix': {'version': '26.12.101'}}}},
        )
        self.assertEqual(
            MOD.overlay('windows', '2026.12.1'),
            {'version': '2026.12.1', 'bundle': {'windows': {'wix': {'version': '26.12.199'}}}},
        )

    def test_parse_tag_rejects_invalid_inputs(self):
        bad = [
            '2026.12.0',
            'v2026.13.0',
            'v2026.0.0',
            'v2026.01.0',
            'v2026.12.0-rc.0',
            'v2026.12.0-rc.99',
            'v2026.12.655',
            'v1999.12.0',
            'v2256.1.0',
            'v2026.12.0-alpha.1',
            'v0.1.0',
            'not-a-tag',
        ]
        for tag in bad:
            with self.subTest(tag=tag):
                with self.assertRaises(SystemExit):
                    MOD.parse_tag(tag)

    def test_follow_tag_accepts_core_version_different_from_applet_cargo(self):
        # 方案 A：托盘 Cargo.toml 是 2026.12.0，核心发正式版 v2026.12.1 或演练版 v2026.12.1-rc.1 都允许，
        # 且只改 tauri.conf.json，不改 Cargo.toml / Cargo.lock。
        with tempfile.TemporaryDirectory() as tmp:
            tmp = pathlib.Path(tmp)
            (tmp / 'Cargo.toml').write_text('[package]\nname = "miyu-applet"\nversion = "2026.12.0"\n', encoding='utf-8')
            (tmp / 'Cargo.lock').write_text('[[package]]\nname = "miyu-applet"\nversion = "2026.12.0"\n', encoding='utf-8')
            (tmp / 'tauri.conf.json').write_text('{\n  "version": "2026.12.0"\n}\n', encoding='utf-8')
            old_root = MOD.ROOT
            MOD.ROOT = tmp
            try:
                MOD.follow_tag('v2026.12.1')
                self.assertEqual(json.loads((tmp / 'tauri.conf.json').read_text(encoding='utf-8'))['version'], '2026.12.1')
                self.assertIn('version = "2026.12.0"', (tmp / 'Cargo.toml').read_text(encoding='utf-8'))
                self.assertIn('version = "2026.12.0"', (tmp / 'Cargo.lock').read_text(encoding='utf-8'))
            finally:
                MOD.ROOT = old_root

    def test_cli_overlay_with_explicit_tag_does_not_require_cargo_match(self):
        with tempfile.TemporaryDirectory() as tmp:
            out = pathlib.Path(tmp) / 'version.json'
            done = subprocess.run(
                [
                    sys.executable,
                    str(ROOT / 'packaging' / 'version.py'),
                    '--overlay', 'windows',
                    '--tag', 'v2026.12.1-rc.10',
                    '--out', str(out),
                ],
                capture_output=True,
                text=True,
            )
            self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
            self.assertEqual(
                json.loads(out.read_text(encoding='utf-8')),
                {'version': '2026.12.1-rc.10', 'bundle': {'windows': {'wix': {'version': '26.12.110'}}}},
            )


if __name__ == '__main__':
    unittest.main()
