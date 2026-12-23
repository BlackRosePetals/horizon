#!/usr/bin/env python3
"""Carry verify (mod API)'s stored results for a commit from the run that made them to pull requests.

The job's sticky disk holds, by commit, the generated mod API's snapshot (tools/check_mod_api_unchanged.py
--store-snapshot) and the compiled wire layouts (tools/ci/surface_report.py --store-layouts). Runs that save the disk side
by side replace each other's entries, so each run also uploads its own commit's results as an artifact, which no other
run can replace:

    python3 tools/ci/mod_api_baseline.py stage BUILD_DIR COMMIT OUT   # main's pushes and the merge queue: what to upload
    python3 tools/ci/mod_api_baseline.py fetch BUILD_DIR --commit REF # a pull request: put REF's results in BUILD_DIR

Any pull request can upload an artifact of any name, so `fetch` takes one only from a run of the commit itself that only
this repository's own main or merge queue can start: `.github/workflows/ci.yml`, on a push to main or a `merge_group`
event, with the commit as its head. Such a run executed the commit's own code. Anything else, and any error, is a miss:
`fetch` says why and succeeds, the two tools check what they read as before, and the base is built as without it.
"""

import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import sys
import tempfile
import urllib.request
import zipfile

SNAPSHOTS = "mod-points-snapshots"
LAYOUTS = "wire-layouts"
WORKFLOW = ".github/workflows/ci.yml"
QUEUE_BRANCH = "gh-readonly-queue/main/"


def artifact_name(commit):
    return f"mod-api-base-{commit}"


def parts(commit):
    """The two results of `commit`, relative to the build folder."""
    return Path(SNAPSHOTS, commit), Path(LAYOUTS, f"{commit}.json")


def stage(build, commit, out):
    """Copy the results the build folder holds for `commit` into `out`, laid out as there; how many there were."""
    found = 0
    for part in parts(commit):
        source, target = Path(build) / part, Path(out) / part
        if source.is_dir():
            shutil.copytree(source, target)
        elif source.is_file():
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(source, target)
        else:
            continue
        found += 1
    return found


def request(url, token):
    call = urllib.request.Request(url, headers={"Accept": "application/vnd.github+json"})
    # The download redirects to a storage host, which must not get the token (and refuses it).
    call.add_unredirected_header("Authorization", f"Bearer {token}")
    return urllib.request.urlopen(call, timeout=60)


def trusted(artifact, run, commit, repository):
    """Whether `artifact`, uploaded by `run`, holds `commit`'s results as the commit's own code made them."""
    source = artifact["workflow_run"]
    if artifact["expired"] or artifact["name"] != artifact_name(commit):
        return False
    if not (source["repository_id"] == source["head_repository_id"] == repository):
        return False
    if not (source["head_sha"] == run["head_sha"] == commit and run["path"] == WORKFLOW):
        return False
    branch = run["head_branch"]
    return run["event"] == "push" and branch == "main" or (
        run["event"] == "merge_group" and branch.startswith(QUEUE_BRANCH))


def find_artifact(commit, api, repository):
    """The newest artifact of `commit`'s results from a trusted run, or None."""
    listed = api(f"actions/artifacts?per_page=100&name={artifact_name(commit)}")["artifacts"]
    for artifact in sorted(listed, key=lambda a: a["id"], reverse=True):
        source = artifact["workflow_run"]
        # Asked only for a run that can pass: anyone's pull request can upload this name.
        if source["head_sha"] != commit or source["head_repository_id"] != repository:
            continue
        if trusted(artifact, api(f"actions/runs/{source['id']}"), commit, repository):
            return artifact
    return None


def unpack(archive, build, commit):
    """Put the archive's results of `commit` into the build folder, each replacing what is there; which it had."""
    placed = []
    with tempfile.TemporaryDirectory(dir=build, prefix=".baseline-") as scratch:
        with zipfile.ZipFile(archive) as zipped:
            zipped.extractall(scratch)
        for part in parts(commit):
            source, target = Path(scratch) / part, Path(build) / part
            if not source.exists():
                continue
            target.parent.mkdir(parents=True, exist_ok=True)
            if target.is_dir() and not target.is_symlink():
                shutil.rmtree(target)
            else:
                target.unlink(missing_ok=True)
            os.replace(source, target)
            placed.append(part.parts[0])
    return placed


def fetch(build, commit, api, download, repository):
    """One line saying what happened; `download(artifact, path)` writes the artifact's zip."""
    build = Path(build)
    if all((build / part).exists() for part in parts(commit)):
        return f"{commit[:12]}: the build folder's disk has both results"
    artifact = find_artifact(commit, api, repository)
    if artifact is None:
        return f"{commit[:12]}: no run of this commit on main or in the merge queue uploaded its results"
    build.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=build, prefix=".baseline-") as scratch:
        archive = Path(scratch) / "results.zip"
        download(artifact, archive)
        digest = "sha256:" + hashlib.sha256(archive.read_bytes()).hexdigest()
        if artifact["digest"] != digest:
            raise ValueError(f"the download's digest is {digest}, not {artifact['digest']}")
        placed = unpack(archive, build, commit)
    return f"{commit[:12]}: took {', '.join(placed) or 'nothing'} from run {artifact['workflow_run']['id']}"


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="command", required=True)
    staged = commands.add_parser("stage")
    staged.add_argument("build", type=Path)
    staged.add_argument("commit")
    staged.add_argument("out", type=Path)
    fetched = commands.add_parser("fetch")
    fetched.add_argument("build", type=Path)
    fetched.add_argument("--commit", required=True)
    args = parser.parse_args(argv)
    if args.command == "stage":
        print(f"Staged {stage(args.build, args.commit, args.out)} of 2 results of {args.commit[:12]}")
        return 0
    try:
        # Imported here: `stage` needs neither git nor the API.
        import subprocess

        commit = subprocess.run(["git", "rev-parse", "--verify", f"{args.commit}^{{commit}}"], check=True,
                                capture_output=True, text=True).stdout.strip()
        repo = f"{os.environ.get('GITHUB_API_URL', 'https://api.github.com')}/repos/{os.environ['GITHUB_REPOSITORY']}"
        token = os.environ["GH_TOKEN"]

        def api(path):
            with request(f"{repo}/{path}", token) as answer:
                return json.load(answer)

        def download(artifact, path):
            with request(f"{repo}/actions/artifacts/{artifact['id']}/zip", token) as answer, open(path, "wb") as out:
                shutil.copyfileobj(answer, out)

        result = fetch(args.build, commit, api, download, int(os.environ["GITHUB_REPOSITORY_ID"]))
    except Exception as error:  # whatever went wrong, the base is built
        result = f"miss: {type(error).__name__}: {error}"
    print(f"Mod API base results: {result}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
