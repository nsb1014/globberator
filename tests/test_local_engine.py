"""Offline checks for the local engine launcher and source snapshot."""
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from globberator import local_engine
from tools.check_rust_snapshot import ROOT, check, digest


class LocalEngineTests(unittest.TestCase):
    def test_launcher_propagates_cargo_failure_without_fallback(self):
        with patch.object(local_engine.shutil, "which", return_value="cargo"), \
                patch.object(local_engine.subprocess, "run") as run:
            run.return_value.returncode = 101
            self.assertEqual(local_engine.main(["build", "recipe.json"]), 101)
            run.assert_called_once_with(["cargo", "run", "--locked", "--release",
                                         "--manifest-path", ROOT / "Cargo.toml", "--bin", "globberator",
                                         "--", "build", "recipe.json"])

    def test_checked_in_snapshot(self):
        self.assertEqual(check(ROOT), [])

    def test_untracked_files_are_optional_but_staged_additions_are_checked(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "rust"
            (root / "library").mkdir(parents=True)
            lock = root / "library/LOCK.json"
            lock.write_text("{}")
            snapshot = {"upstream_sha256": {"library/LOCK.json": digest(lock)}, "local_sha256": {}}
            (root / "snapshot.json").write_text(json.dumps(snapshot))
            subprocess.run(["git", "init", "--quiet", tmp], check=True)
            subprocess.run(["git", "add", "library/LOCK.json", "snapshot.json"], cwd=root, check=True)
            (root / ".DS_Store").touch()
            (root / "examples").mkdir()
            (root / "examples/scratch.txt").touch()
            self.assertEqual(check(root), [])
            self.assertEqual(check(root, strict=True), ["added .DS_Store", "added examples/scratch.txt"])
            subprocess.run(["git", "add", "-f", "examples/scratch.txt"], cwd=root, check=True)
            self.assertEqual(check(root), ["added examples/scratch.txt"])

    def test_drift_in_code_assets_and_local_overrides(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "library").mkdir()
            lock = root / "library/LOCK.json"
            lock.write_text(json.dumps({"missing.json": "old"}))
            snapshot = {"upstream_sha256": {"library/LOCK.json": digest(lock), "code.rs": "old"},
                        "local_sha256": {"override.rs": "old"}}
            (root / "snapshot.json").write_text(json.dumps(snapshot))
            for name in ("code.rs", "override.rs", "extra.rs"):
                (root / name).write_text("changed")
            self.assertEqual(check(root), ["added extra.rs", "missing library/missing.json",
                                           "modified code.rs", "modified override.rs"])
            lock.write_text("{}")
            self.assertEqual(check(root), ["missing or modified library/LOCK.json"])
