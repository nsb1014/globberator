"""Handoff routing and failure checks without the engine or Blender."""
import contextlib
import io
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

from globberator import handoff_cli


class HandoffCliTests(unittest.TestCase):
    def test_removed_launcher_gives_direct_cli_guidance(self):
        run = subprocess.run([sys.executable, handoff_cli.ROOT / "pf.py", "rust", "build", "recipe.json"],
                             capture_output=True, text=True)
        self.assertEqual(run.returncode, 2)
        self.assertIn("compiled globberator CLI directly", run.stderr)
        self.assertIn("cargo build --locked --release --manifest-path rust/Cargo.toml -p gb-cli", run.stderr)
        self.assertIn("rust/target/release/globberator", run.stderr)
        self.assertNotIn("Traceback", run.stderr)

    def test_missing_engine_stops_before_creating_output(self):
        with tempfile.TemporaryDirectory() as tmp:
            recipe = Path(tmp) / "recipe.json"
            recipe.write_text("{}")
            out = Path(tmp) / "out"
            err = io.StringIO()
            with patch.object(handoff_cli.shutil, "which", return_value=None), \
                    patch.object(handoff_cli.subprocess, "run") as run, contextlib.redirect_stderr(err):
                self.assertEqual(handoff_cli.main(["handoff", str(recipe), "--out", str(out)]), 1)
                self.assertIn("--engine", err.getvalue())
                self.assertFalse(out.exists())
                run.assert_not_called()

    def test_engine_path_selection(self):
        with patch.object(handoff_cli.shutil, "which", return_value="/test/globberator") as which:
            self.assertEqual(handoff_cli.engine_path(), Path("/test/globberator").resolve())
            which.assert_called_once_with("globberator")
        with patch.object(handoff_cli.shutil, "which", return_value="/test/explicit") as which:
            self.assertEqual(handoff_cli.engine_path(Path("/test/explicit")), Path("/test/explicit").resolve())
            which.assert_called_once_with(str(Path("/test/explicit").resolve()))

    def test_direct_engine_failure_does_not_start_import(self):
        with tempfile.TemporaryDirectory() as tmp:
            recipe = Path(tmp) / "recipe.json"
            recipe.write_text("{}")
            out = Path(tmp) / "out"
            binpath = Path("/test/globberator").resolve()
            with patch.object(handoff_cli, "engine_path", return_value=binpath), \
                    patch.object(handoff_cli.importlib.util, "find_spec", return_value=True), \
                    patch.object(handoff_cli.subprocess, "run") as run, \
                    patch.object(handoff_cli.glb_import, "import_glb") as importing:
                run.return_value.returncode = 101
                self.assertEqual(handoff_cli.main(["handoff", str(recipe), "--out", str(out)]), 101)
                run.assert_called_once_with([binpath, "build", out / "recipe.json", "--dense", "--name",
                                             "creature", "--out", out / "dense"], stdout=subprocess.PIPE, text=True)
                importing.assert_not_called()
                self.assertEqual((out / "recipe.json").read_bytes(), recipe.read_bytes())

    def test_external_blender_receives_compiled_engine_and_options(self):
        with tempfile.TemporaryDirectory() as tmp:
            recipe = Path(tmp) / "recipe.json"
            recipe.write_text("{}")
            game = Path(tmp) / "game.glb"
            game.touch()
            out = Path(tmp) / "out"
            binpath = Path("/test/globberator").resolve()
            with patch.object(handoff_cli, "engine_path", return_value=binpath), \
                    patch.object(handoff_cli.importlib.util, "find_spec", return_value=None), \
                    patch.object(handoff_cli.shutil, "which", return_value="blender"), \
                    patch.object(handoff_cli.subprocess, "run") as run:
                run.return_value.returncode = 7
                self.assertEqual(handoff_cli.main(["handoff", str(recipe), "--out", str(out), "--controls",
                                                    "--fps", "24", "--check-rig", str(game)]), 7)
                run.assert_called_once_with(["blender", "-b", "--python-exit-code", "1", "-P", handoff_cli.ROOT / "pf.py",
                                             "--", "handoff", recipe.resolve(), "--out", out.resolve(),
                                             "--engine", binpath, "--fps", "24", "--controls", "--check-rig", game.resolve()])
                self.assertFalse(out.exists())

    def test_bake_controls_never_resolves_engine(self):
        with tempfile.TemporaryDirectory() as tmp:
            scene = Path(tmp) / "scene.blend"
            scene.touch()
            out = Path(tmp) / "out.blend"
            with patch.object(handoff_cli, "engine_path") as engine, \
                    patch.object(handoff_cli.importlib.util, "find_spec", return_value=None), \
                    patch.object(handoff_cli.shutil, "which", return_value="blender"), \
                    patch.object(handoff_cli.subprocess, "run") as run:
                run.return_value.returncode = 9
                self.assertEqual(handoff_cli.main(["bake-controls", str(scene), "--out", str(out)]), 9)
                engine.assert_not_called()
                run.assert_called_once_with(["blender", "-b", "--python-exit-code", "1", "-P", handoff_cli.ROOT / "pf.py",
                                             "--", "bake-controls", scene.resolve(), "--out", out.resolve()])


if __name__ == "__main__":
    unittest.main()
