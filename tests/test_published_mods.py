"""tools/ci/published_mods.py: which published mods a change broke."""
import contextlib
import hashlib
import importlib.util
import io
import json
from pathlib import Path
import subprocess
import tempfile
import tomllib
import unittest
from unittest import mock
import zipfile
from tests.environment import patched_environment

ROOT = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location("published_mods", ROOT / "tools/ci/published_mods.py")
published_mods = importlib.util.module_from_spec(spec)
spec.loader.exec_module(published_mods)

CARGO = """[package]
name = "mod-{0}"
version = "1.0.0"
edition = "2024"

[dependencies]
horizon-mod-api = {{ path = "{1}crates/horizon-mod-api" }}

[workspace]
"""


class PublishedModsTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.work = Path(directory.name)
        self.packages = self.work / "work/packages"
        self.packages.mkdir(parents=True)
        self.mods = []

    def publish(self, mod, needs="", sdk=".horizon/sdk/api/", extra=()):
        path = self.work / f"{mod}.hmod"
        with zipfile.ZipFile(path, "w") as package:
            package.writestr("horizon-mod.toml", f'id = "{mod}"\n[dependencies]\n{needs}')
            package.writestr("Cargo.toml", CARGO.format(mod, sdk))
            package.writestr("src/lib.rs", "")
            for name in extra:
                package.writestr(name, "")
        digest = hashlib.sha256(path.read_bytes()).hexdigest()
        path.rename(self.packages / f"{digest}.hmod")
        self.mods.append({"id": mod, "url": "https://example.invalid/mod", "sha256": digest})

    def run_main(self, check, *arguments):
        """Runs the script over the published mods, with `check` in Cargo's place."""
        root = self.work / "root"
        (root / "tools/ci").mkdir(parents=True, exist_ok=True)
        (root / "Cargo.lock").write_text("version = 4\n")
        (root / "tools/ci/published-mods.toml").write_text(
            "".join(f"[[mod]]\nid = '{m['id']}'\nurl = '{m['url']}'\nsha256 = '{m['sha256']}'\n" for m in self.mods))
        git = ["git", "-c", "user.name=t", "-c", "user.email=t@example.invalid"]
        for command in (["init", "-q"], ["add", "-A"], ["commit", "-q", "--no-verify", "-m", "x"]):
            subprocess.run([*git, *command], cwd=root, check=True, capture_output=True)
        summary = self.work / "summary.md"
        with patched_environment({"GITHUB_STEP_SUMMARY": str(summary)}), \
                mock.patch.object(published_mods, "ROOT", root), mock.patch.object(published_mods, "check", check), \
                mock.patch("sys.argv", ["published_mods.py", "--base", "HEAD", "--work", str(self.work / "work"), *arguments]), \
                contextlib.redirect_stdout(io.StringIO()) as out:
            code = published_mods.main()
        if out.getvalue():
            self.assertIn(out.getvalue(), summary.read_text())
        return code, out.getvalue()

    @staticmethod
    def error(mod, text):
        return json.dumps({"reason": "compiler-message", "package_id": f"path+file:///w/{mod}#1.0.0",
                           "target": {"name": f"mod_{mod}"},
                           "message": {"level": "error", "message": text,
                                       "spans": [{"is_primary": True, "file_name": f"{mod}/src/lib.rs",
                                                  "line_start": 7, "text": [{"text": "  r.call();"}]}]}}) + "\n"

    def test_only_a_mod_the_change_broke_fails_and_is_named_with_the_call(self):
        for mod in ("fine", "stale", "hurt"):
            self.publish(mod)
        asked = []

        def check(workspace, target):
            asked.append(tomllib.loads((workspace / "Cargo.toml").read_text())["workspace"]["members"])
            stale = self.error("stale", "old break")
            return 101, stale + (self.error("hurt", "takes 1 argument") if workspace.name == "head" else ""), ""

        code, out = self.run_main(check)
        self.assertEqual(code, 1)
        self.assertIn("hurt compiled before this change and doesn't now:\n"
                      "    hurt/src/lib.rs:7: takes 1 argument\n        r.call();\n", out)
        self.assertIn("Broken before this change already: stale\n", out)
        self.assertIn("3 published native mods checked, 1 broken by this change.", out)
        # The base is only asked about what failed.
        self.assertEqual(asked, [["fine", "hurt", "stale"], ["hurt", "stale"]])

    def test_a_mod_broken_before_does_not_fail_the_run(self):
        self.publish("stale")
        code, out = self.run_main(lambda *_: (101, self.error("stale", "old break"), ""))
        self.assertEqual(code, 0)
        self.assertIn("1 published native mods checked, 0 broken by this change.", out)

    def test_mods_that_compile_pass_without_the_base(self):
        self.publish("fine")
        asked = []
        code, _ = self.run_main(lambda workspace, _: asked.append(workspace.name) or (0, "", ""))
        self.assertEqual((code, asked), (0, ["head"]))

    def test_cargo_failing_without_a_mods_error_is_no_pass(self):
        self.publish("fine")
        with self.assertRaisesRegex(SystemExit, "no such crate"):
            self.run_main(lambda *_: (101, "", "error: no such crate"))

    def test_the_mods_use_the_checkouts_crates_and_each_other(self):
        self.publish("library", sdk="../../horizon/")
        self.publish("user", needs='library = ">=1.0.0"\nabsent = "*"\n', extra=[".cargo/config.toml", "Cargo.lock"])
        seen = {}

        def check(workspace, target):
            for mod in ("library", "user"):
                seen[mod] = tomllib.loads((workspace / mod / "Cargo.toml").read_text())
            self.assertFalse((workspace / "user/.cargo").exists())
            self.assertFalse((workspace / "user/Cargo.lock").exists())
            return 0, "", ""

        self.assertEqual(self.run_main(check)[0], 0)
        api = {"path": f"{self.work}/root/crates/horizon-mod-api"}
        self.assertEqual(seen["library"]["dependencies"], {"horizon-mod-api": api})
        self.assertEqual(seen["user"]["dependencies"],
                         {"horizon-mod-api": api, "library": {"path": "../library", "package": "mod-library"}})
        self.assertNotIn("workspace", seen["user"])

    def test_a_changed_package_is_refused(self):
        mod = {"id": "fine", "url": "https://example.invalid/mod", "sha256": "0" * 64}
        with mock.patch("urllib.request.urlopen", return_value=io.BytesIO(b"other")), \
                self.assertRaisesRegex(SystemExit, "not the file"):
            published_mods.download(mod, self.packages)

    def test_the_download_step_replaces_a_changed_cached_package_and_compiles_nothing(self):
        self.publish("fine")
        package = self.packages / f"{self.mods[0]['sha256']}.hmod"
        published = package.read_bytes()
        package.write_bytes(b"written by someone else")
        (self.packages / "unlisted.hmod").write_bytes(b"")
        with mock.patch("urllib.request.urlopen", return_value=io.BytesIO(published)):
            code, _ = self.run_main(lambda *_: self.fail("compiled"), "--download-only")
        self.assertEqual(code, 0)
        self.assertEqual([path.read_bytes() for path in self.packages.iterdir()], [published])


if __name__ == "__main__":
    unittest.main()
