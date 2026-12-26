"""`python3 blender_tools.py glb` command-line checks that need no Blender.

python3 tests/glb_import_cli.py   (NumPy only)

`import` refuses bad inputs before it needs Blender, and `verify` catches
changed files.
"""
import importlib.util
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
sys.path.insert(0, str(ROOT / "tests"))

from globberator import glb_import  # noqa: E402
from glb_animation import write_glb  # noqa: E402


def run(*argv):
    proc = subprocess.run([sys.executable, ROOT / "blender_tools.py", "glb", *map(str, argv)],
                          capture_output=True, text=True)
    return proc.returncode, json.loads(proc.stdout)


class GlbCli(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.tmp = Path(temp.name)

    def test_commands(self):
        commands = glb_import.build_parser()._subparsers._group_actions[0].choices
        self.assertEqual(sorted(commands), ["compare", "import", "verify"])

    def test_comparison_profile_matches_import_normal_storage(self):
        from globberator.glb_compare import COMPRESSED_NORMAL, TOLERANCE
        for normals, flags, splits, tolerance in (
            ("compressed_corner", ["--compressed-normals"], True, COMPRESSED_NORMAL),
            ("float_point", ["--exact-mesh"], False, TOLERANCE["normal"]),
            ("none", ["--compressed-normals"], True, COMPRESSED_NORMAL),
        ):
            profile = glb_import.comparison_profile(normals)
            self.assertEqual((profile["compare_flags"], profile["allow_splits"], profile["normal_tolerance"]),
                             (flags, splits, tolerance))
            args = glb_import.build_parser().parse_args(["compare", "a.glb", "b.glb", *flags])
            self.assertEqual(args.compressed_normals, not args.exact_mesh)

    def test_ambiguous_reordered_coincident_vertices_recommend_dense(self):
        import numpy as np
        from globberator.glb_compare import compare_mesh

        class Mesh:
            def __init__(self, points):
                self.points = np.array(points)
            def skinned_meshes(self):
                return [("seam", 0, 0)]
            def primitive(self, _):
                return {"POSITION": self.points, "indices": np.array([0, 1, 2])}

        source = Mesh([[0, 0, 0], [1, 0, 0], [0, 0, 0]])
        reordered = Mesh([[1, 0, 0], [0, 0, 0], [0, 0, 0]])
        report = {"checks": {}, "differences": []}
        compare_mesh(source, reordered, report)
        self.assertEqual(report["differences"], ["vertex_match"])
        self.assertIn("ambiguous", report["checks"]["vertex_match"]["reason"])
        self.assertIn("dense editable handoff", report["checks"]["vertex_match"]["reason"])

    def test_import_refuses_before_blender(self):
        code, out = run("import", self.tmp / "missing.glb", "--out", self.tmp / "i")
        self.assertEqual(code, 1)
        self.assertIn("not found", out["error"])

        junk = self.tmp / "junk.glb"
        junk.write_bytes(b"not a glb")
        code, out = run("import", junk, "--out", self.tmp / "i")
        self.assertEqual(code, 1)
        self.assertIn("not a readable GLB", out["error"])

        skinned = self.tmp / "skinned.glb"
        write_glb(skinned, rotate=False)
        (self.tmp / "taken").mkdir()
        code, out = run("import", skinned, "--out", self.tmp / "taken")
        self.assertEqual(code, 1)
        self.assertIn("already exists", out["error"])
        self.assertFalse((self.tmp / "i").exists())

    @unittest.skipIf(importlib.util.find_spec("bpy") is not None, "bpy is installed: import would run")
    def test_import_needs_blender(self):
        skinned = self.tmp / "skinned.glb"
        write_glb(skinned, rotate=False)
        code, out = run("import", skinned, "--out", self.tmp / "i")
        self.assertEqual(code, 1)
        self.assertIn("needs Blender", out["error"])
        self.assertFalse((self.tmp / "i").exists())

    def test_verify_rejects_empty_or_failed_import(self):
        for manifest in ({}, {"ok": False, "files": {}}):
            (self.tmp / glb_import.MANIFEST).write_text(json.dumps(manifest))
            code, out = run("verify", self.tmp)
            self.assertEqual((code, out["ok"]), (1, False))

    def test_verify_catches_changes(self):
        folder = self.tmp / "import"
        folder.mkdir()
        (folder / "a.glb").write_bytes(b"glb")
        manifest = {"files": {"source_glb": {"path": "a.glb", "sha256": glb_import.sha256(folder / "a.glb")}}}
        (folder / glb_import.MANIFEST).write_text(json.dumps(manifest))
        code, out = run("verify", folder)
        self.assertEqual((code, out["ok"]), (0, True))
        (folder / "a.glb").write_bytes(b"edited")
        code, out = run("verify", folder)
        self.assertEqual(code, 1)
        self.assertIn("source_glb: a.glb changed", out["problems"])
        code, out = run("verify", self.tmp)
        self.assertEqual(code, 1)


if __name__ == "__main__":
    unittest.main()
