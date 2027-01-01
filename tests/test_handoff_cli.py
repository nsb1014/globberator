"""Handoff routing and failure checks without the engine or Blender."""
import contextlib
import hashlib
import json
import io
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

from globberator import handoff_cli


class HandoffCliTests(unittest.TestCase):
    def test_descriptive_blender_entrypoint_help_and_no_old_alias(self):
        self.assertFalse((handoff_cli.ROOT / "pf.py").exists())
        for args in (["--help"], ["handoff", "--help"], ["bake-controls", "--help"],
                     ["glb", "--help"], ["look", "--help"], ["ship", "--help"], ["audit", "--help"]):
            with self.subTest(args=args):
                run = subprocess.run([sys.executable, handoff_cli.ROOT / "blender_tools.py", *args],
                                     capture_output=True, text=True)
                self.assertEqual(run.returncode, 0, run.stderr)
                self.assertIn("python3 blender_tools.py", run.stdout)
                self.assertNotIn("usage: pf", run.stdout)

    def test_removed_launcher_gives_direct_cli_guidance(self):
        run = subprocess.run([sys.executable, handoff_cli.ROOT / "blender_tools.py", "rust", "build", "recipe.json"],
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
                run.assert_called_once_with(["blender", "-b", "--python-exit-code", "1", "-P", handoff_cli.ROOT / "blender_tools.py",
                                             "--", "handoff", recipe.resolve(), "--out", out.resolve(),
                                             "--engine", binpath, "--fps", "24", "--controls", "--check-rig", game.resolve()])
                self.assertFalse(out.exists())

    def delivery(self, root, options=()):
        root.mkdir()
        recipe, game = root / "recipe.json", root / "asset.glb"
        recipe.write_text("{}")
        game.write_bytes(b"kept GLB")
        manifest = {"format": "globberator.delivery", "version": 1, "id": "0001-example",
                    "engine": "a" * 64, "options": list(options), "files": {
                        role: {"file": path.name, "sha256": hashlib.sha256(path.read_bytes()).hexdigest()}
                        for role, path in (("recipe", recipe), ("glb", game))}}
        delivery = root / "delivery.json"
        delivery.write_text(json.dumps(manifest))
        return delivery, manifest

    def test_delivery_forwards_only_dense_pose_and_geometry_inputs(self):
        with tempfile.TemporaryDirectory() as tmp, contextlib.redirect_stdout(io.StringIO()):
            root = Path(tmp)
            options = ["--no-anim", "--dense", "--voxel", "0.012",
                       "--smoothing", "3", "--clips", "walk", "--lods", "4000,2000",
                       "--texture", "512", "--ao-rays", "8", "--sculpt", "off"]
            delivery, manifest = self.delivery(root / "kept", options)
            out = root / "out"
            binary = root / "engine"
            binary.write_bytes(b"compiled test executable")
            report = root / "dense.report.json"
            report.write_text(json.dumps({"validation": {"errors": 0, "validator": "test"}}))
            summary = {"glb": "dense.glb", "report": str(report)}
            with patch.object(handoff_cli, "engine_path", return_value=binary), \
                    patch.object(handoff_cli.importlib.util, "find_spec", return_value=True), \
                    patch.object(handoff_cli.subprocess, "run") as run, \
                    patch.object(handoff_cli.glb_import, "import_glb", return_value={"blend": "test.blend"}) as importing:
                run.return_value = subprocess.CompletedProcess([], 0, stdout=json.dumps(summary))
                self.assertEqual(handoff_cli.main(["handoff", "--delivery", str(delivery), "--out", str(out)]), 0)
                kept = ["--no-anim", "--voxel", "0.012", "--smoothing", "3",
                        "--clips", "walk", "--sculpt", "off"]
                run.assert_called_once_with([binary, "build", out / "recipe.json", "--dense", "--name",
                                             "creature", "--out", out / "dense", *kept],
                                            stdout=subprocess.PIPE, text=True)
                importing.assert_called_once_with("dense.glb", out / "edit", delivery.parent / "asset.glb", 30,
                                                   rig_sha256=manifest["files"]["glb"]["sha256"])
                self.assertEqual((out / "recipe.json").read_bytes(), (delivery.parent / "recipe.json").read_bytes())
                provenance = json.loads((out / "handoff.json").read_text())["delivery"]
                self.assertEqual(provenance["forwardedOptions"], kept)
                self.assertEqual(provenance["denseOrGameOptionsOmitted"],
                                 ["--dense", "--lods", "4000,2000", "--texture", "512", "--ao-rays", "8"])
                self.assertEqual(provenance["engineSourceDigest"], "a" * 64)
                self.assertEqual(provenance["handoffExecutableSha256"], hashlib.sha256(binary.read_bytes()).hexdigest())

    def test_delivery_corruption_or_unknown_options_never_launches_engine(self):
        failures = [
            ("recipe", lambda m, d: (d.parent / "recipe.json").write_text("changed"), "recipe SHA256"),
            ("glb", lambda m, d: (d.parent / "asset.glb").write_bytes(b"changed"), "GLB SHA256"),
            ("unknown", lambda m, d: m.update(options=["--surprise"]), "Unknown delivery option"),
            ("output override", lambda m, d: m.update(options=["--out", "other"]), "Unknown delivery option"),
            ("name override", lambda m, d: m.update(options=["--name", "other"]), "Unknown delivery option"),
            ("extra flag", lambda m, d: m.update(options=["--no-anim", "true"]), "Unknown delivery option"),
            ("retired root motion", lambda m, d: m.update(options=["--root-motion"]), "author explicit motion.clips.NAME.rootMotion and create a new kept delivery"),
            ("missing value", lambda m, d: m.update(options=["--clips", "--no-anim"]), "Missing delivery option"),
            ("invalid ignored value", lambda m, d: m.update(options=["--lods", "wrong"]), "Invalid delivery option value"),
            ("invalid forwarded value", lambda m, d: m.update(options=["--voxel", "NaN"]), "Invalid delivery option value"),
            ("duplicate", lambda m, d: m.update(options=["--voxel", "0.1", "--voxel", "0.2"]), "Repeated delivery option"),
            ("path", lambda m, d: m["files"]["recipe"].update(file="../recipe.json"), "manifest folder"),
            ("absolute", lambda m, d: m["files"]["recipe"].update(file="/tmp/recipe.json"), "manifest folder"),
            ("windows", lambda m, d: m["files"]["recipe"].update(file="C:\\recipe.json"), "manifest folder"),
            ("symlink", lambda m, d: ((d.parent.parent / "outside.glb").write_bytes(b"kept GLB"),
                                       (d.parent / "asset.glb").unlink(),
                                       (d.parent / "asset.glb").symlink_to(d.parent.parent / "outside.glb")), "outside-folder"),
            ("version", lambda m, d: m.update(version=2), "version 1"),
        ]
        for label, corrupt, message in failures:
            with self.subTest(label=label), tempfile.TemporaryDirectory() as tmp, contextlib.redirect_stderr(io.StringIO()) as err:
                root = Path(tmp)
                delivery, manifest = self.delivery(root / "kept")
                corrupt(manifest, delivery)
                delivery.write_text(json.dumps(manifest))
                with patch.object(handoff_cli, "engine_path") as engine, patch.object(handoff_cli.subprocess, "run") as run:
                    self.assertEqual(handoff_cli.main(["handoff", "--delivery", str(delivery), "--out", str(root / "out")]), 1)
                    self.assertIn(message, err.getvalue())
                    engine.assert_not_called()
                    run.assert_not_called()
                    self.assertFalse((root / "out").exists())

    def test_delivery_cannot_override_reference_or_recipe_and_passes_to_blender(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            delivery, _ = self.delivery(root / "kept")
            out = root / "out"
            binary = root / "engine"
            args = ["handoff", "--delivery", str(delivery), "--out", str(out)]
            for extra in [["--check-rig", "other.glb"], [str(delivery.parent / "recipe.json")]]:
                with contextlib.redirect_stderr(io.StringIO()), patch.object(handoff_cli, "engine_path") as engine:
                    self.assertEqual(handoff_cli.main(args + extra), 1)
                    engine.assert_not_called()
            with patch.object(handoff_cli, "engine_path", return_value=binary), \
                    patch.object(handoff_cli.importlib.util, "find_spec", return_value=None), \
                    patch.object(handoff_cli.shutil, "which", return_value="blender"), \
                    patch.object(handoff_cli.subprocess, "run") as run:
                run.return_value.returncode = 7
                self.assertEqual(handoff_cli.main(args + ["--controls"]), 7)
                run.assert_called_once_with(["blender", "-b", "--python-exit-code", "1", "-P", handoff_cli.ROOT / "blender_tools.py",
                                             "--", "handoff", "--delivery", delivery.resolve(), "--out", out.resolve(),
                                             "--engine", binary, "--fps", "30", "--controls"])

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
                run.assert_called_once_with(["blender", "-b", "--python-exit-code", "1", "-P", handoff_cli.ROOT / "blender_tools.py",
                                             "--", "bake-controls", scene.resolve(), "--out", out.resolve()])


if __name__ == "__main__":
    unittest.main()
