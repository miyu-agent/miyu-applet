# Miyu.app 的 Info.plist 里多写的几项（packaging/macos/Info.plist，经 macos.json 并进去）。
#   python3 -m unittest discover -s packaging/tests
import json, pathlib, plistlib, unittest

PACKAGING = pathlib.Path(__file__).resolve().parent.parent


class MacosPlist(unittest.TestCase):
    def test_the_extra_keys_reach_the_app(self):
        config = json.loads((PACKAGING / 'macos.json').read_text(encoding='utf-8'))
        named = config['bundle']['macOS']['infoPlist']
        with open(PACKAGING.parent / named, 'rb') as file:
            plist = plistlib.load(file)
        self.assertIs(plist['LSUIElement'], True)
        # 终端界面照它认这个应用包支不支持 `--notify`：没有的绝不调用（老的会当成普通启动、打开浏览器）。是整数 1，不是 true
        self.assertIs(type(plist['MiyuNotify']), int)
        self.assertEqual(plist['MiyuNotify'], 1)


if __name__ == '__main__':
    unittest.main()
