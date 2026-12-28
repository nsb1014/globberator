"""Small, generated GLB reader contracts. No checked-in asset or Blender dependency."""
import json
import struct
import tempfile
import unittest
from pathlib import Path

import numpy as np

from globberator.glb import Glb
from tests.glb_animation import write_glb


def write(path, doc, data):
    text = json.dumps(doc).encode()
    text += b" " * (-len(text) % 4)
    data += bytes(-len(data) % 4)
    path.write_bytes(struct.pack("<4sII", b"glTF", 2, 28 + len(text) + len(data))
                     + struct.pack("<I4s", len(text), b"JSON") + text
                     + struct.pack("<I4s", len(data), b"BIN\0") + data)


class Reader(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.path = Path(tmp.name) / "control.glb"
        write_glb(self.path, True)
        g = Glb(self.path)
        self.doc, self.data = g.json, g.bin

    def read(self):
        write(self.path, self.doc, self.data)
        return Glb(self.path)

    def test_packed_interleaved_exact_end_and_one_byte_past(self):
        self.data = struct.pack("<2xB3fB3f", 0, 1, 2, 3, 0, 4, 5, 6)
        # Pack an unaligned accessor ending exactly at the actual BIN boundary.
        self.doc["buffers"] = [{"byteLength": 28}]
        self.doc["bufferViews"] = [{"buffer": 0, "byteOffset": 2, "byteLength": 26, "byteStride": 13}]
        self.doc["accessors"] = [{"type": "VEC3", "componentType": 5126, "count": 2, "bufferView": 0, "byteOffset": 1}]
        np.testing.assert_array_equal(self.read().accessor(0), [[1, 2, 3], [4, 5, 6]])
        self.doc["bufferViews"][0]["byteLength"] -= 1
        np.testing.assert_array_equal(self.read().accessor(0), [[1, 2, 3], [4, 5, 6]])
        self.doc["accessors"][0]["byteOffset"] += 1
        with self.assertRaisesRegex(ValueError, r"control.glb: accessors\[0\].*exceeds embedded binary"):
            self.read().accessor(0)

    def test_advisory_metadata_does_not_change_geometry(self):
        expected = self.read().primitive()
        for logical in (35, len(self.data) + 4, None):
            if logical is None:
                self.doc["buffers"][0].pop("byteLength", None)
            else:
                self.doc["buffers"][0]["byteLength"] = logical
            self.doc["bufferViews"][0]["byteLength"] = 35
            self.doc["bufferViews"][0].pop("buffer", None)
            self.doc["accessors"][0]["normalized"] = True
            actual = self.read().primitive()
            for key in expected:
                np.testing.assert_array_equal(actual[key], expected[key])
        self.doc["bufferViews"][0]["byteOffset"] = len(self.data) - 35
        with self.assertRaisesRegex(ValueError, r"control.glb: accessors\[0\].*exceeds embedded binary"):
            self.read().primitive()

    def test_trailing_bytes_after_bin(self):
        expected = self.read().primitive()
        data = self.path.read_bytes()
        for n in (2, 4):
            copy = bytearray(data + bytes(n))
            struct.pack_into("<I", copy, 8, len(copy))
            self.path.write_bytes(copy)
            for key, actual in Glb(self.path).primitive().items():
                np.testing.assert_array_equal(actual, expected[key])

    def test_external_and_extension_only_textures_are_unconsumed(self):
        expected = self.read().primitive()
        self.doc["images"] = [{"uri": "local.png"}, {"uri": "local.webp"}]
        self.doc["textures"] = [{"source": 0}, {"extensions": {"EXT_texture_webp": {"source": 1}}}]
        self.doc["materials"] = [{"normalTexture": {"index": 0},
                                 "pbrMetallicRoughness": {"baseColorTexture": {"index": 1}}}]
        self.doc["meshes"][0]["primitives"][0]["material"] = 0
        for key, actual in self.read().primitive().items():
            np.testing.assert_array_equal(actual, expected[key])

    def test_equal_time_keys_preserve_playback(self):
        clean = self.read()
        expected = [clean.world_pose(clean.animations()["flop"], t) for t in (0, .25, .5, 1)]
        sam = self.doc["animations"][0]["samplers"][0]
        for ref in [sam["input"], sam["output"]]:
            acc = self.doc["accessors"][ref]
            view = self.doc["bufferViews"][acc["bufferView"]]
            length = view["byteLength"]
            start = view.get("byteOffset", 0)
            half = length // 2
            rows = self.data[start:start + length]
            view["byteOffset"] = len(self.data)
            view["byteLength"] += half
            self.data += rows + rows[half:]
            acc["count"] += 1
        self.doc["buffers"][0]["byteLength"] = len(self.data)
        equal = self.read()
        for t, before in zip((0, .25, .5, 1), expected):
            for k, after in equal.world_pose(equal.animations()["flop"], t).items():
                np.testing.assert_array_equal(before[k], after)

    def test_unused_joint_slot_does_not_change_comparison(self):
        from globberator.glb_compare import compare
        clean = self.read()
        expected = clean.primitive()
        prim = self.doc["meshes"][0]["primitives"][0]
        ref = prim["attributes"]["JOINTS_0"]
        offset = self.doc["bufferViews"][self.doc["accessors"][ref]["bufferView"]]["byteOffset"]
        self.data = bytearray(self.data)
        struct.pack_into("<H", self.data, offset + 2, 1)
        variant = self.read()
        np.testing.assert_array_equal(variant.primitive()["JOINTS_0"], expected["JOINTS_0"])
        self.assertEqual(variant.accessor(ref)[0, 1], 1)  # Raw storage is unchanged.
        self.assertTrue(compare(clean, variant)["ok"])
        struct.pack_into("<H", self.data, offset, 1)
        with self.assertRaisesRegex(ValueError, r"control.glb: meshes.*expected joint indices"):
            self.read().primitive()

    def test_implicit_sparse_normalized_last_row(self):
        self.data = bytes([2, 0, 127, 255])
        self.doc["buffers"] = [{"byteLength": 4}]
        self.doc["bufferViews"] = [{"buffer": 0, "byteLength": 1}, {"buffer": 0, "byteOffset": 1, "byteLength": 3}]
        self.doc["accessors"] = [{"type": "VEC3", "componentType": 5121, "count": 3, "normalized": True,
                                 "sparse": {"count": 1, "indices": {"componentType": 5121, "bufferView": 0},
                                            "values": {"bufferView": 1}}}]
        np.testing.assert_array_equal(self.read().accessor(0), [[0, 0, 0], [0, 0, 0], [0, 127/255, 1]])
        self.data = bytes([3, 0, 127, 255])
        with self.assertRaisesRegex(ValueError, r"control.glb: accessors\[0\].sparse.indices"):
            self.read().accessor(0)

    def test_refuses_external_only_on_consumption(self):
        self.doc["buffers"].append({"byteLength": 36, "uri": "unused.bin"})
        self.doc["bufferViews"].append({"buffer": 1, "byteLength": 36})
        self.read().accessor(0)
        self.doc["accessors"][0]["bufferView"] = len(self.doc["bufferViews"]) - 1
        with self.assertRaisesRegex(ValueError, r"control.glb: bufferViews.*embedded buffer"):
            self.read().accessor(0)

    def test_hierarchy_order_and_parent_contract(self):
        self.doc["nodes"] = [{"name": "leaf"}, {"children": [0], "translation": [1, 2, 3]}]
        np.testing.assert_array_equal(self.read().world_pose(None, 0)["leaf"][:3, 3], [1, 2, 3])
        self.doc["nodes"].append({"children": [0]})
        with self.assertRaisesRegex(ValueError, r"control.glb: nodes\[2\].children\[0\].*parent"):
            self.read()

    def test_null_children_match_absent_children(self):
        self.doc["nodes"] = [{"name": "leaf"}, {"children": [0], "translation": [1, 2, 3]}]
        clean = self.read()
        self.doc["nodes"][0]["children"] = None
        variant = self.read()
        self.assertEqual(variant.parent, clean.parent)
        for name, pose in variant.world_pose(None, 0).items():
            np.testing.assert_array_equal(pose, clean.world_pose(None, 0)[name])
        self.doc["nodes"][0]["children"] = False
        with self.assertRaisesRegex(ValueError, r"control.glb: nodes\[0\].children"):
            self.read()

    def test_null_node_names_match_absent_names_and_remain_distinct(self):
        from globberator.glb_compare import compare
        for node in self.doc["nodes"]:
            node.pop("name", None)
        clean = self.read()
        for node in self.doc["nodes"]:
            node["name"] = None
        variant = self.read()
        self.assertEqual(variant.skin()[0], clean.skin()[0])
        self.assertEqual(variant.skinned_meshes(), clean.skinned_meshes())
        self.assertEqual(list(variant.world_pose(None, 0)), ["node0", "node1"])
        self.assertTrue(compare(clean, variant)["ok"])

    def test_array_lookup_and_only_consumed_animation(self):
        anim = self.doc["animations"][0]
        anim["channels"][0]["sampler"] = len(anim["samplers"])
        g = self.read()
        g.primitive()
        g.world_pose(None, 0)
        clip = g.animations()["flop"]
        with self.assertRaisesRegex(ValueError, r"control.glb: animations\[0\].channels\[0\].sampler"):
            g.world_pose(clip, .5)
        with self.assertRaisesRegex(ValueError, "control.glb: accessors"):
            g.accessor(-1)

    def test_shape_and_skin_references_report_the_use_site(self):
        self.doc["skins"][0]["joints"] = [len(self.doc["nodes"])]
        with self.assertRaisesRegex(ValueError, r"control.glb: skins\[0\].joints\[0\]"):
            self.read().skin()
        self.doc["skins"][0]["joints"] = [0]
        self.doc["animations"][0]["samplers"][0]["output"] = 0  # POSITION is VEC3; rotation is VEC4.
        g = self.read()
        with self.assertRaisesRegex(ValueError, r"control.glb: animations\[0\].samplers\[0\].output"):
            g.channels(g.animations()["flop"])

    def test_empty_exact_end_view(self):
        self.doc["accessors"][0].update(count=0, byteOffset=len(self.data))
        self.assertEqual(self.read().accessor(0).shape, (0, 3))
        self.doc["accessors"][0]["byteOffset"] += 1
        with self.assertRaisesRegex(ValueError, r"control.glb: accessors\[0\]"):
            self.read().accessor(0)

    def test_framing_exact_length(self):
        self.read()
        data = bytearray(self.path.read_bytes())
        struct.pack_into("<I", data, 8, len(data) + 1)
        self.path.write_bytes(data)
        with self.assertRaisesRegex(ValueError, "control.glb: GLB header:.*length"):
            Glb(self.path)
