"""Focused Rust-to-Blender animation regressions. No committed GLBs or Rust build.

python3 tests/rust_animation.py
blender -b --python-exit-code 1 -P tests/rust_animation.py
"""
import json
import math
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
import numpy as np

try:
    import bpy
except ImportError:
    bpy = None


def write_glb(path, rotate):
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
    t = attr([0, 1], 5126, "SCALAR", "<f4", min=[0], max=[1])
    q = math.sqrt(0.5)
    end = [0, 0, q, q] if rotate else [0, 0, 0, 1]
    r = attr([[0, 0, 0, 1], end], 5126, "VEC4", "<f4")
    document = dict(
        asset={"version": "2.0"}, scene=0, scenes=[dict(nodes=[0, 1])],
        nodes=[dict(name="ear"), dict(name="mesh", mesh=0, skin=0)],
        skins=[dict(joints=[0])],
        meshes=[dict(primitives=[dict(indices=idx, attributes=dict(POSITION=p, JOINTS_0=j, WEIGHTS_0=w))])],
        animations=[dict(name="flop", channels=[dict(sampler=0, target=dict(node=0, path="rotation"))],
                         samplers=[dict(input=t, output=r, interpolation="LINEAR")])],
        buffers=[dict(byteLength=len(data))], accessors=accessors, bufferViews=views,
    )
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
        p = subprocess.run([sys.executable, str(ROOT / "pf.py"), "rust", "compare",
                            str(self.source), str(other)], capture_output=True, text=True, check=False)
        return p.returncode, json.loads(p.stdout)

    def test_lost_leaf_rotation_is_detected(self):
        frozen = self.root / "frozen.glb"
        write_glb(frozen, rotate=False)
        self.assertEqual(self.compare(self.source)[0], 0)
        status, report = self.compare(frozen)
        self.assertEqual(status, 1)
        self.assertEqual(report["differences"], ["joint_basis"])
        self.assertEqual(report["checks"]["joint_basis"]["mismatched"], ["flop"])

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

        original = toolkit.ship(str(self.root / "original"), formats=("glb",), exact=True)
        exported = Glb(original["paths"][0])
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
