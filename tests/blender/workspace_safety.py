"""Filesystem and state regressions. Run with Blender's -P option."""
from concurrent.futures import ThreadPoolExecutor
from contextlib import redirect_stdout
from io import StringIO
import json
import os
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))
from globberator import cli, revisions, workspace_fs as fs


class WorkspaceSafety(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.parent = Path(tmp.name)
        self.root = self.parent / "creature workspace"
        self.project = self.root / "projects" / "creature"
        self.saved = self.project / "saved"
        self.call("workspace", "init")
        self.call("project", "new", "creature")

    def call(self, *args, bad=False, root=None):
        output = StringIO()
        with redirect_stdout(output):
            code = cli.main([*args, "--workspace", str(root if root is not None else self.root)])
        self.assertEqual(code, int(bad), output.getvalue())
        line, = [s for s in output.getvalue().splitlines() if s.startswith("GLOBBERATOR_RESULT ")]
        return json.loads(line.split(" ", 1)[1])

    def save(self, label, *args, **kwargs):
        return self.call("project", "save", "creature", label, *args, **kwargs)

    def status(self, label=None, **kwargs):
        return self.call("project", "status", "creature", *(["--verify", label] if label else []), **kwargs)

    def test_selection(self):
        with patch.dict(os.environ, clear=True), redirect_stdout(StringIO()):
            self.assertEqual(cli.main(["workspace", "init"]), 1)
        with patch.dict(os.environ, GLOBBERATOR_WORKSPACE=str(self.root)):
            for path in ("", ".", "/", ROOT, ROOT / "builds", ROOT.parent):
                self.call("workspace", "init", root=path, bad=True)
            self.call("workspace", "init", root=self.parent / "other")
        self.assertTrue((self.parent / "other/.globberator-workspace.json").is_file())
        self.call("workspace", "init")

    def test_existing_and_partial(self):
        partial = self.parent / "partial"
        (partial / "projects").mkdir(parents=True)
        sentinel = partial / "projects/keep"
        sentinel.write_text("mine")
        self.call("workspace", "init", root=partial, bad=True)
        self.assertEqual(sentinel.read_text(), "mine")
        self.assertFalse((partial / ".globberator-workspace.json").exists())
        self.call("project", "new", "creature", bad=True)
        marker = self.root / ".globberator-workspace.json"
        marker.write_text('{"format":"globberator.workspace","version":2}')
        self.call("workspace", "init", bad=True)
        self.assertEqual(json.loads(marker.read_text())["version"], 2)

    def test_names(self):
        for bad in ("../test", "Cat", "con", "a/b", "x.", "aux.log"):
            self.call("project", "new", bad, bad=True)
            self.save(bad, bad=True)
        (self.saved / "UPPER").mkdir()
        self.save("upper", bad=True)
        (self.saved / "broken").symlink_to("absent")
        self.save("broken", bad=True)
        self.project.with_name("CREATURE").mkdir()
        self.status(bad=True)

    def test_links(self):
        private = self.parent / "private"
        private.write_text("keep")
        link = self.parent / "linked"
        link.symlink_to(self.root, target_is_directory=True)
        self.call("workspace", "init", root=link / "child", bad=True)
        self.assertFalse((self.root / "child").exists())
        source = self.project / "work/src/link"
        source.symlink_to(private)
        self.save("nested", bad=True)
        self.assertFalse((self.saved / "nested").exists())
        source.unlink()
        (self.project / "scratch/export").symlink_to(self.parent)
        self.save("nested", "--evidence", "scratch/export/private", bad=True)
        self.saved.rename(self.project / "original-saved")
        self.saved.symlink_to(self.parent)
        self.save("escape", bad=True)
        self.assertFalse((self.parent / "escape").exists())
        self.assertEqual(private.read_text(), "keep")

    def test_integrity(self):
        self.save("wip")
        self.assertEqual(self.status()["revisions"][0]["integrity"], "unverified")
        self.assertEqual(self.status("wip")["revisions"][0]["integrity"], "verified")
        credits = self.saved / "wip/work/credits.md"
        credits.write_text("edited")
        self.assertEqual(self.status("wip", bad=True)["revisions"][0]["integrity"], "mismatch")
        credits.unlink()
        self.status("wip", bad=True)
        with patch.object(fs, "digest", side_effect=OSError("simulated interruption")):
            self.save("interrupted", bad=True)
        self.assertFalse((self.saved / "interrupted/revision.json").exists())
        self.save("interrupted", bad=True)
        rows = self.status("interrupted", bad=True)["revisions"]
        self.assertEqual(next(r for r in rows if r["label"] == "interrupted")["integrity"], "incomplete")

    def test_concurrent(self):
        args = cli.build_parser().parse_args(["project", "save", "creature", "race"])
        def attempt(_):
            with fs.workspace(str(self.project), ROOT, False) as project, fs.directory(project, ["saved"]) as saved:
                try:
                    revisions.save(project, saved, args, {})
                except FileExistsError:
                    return False
            return True
        with ThreadPoolExecutor(max_workers=4) as pool:
            self.assertEqual(sum(pool.map(attempt, range(4))), 1)
        self.status("race")

    def test_unsafe_recipe_and_malformed_review(self):
        path = self.project / "work/recipe.json"
        model = json.loads(path.read_text())
        model["name"] = "../escape"
        path.write_text(json.dumps(model))
        review = self.project / "scratch/review"
        review.mkdir()
        (review / "review.json").write_text(json.dumps(dict(accepted="yes", views=[{}], recipe_hash=3)))
        result = self.status(bad=True)
        self.assertIn("unsafe_export_name", [f["code"] for f in result["findings"]])
        self.assertEqual((result["recipe_review"], result["review_images"]), ("malformed", "malformed"))


if __name__ == "__main__":
    suite = unittest.defaultTestLoader.loadTestsFromTestCase(WorkspaceSafety)
    if not unittest.TextTestRunner(verbosity=2).run(suite).wasSuccessful():
        raise RuntimeError("workspace safety regression")
