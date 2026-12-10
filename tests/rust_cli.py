"""`pf rust` command-line checks that need neither Blender nor globberator-rs.

python3 tests/rust_cli.py   (NumPy only)

The handoff refuses bad inputs before it needs Blender, `verify` catches
changed files, and nothing here runs a Rust binary.
"""
import contextlib
import io
import json
from pathlib import Path
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
sys.path.insert(0, str(ROOT / "tests"))

from globberator import rust  # noqa: E402
from rust_animation import write_glb  # noqa: E402


def run(*argv):
    out = io.StringIO()
    with contextlib.redirect_stdout(out):
        code = rust.main([str(a) for a in argv])
    return code, json.loads(out.getvalue())


class RustCli(unittest.TestCase):
    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp())

    def test_only_file_commands(self):
        commands = rust.build_parser()._subparsers._group_actions[0].choices
        self.assertEqual(sorted(commands), ["compare", "handoff", "verify"])

    def test_handoff_refuses_before_blender(self):
        code, out = run("handoff", self.tmp / "missing.glb", "--out", self.tmp / "h")
        self.assertEqual(code, 1)
        self.assertIn("not found", out["error"])

        plain = self.tmp / "plain.glb"
        write_glb(plain, rotate=False)
        code, out = run("handoff", plain, "--out", self.tmp / "h")
        self.assertEqual(code, 1)
        self.assertIn("globberator metadata", out["error"])
        self.assertFalse((self.tmp / "h").exists())

        (self.tmp / "taken").mkdir()
        code, out = run("handoff", plain, "--out", self.tmp / "taken")
        self.assertEqual(code, 1)
        self.assertIn("already exists", out["error"])

    def test_verify_catches_changes(self):
        folder = self.tmp / "handoff"
        folder.mkdir()
        (folder / "a.glb").write_bytes(b"glb")
        manifest = {"files": {"dense_glb": {"path": "a.glb", "sha256": rust.sha256(folder / "a.glb")}}}
        (folder / rust.MANIFEST).write_text(json.dumps(manifest))
        code, out = run("verify", folder)
        self.assertEqual((code, out["ok"]), (0, True))
        (folder / "a.glb").write_bytes(b"edited")
        code, out = run("verify", folder)
        self.assertEqual(code, 1)
        self.assertIn("dense_glb: a.glb changed", out["problems"])
        code, out = run("verify", self.tmp)
        self.assertEqual(code, 1)


if __name__ == "__main__":
    unittest.main()
