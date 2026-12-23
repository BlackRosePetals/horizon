import hashlib
import io
from pathlib import Path
import subprocess
import tempfile
import unittest
import zipfile

from tools import check_mod_api_unchanged as gate
from tools.ci import mod_api_baseline as baseline


REPOSITORY = 7


class BaselineTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.dir = Path(directory.name)
        self.repo = self.dir / "repo"
        self.repo.mkdir()
        self.git("init", "-q")
        self.commit = self.commit_file("crates/a.rs", "fn a() {}")

    def git(self, *args):
        return subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", *args],
                              cwd=self.repo, check=True, capture_output=True, text=True).stdout.strip()

    def commit_file(self, name, text):
        path = self.repo / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)
        self.git("add", name)
        self.git("commit", "-q", "--no-verify", "-m", name)
        return self.git("rev-parse", "HEAD")

    def uploaded(self, commit):
        """What a main run uploads for `commit`: its stored snapshot and layouts, staged and zipped."""
        build, out, scratch = self.dir / "main", self.dir / "staged", self.dir / "generated"
        scratch.mkdir()
        (scratch / "internals.json").write_text('{"internals": []}')
        gate.store_snapshot(build / baseline.SNAPSHOTS, scratch, gate.snapshot_key(commit, "rustc 1"), self.dir)
        (build / baseline.LAYOUTS).mkdir()
        (build / baseline.LAYOUTS / f"{commit}.json").write_text("layouts")
        self.assertEqual(baseline.stage(build, commit, out), 2)
        packed = io.BytesIO()
        with zipfile.ZipFile(packed, "w") as zipped:
            for path in out.rglob("*"):
                zipped.write(path, path.relative_to(out))
        return packed.getvalue()

    def fetch(self, commit, data, *, artifact=None, source=None, run=None):
        """(the build folder of a pull request, what fetch said) with one artifact of self.commit listed."""
        source = {"id": 1, "repository_id": REPOSITORY, "head_repository_id": REPOSITORY, "head_sha": self.commit,
                  **(source or {})}
        listed = {"id": 3, "name": baseline.artifact_name(self.commit), "expired": False, "workflow_run": source,
                  "digest": "sha256:" + hashlib.sha256(data).hexdigest(), **(artifact or {})}
        run = {"event": "push", "head_branch": "main", "head_sha": self.commit, "path": baseline.WORKFLOW,
               **(run or {})}

        def api(path):
            if path.startswith("actions/artifacts?"):
                return {"artifacts": [listed] if path.endswith(listed["name"]) else []}
            return run

        build = Path(tempfile.mkdtemp(dir=self.dir))
        return build, baseline.fetch(build, commit, api, lambda _, path: path.write_bytes(data), REPOSITORY)

    def test_a_main_or_queue_runs_results_stand_in_for_the_base(self):
        data = self.uploaded(self.commit)
        queue = {"event": "merge_group", "head_branch": "gh-readonly-queue/main/pr-1-a"}
        for run in ({}, queue):
            build, said = self.fetch(self.commit, data, run=run)
            self.assertIn("took mod-points-snapshots, wire-layouts", said)
            folder, root, route = gate.find_snapshot(build / baseline.SNAPSHOTS,
                                                     gate.snapshot_key(self.commit, "rustc 1"))
            self.assertEqual((route, root, (folder / "internals.json").read_text()),
                             ("hit", str(self.dir), '{"internals": []}'))
            self.assertEqual((build / baseline.LAYOUTS / f"{self.commit}.json").read_text(), "layouts")

    def test_another_commit_misses_whatever_it_changes(self):
        data = self.uploaded(self.commit)
        changed = self.commit_file(".cargo/config.toml", "[build]\n")
        build, said = self.fetch(changed, data)
        self.assertIn("no run of this commit", said)
        self.assertEqual(list(build.iterdir()), [])

    def test_only_this_repositorys_main_or_queue_run_of_the_commit_is_trusted(self):
        data = self.uploaded(self.commit)
        untrusted = {
            "a pull request's run": {"run": {"event": "pull_request"}},
            "a hand-started run": {"run": {"event": "workflow_dispatch"}},
            "a push of another branch": {"run": {"head_branch": "feature"}},
            "a queue of another branch": {"run": {"event": "merge_group", "head_branch": "gh-readonly-queue/x/pr-1"}},
            "another workflow": {"run": {"path": ".github/workflows/other.yml"}},
            "a fork's run": {"source": {"head_repository_id": 8}},
            "a run of another commit": {"run": {"head_sha": "0" * 40}},
            "an expired artifact": {"artifact": {"expired": True}},
        }
        for name, case in untrusted.items():
            with self.subTest(name):
                build, said = self.fetch(self.commit, data, **case)
                self.assertIn("no run of this commit", said)
                self.assertEqual(list(build.iterdir()), [])

    def test_a_download_that_is_not_what_was_uploaded_is_not_unpacked(self):
        data = self.uploaded(self.commit)
        with self.assertRaisesRegex(ValueError, "digest"):
            self.fetch(self.commit, data, artifact={"digest": "sha256:0"})


if __name__ == "__main__":
    unittest.main()
