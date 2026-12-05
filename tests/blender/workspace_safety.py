"""Filesystem and state regressions. Run with Blender's -P option."""
from concurrent.futures import ThreadPoolExecutor
from contextlib import redirect_stderr, redirect_stdout
from io import StringIO
import errno
import hashlib
import json
import os
from pathlib import Path
import sys
import shutil
import subprocess
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch
from zipfile import ZipFile

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))
from globberator import cli, provenance, revisions


class WorkspaceSafety(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.parent = Path(tmp.name).resolve()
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
        (self.saved / "broken").symlink_to("absent")
        self.save("broken", bad=True)

    def test_links(self):
        private = self.parent / "private"
        private.write_text("keep")
        link = self.parent / "linked"
        link.symlink_to(self.root, target_is_directory=True)
        result = self.call("workspace", "init", root=link / "child", bad=True)
        self.assertIn("use the resolved path", result["findings"][0]["detail"])
        self.assertFalse((self.root / "child").exists())
        source = self.project / "work/src/link"
        source.symlink_to(private)
        self.save("nested", bad=True)
        self.assertFalse((self.saved / "nested").exists())
        source.unlink()
        (self.project / "scratch/export").symlink_to(self.parent, target_is_directory=True)
        self.save("nested", "--evidence", "scratch/export/private", bad=True)
        self.saved.rename(self.project / "original-saved")
        self.saved.symlink_to(self.parent, target_is_directory=True)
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
        with patch.object(revisions.fs, "publish", side_effect=OSError("simulated interruption")):
            self.save("interrupted", bad=True)
        self.assertTrue((self.saved / "interrupted").is_dir())
        self.save("interrupted", bad=True)
        rows = self.status("interrupted", bad=True)["revisions"]
        self.assertEqual(next(r for r in rows if r["label"] == "interrupted")["integrity"], "incomplete")

    def test_private_runtime_and_local_handoff(self):
        private = self.parent / "private checkout"
        module = private / "globberator/custom_sculpt.py"
        module.parent.mkdir(parents=True)
        module.write_bytes(b"raise RuntimeError('fixture must never execute')")
        (private / "pf.py").write_bytes(b"# private launcher")
        (private / "framework-revision.txt").write_text("base-revision")
        out = self.project / "scratch/export"
        out.mkdir()
        (out / "custom.glb").write_bytes(b"export")
        args = cli.build_parser().parse_args(["build", str(self.project / "work/recipe.json"), "--out", str(out)])
        args.argv = ["build", "work/recipe.json", "--out", "scratch/export"]
        with patch.object(provenance, "ROOT", private):
            provenance.write(args, "custom", ["custom.glb"], "recipe-digest")
            with patch.object(provenance, "ZipFile", side_effect=AssertionError("rewrote cached runtime")):
                provenance.write(args, "review", ["review.json"], "recipe-digest")
            original = json.loads((out / "custom.provenance.json").read_text())["runtime_archive"]
            module.write_bytes(b"# changed driver")
            self.assertNotEqual(provenance.archive_runtime(self.root), original)
        module.unlink()
        cached = self.root / original
        moved = cached.rename(cached.with_suffix(".away"))
        result = self.save("custom", "--deliverable", "scratch/export/custom.glb", bad=True)
        finding, = result["findings"]
        self.assertEqual((finding["code"], finding["path"]), ("missing_runtime", original))
        self.assertFalse((self.saved / "custom").exists())
        moved.rename(cached)
        self.save("custom", "--deliverable", "scratch/export/custom.glb", "--evidence",
                  "scratch/export/review.provenance.json")
        snapshot = self.saved / "custom/scratch/export"
        record = json.loads((snapshot / "custom.provenance.json").read_text())
        self.assertEqual(record["runtime"]["commit"], "base-revision")
        self.assertEqual(len(list((self.saved / "custom/runtimes").iterdir())), 1)
        with ZipFile(self.saved / "custom" / record["runtime_archive"]) as archive:
            self.assertIn(b"fixture must never execute", archive.read("globberator/custom_sculpt.py"))
        self.assertTrue(cached.samefile(self.saved / "custom" / original))
        with patch.object(os, "link", side_effect=OSError(errno.EXDEV, "different volumes")):
            self.save("copied", "--deliverable", "scratch/export/custom.glb")
        self.assertFalse(cached.samefile(self.saved / "copied" / original))
        cached.unlink()
        self.status("copied")
        self.assertFalse((self.project / ".git").exists())
        self.assertFalse((self.project / ".gitignore").exists())
        self.status("custom")
        (snapshot / "custom.glb").write_bytes(b"changed")
        self.status("custom", bad=True)

    def test_detached_save_without_git(self):
        detached = self.parent / "handoff"
        with patch.dict(os.environ, PATH=""):
            self.call("project", "new", "local")
            self.call("project", "save", "local", "first")
            self.call("project", "status", "local", "--verify", "first")
            shutil.copytree(self.project.parent / "local/saved/first", detached)
            with redirect_stdout(StringIO()):
                self.assertEqual(cli.main(["project", "verify", str(detached)]), 0)
                (detached / "work/credits.md").write_text("altered")
                self.assertEqual(cli.main(["project", "verify", str(detached)]), 1)

    def test_scope_of_runtime_records(self):
        recipe = self.project / "work/recipe.json"
        args = cli.build_parser().parse_args(["build", str(recipe), "--out", str(self.project / "scratch")])
        args.argv = ["build", str(recipe)]
        with patch.object(provenance, "runtime", return_value=dict(commit="clean", dirty=False)):
            provenance.write(args, "clean", ["clean.glb"], "recipe-digest")
        record = json.loads((self.project / "scratch/clean.provenance.json").read_text())
        self.assertNotIn("runtime_archive", record)
        self.assertFalse((self.root / "runtimes").exists())
        args.recipe = str(self.parent / "standalone.json")
        provenance.write(args, "standalone", ["standalone.glb"], "recipe-digest")
        self.assertFalse((self.project / "scratch/standalone.provenance.json").exists())

    @unittest.skipUnless(shutil.which("git"), "requires a framework Git checkout")
    def test_clean_commit_warning(self):
        checkout = self.parent / "framework"
        checkout.mkdir()
        def git(*args):
            subprocess.run(["git", "-C", str(checkout), *args], capture_output=True, check=True)
        git("init")
        git("-c", "user.name=Test", "-c", "user.email=test@example.com",
            "commit", "--allow-empty", "-m", "local framework")
        with patch.object(provenance, "ROOT", checkout):
            self.assertIn("remote-tracking branch", provenance.runtime()["warning"])
            git("update-ref", "refs/remotes/origin/main", "HEAD")
            self.assertNotIn("warning", provenance.runtime())

    def test_missing_review_source_directory(self):
        work = self.project / "work"
        (work / "src").rmdir()
        out = self.project / "scratch/review"
        error = StringIO()
        with redirect_stderr(error):
            self.assertEqual(cli.main(["review", str(work / "recipe.json"), "--out", str(out)]), 1)
        self.assertIn("Restore the directory", error.getvalue())
        self.assertIn(str(work / "src"), error.getvalue())
        self.assertFalse(out.exists())
        out.mkdir()
        record = dict(accepted=True, recipe_hash="0" * 64, views=[])
        (out / "review.json").write_text(json.dumps(record))
        result = self.status(bad=True)
        self.assertEqual(result["recipe_review"], "uncheckable")
        self.assertIn("work/src", [f["path"] for f in result["findings"]])

    def test_original_revision(self):
        dest = self.saved / "old"
        (dest / "work").mkdir(parents=True)
        files = []
        for name in ("work/credits.md", "work/recipe.json"):
            content = (self.project / name).read_bytes()
            (dest / name).write_bytes(content)
            files.append(dict(path=name, role=revisions.work_role(name), size=len(content), sha256=hashlib.sha256(content).hexdigest()))
        record = dict(format="globberator.revision", version=1, project="creature", label="old",
                      provenance=None, files=files)
        (dest / "revision.json").write_text(json.dumps(record))
        self.assertEqual(self.status("old")["revisions"][0]["integrity"], "verified")
        (dest / "work/credits.md").unlink()
        self.status("old", bad=True)

    def test_concurrent(self):
        args = cli.build_parser().parse_args(["project", "save", "creature", "race"])
        def attempt(_):
            try:
                revisions.save(self.project, args)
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
