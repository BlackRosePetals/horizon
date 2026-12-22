"""Compile a book example after moving its crate without rerunning the generator."""

import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest


BUILD = Path(__file__).resolve().parents[1] / "docs/modding/examples/build.rs"


@unittest.skipUnless(shutil.which("rustc"), "requires rustc")
class ModdingExamplesTests(unittest.TestCase):
    def test_cached_declarations_follow_the_crate(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            before = root / "before"
            after = root / "after"
            src = before / "src"
            src.mkdir(parents=True)
            (src / "chapter.rs").write_text("//! Example\npub const VALUE: u8 = 7;\n")
            (src / "lib.rs").write_text(
                'include!(concat!(env!("OUT_DIR"), "/example_modules.rs"));\n'
                "declare_book_examples!();\n"
                "const _: u8 = chapter::VALUE;\n"
            )
            env = dict(os.environ, OUT_DIR=directory)
            builder = root / ("builder.exe" if os.name == "nt" else "builder")
            subprocess.run(["rustc", "--edition=2024", BUILD, "-o", builder], cwd=root, check=True)
            subprocess.run([builder], cwd=before, env=env, check=True, stdout=subprocess.DEVNULL)

            before.rename(after)
            subprocess.run(
                ["rustc", "--edition=2024", "--crate-type=lib", "--emit=metadata", "src/lib.rs"],
                cwd=after, env=env, check=True,
            )
