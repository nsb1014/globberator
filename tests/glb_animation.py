"""Focused GLB import and exact-export animation regressions. No committed GLBs.

python3 tests/glb_animation.py
blender -b --python-exit-code 1 -P tests/glb_animation.py
"""
import contextlib
import io
import json
import math
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
import numpy as np

try:
    import bpy
except ImportError:
    bpy = None


def write_glb(path, rotate, start=0, unnamed=False, name="flop", events=None, malformed=False,
              regions=None, region_names=None):
    """One skinned triangle with a stationary joint origin and optional rotation."""
    data = bytearray()
    views, accessors = [], []

    def attr(rows, component, kind, dtype, **bounds):
        array = np.asarray(rows, dtype=dtype)
        data.extend(b"\0" * (-len(data) % 4))
        views.append(dict(buffer=0, byteOffset=len(data), byteLength=array.nbytes))
        accessors.append(dict(bufferView=len(views) - 1, componentType=component,
                              count=len(rows), type=kind, **bounds))
        data.extend(array.tobytes())
        return len(accessors) - 1

    p = attr([[0, 0, 0], [1, 0, 0], [0, 1, 0]], 5126, "VEC3", "<f4", min=[0, 0, 0], max=[1, 1, 0])
    j = attr([[0, 0, 0, 0]] * 3, 5123, "VEC4", "<u2")
    w = attr([[1, 0, 0, 0]] * 3, 5126, "VEC4", "<f4")
    idx = attr([0, 1, 2], 5123, "SCALAR", "<u2")
    t = attr([start, start + 1], 5126, "SCALAR", "<f4", min=[start], max=[start + 1])
    q = math.sqrt(0.5)
    end = [0, 0, q, q] if rotate else [0, 0, 0, 1]
    r = attr([[0, 0, 0, 1], end], 5126, "VEC4", "<f4")
    document = dict(
        asset={"version": "2.0"}, scene=0, scenes=[dict(nodes=[0, 1])],
        nodes=[dict(name="ear"), dict(name="mesh", mesh=0, skin=0)],
        skins=[dict(joints=[0])],
        meshes=[dict(primitives=[dict(indices=idx, attributes=dict(POSITION=p, JOINTS_0=j, WEIGHTS_0=w))])],
        animations=[dict(name=name, channels=[dict(sampler=0, target=dict(node=0, path="rotation"))],
                         samplers=[dict(input=t, output=r, interpolation="LINEAR")])],
        buffers=[dict(byteLength=len(data))], accessors=accessors, bufferViews=views,
    )
    if regions is not None:
        document["meshes"][0]["primitives"][0]["attributes"]["_REGION"] = attr(regions, 5126, "SCALAR", "<f4")
        document["buffers"][0]["byteLength"] = len(data)
    if region_names is not None:
        document["scenes"][0]["extras"] = {"globberator": {"regions": region_names}}
    if malformed:
        del document["animations"][0]["samplers"][0]["input"]
    if events:
        document["animations"][0]["extras"] = {"globberator": {"events": events}}
    if unnamed:
        del document["animations"][0]["name"]
    js = json.dumps(document, separators=(",", ":")).encode()
    js += b" " * (-len(js) % 4)
    path.write_bytes(struct.pack("<4sII", b"glTF", 2, 28 + len(js) + len(data))
                     + struct.pack("<I4s", len(js), b"JSON") + js
                     + struct.pack("<I4s", len(data), b"BIN\0") + data)


