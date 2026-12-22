"""Shape weights read back from a GLB, played as the file says to."""
import json
from pathlib import Path
import struct
import sys
import tempfile
import unittest

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from globberator import glb_compare
from globberator.glb import Glb


def write(path, clips, still=None):
    """One skinned triangle with a shape, and a clip for each (name, interpolation, times, values)."""
    data, views, accessors = b"", [], []

    def add(values, kind, component=5126, dtype="<f4"):
        nonlocal data
        values = np.asarray(values, dtype)
        views.append({"buffer": 0, "byteOffset": len(data), "byteLength": values.nbytes})
        data += values.tobytes() + b"\0" * (-values.nbytes % 4)
        width = {"SCALAR": 1, "VEC3": 3, "VEC4": 4, "MAT4": 16}[kind]
        accessors.append({"bufferView": len(views) - 1, "componentType": component, "count": values.size // width, "type": kind,
                          **({"min": values.reshape(-1, width).min(0).tolist(), "max": values.reshape(-1, width).max(0).tolist()} if width in (1, 3) else {})})
        return len(accessors) - 1

    mesh = {"primitives": [{"attributes": {
        "POSITION": add([[0, 0, 0], [1, 0, 0], [0, 0, 1]], "VEC3"), "NORMAL": add([[0, 1, 0]] * 3, "VEC3"),
        "JOINTS_0": add([[0, 0, 0, 0]] * 3, "VEC4", 5121, "u1"), "WEIGHTS_0": add([[1, 0, 0, 0]] * 3, "VEC4")},
        "indices": add([0, 2, 1], "SCALAR", 5123, "<u2"), "targets": [{"POSITION": add([[0, 1, 0]] * 3, "VEC3")}]}],
        "extras": {"targetNames": ["swell"]}}
    if still is not None:
        mesh["weights"] = [still]
    doc = {"asset": {"version": "2.0"}, "scene": 0, "scenes": [{"nodes": [0, 1]}],
           "nodes": [{"name": "bone"}, {"name": "Skin", "mesh": 0, "skin": 0}], "meshes": [mesh],
           "skins": [{"joints": [0], "inverseBindMatrices": add(np.eye(4), "MAT4")}],
           "animations": [{"name": n, "samplers": [{"input": add(t, "SCALAR"), "output": add(v, "SCALAR"), "interpolation": how}],
                           "channels": [{"sampler": 0, "target": {"node": 1, "path": "weights"}}]} if how else
                          {"name": n, "samplers": [{"input": add(t, "SCALAR"), "output": add([[0, 0, 0]] * len(t), "VEC3")}],
                           "channels": [{"sampler": 0, "target": {"node": 0, "path": "translation"}}]} for n, how, t, v in clips],
           "bufferViews": views, "accessors": accessors, "buffers": [{"byteLength": len(data)}]}
    text = json.dumps(doc).encode()
    text += b" " * (-len(text) % 4)
    path.write_bytes(struct.pack("<4sII", b"glTF", 2, 28 + len(text) + len(data)) + struct.pack("<I4s", len(text), b"JSON") + text
                     + struct.pack("<I4s", len(data), b"BIN\0") + data)
    return path


class ShapeWeights(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.addCleanup(self.dir.cleanup)

    def file(self, name, *args, **kw):
        return write(Path(self.dir.name) / f"{name}.glb", *args, **kw)

    def test_each_interpolation_is_played(self):
        g = Glb(self.file("a", [("line", "LINEAR", [0, 1], [0, 1]), ("step", "STEP", [0, 1], [0, 1]),
                                ("curve", "CUBICSPLINE", [0, 1], [0, 0, 0, 2, 1, 0]), ("still", None, [0, 1], None)], still=0.3))
        at = lambda clip: g.shape_weights(g.animations()[clip], 0, [0, 0.5, 1])["swell"].round(6).tolist()
        self.assertEqual(at("line"), [0, 0.5, 1])
        self.assertEqual(at("step"), [0, 0, 1])
        self.assertEqual(at("curve"), [0, 0.25, 1])
        self.assertEqual(at("still"), [0.3, 0.3, 0.3])

    def test_the_same_keys_played_another_way_are_reported(self):
        def shape_motion(a, b):
            r = glb_compare.compare(self.file("a", **a), self.file("b", **b))
            return r["checks"]["shape_motion"]["ok"]
        line = {"clips": [("act", "LINEAR", [0, 1], [0, 1])]}
        self.assertTrue(shape_motion(line, line))
        self.assertFalse(shape_motion(line, {"clips": [("act", "STEP", [0, 1], [0, 1])]}))
        self.assertFalse(shape_motion(line, {"clips": [("act", "CUBICSPLINE", [0, 1], [0, 0, 0, 2, 1, 0])]}))
        # A bump far narrower than the even samples.
        flat = {"clips": [("act", "LINEAR", [0, 10], [0, 0])]}
        self.assertFalse(shape_motion(flat, {"clips": [("act", "LINEAR", [0, 3.301, 3.302, 3.303, 10], [0, 0, 1, 0, 0])]}))
        still = {"clips": [("act", None, [0, 1], None)]}
        self.assertFalse(shape_motion(still, {**still, "still": 0.5}))


if __name__ == "__main__":
    unittest.main()