class AnimationRegressions(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.source = self.root / "source.glb"
        write_glb(self.source, rotate=True)

    def compare(self, other):
        if bpy is not None:
            from globberator.glb_compare import compare
            result = compare(self.source, other)
            return (0 if result["ok"] else 1), result
        p = subprocess.run([sys.executable, str(ROOT / "blender_tools.py"), "glb", "compare",
                            str(self.source), str(other)], capture_output=True, text=True, check=False)
        return p.returncode, json.loads(p.stdout)

    def test_named_regions_detect_missing_zeroed_and_invalid_indices(self):
        names = ["body", "horn"]
        write_glb(self.source, rotate=True, regions=[0, 1, 1], region_names=names)
        self.assertEqual(self.compare(self.source)[0], 0)
        result = self.root / "region.glb"
        for regions in (None, [0, 0, 0], [0, 1, 2], [0, 1, .5]):
            with self.subTest(regions=regions):
                write_glb(result, rotate=True, regions=regions, region_names=names)
                status, report = self.compare(result)
                self.assertEqual(status, 1, report)
                self.assertIn("regions", report["differences"])

    def test_region_comparison_follows_vertex_map_including_copies(self):
        from globberator.glb_compare import compare_regions

        class Scene:
            def __init__(self, names):
                self.names = names

            def scene_extras(self):
                return {"globberator": {"regions": self.names}}

        a, b = Scene(["body", "horn"]), Scene(["horn", "body"])
        ma = {"POSITION": np.zeros((3, 3)), "_REGION": np.array([[0], [1], [1]])}
        # Vertex map is reordered, and source vertex 1 appears twice (as at a seam).
        source_of = np.array([1, 0, 2, 1])
        mb = {"POSITION": np.zeros((4, 3)), "_REGION": np.array([[0], [1], [0], [0]])}
        report = {"checks": {}, "differences": []}
        compare_regions(a, b, ma, mb, source_of, report)
        self.assertTrue(report["checks"]["regions"]["ok"])
        mb["_REGION"][3, 0] = 1
        report = {"checks": {}, "differences": []}
        compare_regions(a, b, ma, mb, source_of, report)
        self.assertEqual(report["differences"], ["regions"])
        self.assertEqual(report["checks"]["regions"]["vertices_changed"], 1)

    @unittest.skipIf(bpy is None, "requires Blender")
    def test_named_regions_survive_exact_export(self):
        from globberator import glb_import
        from globberator.glb_compare import compare

        write_glb(self.source, rotate=True, regions=[0, 1, 1], region_names=["body", "horn"])
        out = self.root / "regions"
        imported = glb_import.import_glb(self.source, out)
        saved = json.loads((out / "import.json").read_text())
        self.assertEqual(imported["comparison_profile"], saved["comparison_profile"])
        self.assertEqual(imported["comparison_profile"]["normal_tolerance"],
                         saved["round_trip"]["tolerance"]["normal"])
        self.assertEqual(imported["comparison_profile"]["allow_splits"], saved["round_trip"]["allow_splits"])
        self.assertEqual(imported["compare_command"], saved["compare_command"])
        result = compare(self.source, out / "roundtrip/source.glb")
        self.assertTrue(result["checks"]["regions"]["ok"], result)

    def test_lost_leaf_rotation_is_detected(self):
        frozen = self.root / "frozen.glb"
        write_glb(frozen, rotate=False)
        self.assertEqual(self.compare(self.source)[0], 0)
        status, report = self.compare(frozen)
        self.assertEqual(status, 1)
        self.assertEqual(report["differences"], ["joint_basis"])
        self.assertEqual(report["checks"]["joint_basis"]["mismatched"], ["flop"])

    def test_shifted_clip_compares_in_local_time(self):
        shifted = self.root / "shifted.glb"
        write_glb(shifted, rotate=True, start=.5)
        status, report = self.compare(shifted)
        self.assertEqual(status, 0, report)
        self.assertEqual(report["checks"]["clip_durations"]["durations"]["flop"], [1, 1])

    def test_event_timeline_detects_keys_moved_under_fixed_events(self):
        events = [{"type": "footdown", "time": .75}]
        write_glb(self.source, rotate=True, start=.5, events=events)
        shifted = self.root / "shifted.glb"
        write_glb(shifted, rotate=True, events=events)
        status, report = self.compare(shifted)
        self.assertEqual(status, 1)
        self.assertEqual(report["differences"], ["event_timeline"])

    @unittest.skipIf(bpy is None, "requires Blender")
    def test_absolute_event_times_survive_exact_export(self):
        from globberator import glb_import
        from globberator.glb import Glb

        events = [{"type": "footdown", "time": .75}]
        write_glb(self.source, rotate=True, start=.5, events=events)
        out = self.root / "timed"
        glb_import.import_glb(self.source, out)
        result = Glb(out / "roundtrip/source.glb")
        clip = result.animations()["flop"]
        self.assertEqual(result.time_range(clip), (.5, 1.5))
        self.assertEqual(clip["extras"]["globberator"]["events"], events)

    @unittest.skipIf(bpy is None, "requires Blender")
    def test_name_at_nla_track_limit_round_trips(self):
        from globberator import glb_import
        from globberator.glb import Glb

        name = "é" * 31 + "a"
        write_glb(self.source, rotate=True, name=name)
        out = self.root / "boundary"
        glb_import.import_glb(self.source, out)
        self.assertEqual(list(Glb(out / "roundtrip/source.glb").animations()), [name])

    @unittest.skipIf(bpy is None, "requires Blender")
    def test_long_utf8_name_and_malformed_sampler_record_failures(self):
        from globberator import glb_import

        limit = 63
        for label, options in [("long", {"name": "é" * ((limit + 1) // 2)}),
                               ("missing_input", {"malformed": True})]:
            with self.subTest(label=label):
                write_glb(self.source, rotate=True, **options)
                out = self.root / label
                with self.assertRaises(glb_import.Failure) as caught:
                    glb_import.import_glb(self.source, out)
                if label == "long":
                    self.assertIn(f"at most {limit} bytes", str(caught.exception))
                self.assertFalse(json.loads((out / glb_import.MANIFEST).read_text())["ok"])
                self.assertFalse(glb_import.verify(out)["ok"])

    @unittest.skipIf(bpy is None, "requires Blender")
    def test_shifted_unnamed_import_has_no_local_record(self):
        from globberator import glb_import
        from globberator.glb import Glb

        write_glb(self.source, rotate=True, start=.5, unnamed=True)
        out = self.root / "edit"
        glb_import.import_glb(self.source, out)
        result = Glb(out / "roundtrip/source.glb")
        self.assertEqual(list(result.animations()), ["Anim_0"])
        self.assertNotIn("globberator_import", result.scene_extras())
        self.assertNotIn(str(self.root), json.dumps(result.json))
        self.assertTrue(glb_import.verify(out)["ok"])

    @unittest.skipIf(bpy is None, "requires Blender")
    def test_runtime_error_before_scene_save(self):
        from globberator import glb_import, glb_import_blender

        out = self.root / "early-failure"
        stdout = io.StringIO()
        with patch.object(glb_import_blender, "import_file", side_effect=RuntimeError("missing track")):
            with contextlib.redirect_stdout(stdout):
                code = glb_import.main(["import", str(self.source), "--out", str(out)])
        self.assertEqual(code, 1)
        result = json.loads(stdout.getvalue())
        self.assertFalse(result["ok"])
        self.assertIn("missing track", result["error"])
        manifest = json.loads((out / glb_import.MANIFEST).read_text())
        self.assertFalse(manifest["ok"])
        self.assertEqual(list(manifest["files"]), ["source_glb"])

    @unittest.skipIf(bpy is None, "requires Blender")
    def test_failed_import_records_error_and_partial_files(self):
        from globberator import glb_import, toolkit

        out = self.root / "failed"
        stdout = io.StringIO()
        with patch.object(toolkit, "ship", side_effect=ValueError("invalid strip")), contextlib.redirect_stdout(stdout):
            code = glb_import.main(["import", str(self.source), "--out", str(out)])
        self.assertEqual(code, 1)
        self.assertIn("invalid strip", stdout.getvalue())
        manifest = json.loads((out / glb_import.MANIFEST).read_text())
        self.assertFalse(manifest["ok"])
        self.assertIn("blend", manifest["files"])
        self.assertFalse(glb_import.verify(out)["ok"])
        self.assertEqual(json.loads((out / "import.json").read_text())["stopped"], "invalid strip")

    @unittest.skipIf(bpy is None, "run with Blender to test exact export")
    def test_exact_export_refuses_strip_retiming(self):
        from globberator import toolkit
        from globberator.glb import Glb

        bpy.ops.wm.read_factory_settings(use_empty=True)
        bpy.context.scene.render.fps = 30
        self.assertIn("FINISHED", bpy.ops.import_scene.gltf(filepath=str(self.source)))
        arm = next(o for o in bpy.context.scene.objects if o.type == "ARMATURE")
        track = arm.animation_data.nla_tracks[0]
        strip = track.strips[0]
        strip.action.name = track.name

        leftover = strip.action.copy()
        leftover.name = "flop_old"
        arm.animation_data.action = leftover
        bpy.context.scene["globberator_import"] = "/private/local/recipe"
        # Simulate a user filter that hides the clip we need and keeps the old one.
        toolkit._filter_actions({leftover})
        original = toolkit.ship(str(self.root / "original"), formats=("glb",), exact=True)
        exported = Glb(original["paths"][0])
        self.assertEqual(set(exported.animations()), {track.name})
        self.assertNotIn("globberator_import", exported.scene_extras())
        self.assertNotIn("flop_old", json.dumps(exported.json))
        self.assertEqual(bpy.context.scene["globberator_import"], "/private/local/recipe")
        self.assertEqual(arm.animation_data.action, leftover)
        self.assertEqual({item.action for item in bpy.data.scenes[0].gltf_action_filter if item.keep}, {leftover})
        self.assertAlmostEqual(exported.duration(exported.animations()[track.name]), 1.0, places=5)

        strip.scale = 2.0
        dest = self.root / "retimed"
        with self.assertRaisesRegex(ValueError, "bake the strip timing"):
            toolkit.ship(str(dest), formats=("glb",), exact=True)
        self.assertFalse(dest.exists())


if __name__ == "__main__":
    suite = unittest.defaultTestLoader.loadTestsFromTestCase(AnimationRegressions)
    if not unittest.TextTestRunner(verbosity=2).run(suite).wasSuccessful():
        raise SystemExit(1)
