"""Read binary glTF (GLB) files with NumPy, without Blender.

Used by `python3 blender_tools.py glb compare` and the `python3 blender_tools.py glb import` checks, which must run where
`bpy` is not installed. Only what those checks need is supported: one
binary chunk, accessors, node hierarchy, skins and linear/step animation.
"""
import hashlib
import json
import struct

import numpy as np

_COMPONENT = {5120: np.int8, 5121: np.uint8, 5122: np.int16, 5123: np.uint16, 5125: np.uint32, 5126: np.float32}
_WIDTH = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4, "MAT2": 4, "MAT3": 9, "MAT4": 16}


class Glb:
    """A loaded GLB: `json` (the glTF document) and `bin` (the binary chunk)."""

    def __init__(self, path, expected_sha256=None):
        with open(path, "rb") as stream:
            data = stream.read()
        if expected_sha256 is not None and hashlib.sha256(data).hexdigest() != expected_sha256:
            raise ValueError(f"{path} SHA256 changed; use the exact kept GLB")
        if len(data) < 12 or data[:4] != b"glTF":
            raise ValueError(f"{path} is not a binary glTF file")
        self.path = str(path)
        self.json, self.bin = None, b""
        offset = 12
        while offset + 8 <= len(data):
            length, kind = struct.unpack_from("<II", data, offset)
            chunk = data[offset + 8:offset + 8 + length]
            if kind == 0x4E4F534A:
                self.json = json.loads(chunk)
            elif kind == 0x004E4942:
                self.bin = chunk
            offset += 8 + length
        if self.json is None:
            raise ValueError(f"{path} has no JSON chunk")
        self.nodes = self.json.get("nodes", [])
        self.parent = {}
        for i, node in enumerate(self.nodes):
            for child in node.get("children", []):
                self.parent[child] = i

    # ---------------------------------------------------------------- data

    def accessor(self, index):
        """Accessor `index` as a float64 array of shape (count, width)."""
        acc = self.json["accessors"][index]
        if "sparse" in acc:
            sparse = acc["sparse"]
            base = self._values({k: v for k, v in acc.items() if k != "sparse"})
            rows = self._values({**sparse["indices"], "type": "SCALAR", "count": sparse["count"]}).ravel().astype(np.int64)
            out = np.array(base)
            out[rows] = self._values({**sparse["values"], "count": sparse["count"], "type": acc["type"],
                                      "componentType": acc["componentType"], "normalized": acc.get("normalized", False)})
            return out
        return self._values(acc)

    def _values(self, acc):
        dtype = np.dtype(_COMPONENT[acc["componentType"]])
        width = _WIDTH[acc["type"]]
        count = acc["count"]
        if "bufferView" not in acc:
            return np.zeros((count, width))
        view = self.json["bufferViews"][acc["bufferView"]]
        start = view.get("byteOffset", 0) + acc.get("byteOffset", 0)
        item = dtype.itemsize * width
        stride = view.get("byteStride") or item
        if stride == item:
            arr = np.frombuffer(self.bin, dtype, count * width, start).reshape(count, width)
        else:
            raw = np.frombuffer(self.bin, np.uint8, (count - 1) * stride + item, start)
            rows = np.lib.stride_tricks.as_strided(raw, (count, item), (stride, 1))
            arr = rows.copy().view(dtype).reshape(count, width)
        arr = arr.astype(np.float64)
        if acc.get("normalized") and dtype.kind in "iu":
            arr = np.maximum(arr / np.iinfo(dtype).max, -1.0)
        return arr

    def name(self, node):
        return self.nodes[node].get("name", f"node{node}")

    # ---------------------------------------------------------------- skin

    def skin(self, index=0):
        """Joint names, {name: parent name or None}, {name: inverse bind matrix}."""
        skins = self.json.get("skins", [])
        if index >= len(skins):
            raise ValueError(f"{self.path} has no skin {index}")
        skin = skins[index]
        joints = skin["joints"]
        names = [self.name(j) for j in joints]
        joint_set = set(joints)
        parents = {}
        for j in joints:
            p = self.parent.get(j)
            parents[self.name(j)] = self.name(p) if p in joint_set else None
        if "inverseBindMatrices" in skin:
            ibm = self.accessor(skin["inverseBindMatrices"]).reshape(-1, 4, 4).transpose(0, 2, 1)
        else:
            ibm = np.repeat(np.eye(4)[None], len(joints), 0)
        return names, parents, dict(zip(names, ibm))

    def skinned_meshes(self):
        """[(node name, mesh index, skin index)] for every skinned mesh node."""
        return [(self.name(i), n["mesh"], n["skin"]) for i, n in enumerate(self.nodes) if "mesh" in n and "skin" in n]

    def primitive(self, mesh=0):
        """Attributes of a single-primitive mesh plus its triangle indices."""
        prims = self.json["meshes"][mesh]["primitives"]
        if len(prims) != 1:
            raise ValueError(f"mesh {mesh} has {len(prims)} primitives; expected one")
        p = prims[0]
        out = {k: self.accessor(v) for k, v in p["attributes"].items()}
        count = len(out["POSITION"])
        out["indices"] = (self.accessor(p["indices"]).ravel().astype(np.int64) if "indices" in p
                          else np.arange(count, dtype=np.int64))
        return out

    def shapes(self, mesh=0):
        """{name: how far each vertex moves} for a mesh's morph targets."""
        m = self.json["meshes"][mesh]
        targets = m["primitives"][0].get("targets", [])
        names = m.get("extras", {}).get("targetNames") or [f"target_{i}" for i in range(len(targets))]
        count = self.json["accessors"][m["primitives"][0]["attributes"]["POSITION"]]["count"]
        return {n: self.accessor(t["POSITION"]) if "POSITION" in t else np.zeros((count, 3)) for n, t in zip(names, targets)}

    # ---------------------------------------------------------------- motion

    def shape_channel(self, anim, mesh):
        """The key times and sampler of the clip's shape weights for a mesh, or None."""
        for c in anim["channels"]:
            node = c["target"].get("node")
            if c["target"]["path"] == "weights" and node is not None and self.nodes[node].get("mesh") == mesh:
                s = anim["samplers"][c["sampler"]]
                return self.accessor(s["input"]).ravel(), s
        return None

    def shape_weights(self, anim, mesh, times):
        """{shape name: how far on it is at each time}, played as the file says to.

        Where the clip leaves shapes alone they stand at the node's weights, else the mesh's.
        """
        names = list(self.shapes(mesh))
        found = self.shape_channel(anim, mesh)
        if found is None:
            node = next((n for n in self.nodes if n.get("mesh") == mesh), {})
            still = node.get("weights", self.json["meshes"][mesh].get("weights", [0.0] * len(names)))
            return {n: np.full(len(times), float(still[i])) for i, n in enumerate(names)}
        keys, s = found
        how = s.get("interpolation", "LINEAR")
        values = self.accessor(s["output"]).reshape(-1, len(names))
        on = np.array([_sample(keys, values, how, t, False) for t in times])
        return {n: on[:, i] for i, n in enumerate(names)}

    def animations(self):
        # Match the Blender importer's NLA track names, including collisions
        # between synthesized names and names explicitly supplied by the file.
        clips = {}
        for i, anim in enumerate(self.json.get("animations", [])):
            base = anim.get("name") or f"Anim_{i}"
            name = base
            suffix = 1
            while name in clips:
                name = f"{base}.{suffix:03d}"
                suffix += 1
            clips[name] = anim
        return clips

    def time_range(self, anim):
        times = [self.accessor(s["input"]) for s in anim["samplers"]]
        if not times:
            return 0.0, 0.0
        return min(float(t.min()) for t in times), max(float(t.max()) for t in times)

    def duration(self, anim):
        start, end = self.time_range(anim)
        return end - start

    def local_rest(self, node):
        n = self.nodes[node]
        if "matrix" in n:
            m = np.array(n["matrix"], float).reshape(4, 4).T
            return _decompose(m)
        return (np.array(n.get("translation", [0, 0, 0]), float), np.array(n.get("rotation", [0, 0, 0, 1]), float),
                np.array(n.get("scale", [1, 1, 1]), float))

    def channels(self, anim):
        """{node: {path: (times, values, interpolation)}} for one animation (cached)."""
        cache = anim.setdefault("_channels", None)
        if cache is None:
            cache = {}
            for c in anim["channels"]:
                target = c["target"]
                if "node" not in target or target["path"] not in ("translation", "rotation", "scale"):
                    continue
                s = anim["samplers"][c["sampler"]]
                cache.setdefault(target["node"], {})[target["path"]] = (
                    self.accessor(s["input"]).ravel(), self.accessor(s["output"]), s.get("interpolation", "LINEAR"))
            anim["_channels"] = cache
        return cache

    def world_pose(self, anim, t):
        """{node name: 4x4 world matrix} at time `t` of `anim` (rest pose where not animated)."""
        chans = self.channels(anim) if anim is not None else {}
        local = {}
        for i in range(len(self.nodes)):
            trs = list(self.local_rest(i))
            for k, path in enumerate(("translation", "rotation", "scale")):
                if path in chans.get(i, {}):
                    trs[k] = _sample(*chans[i][path], t, path == "rotation")
            local[i] = _compose(*trs)
        world = {}

        def resolve(i):
            if i not in world:
                p = self.parent.get(i)
                world[i] = local[i] if p is None else resolve(p) @ local[i]
            return world[i]

        return {self.name(i): resolve(i) for i in range(len(self.nodes))}

    def scene_extras(self):
        scenes = self.json.get("scenes", [])
        return scenes[self.json.get("scene", 0)].get("extras", {}) if scenes else {}


def _sample(times, values, interpolation, t, rotation):
    if interpolation == "CUBICSPLINE":
        # Each key is an in-tangent, a value and an out-tangent.
        into, values, out = values[0::3], values[1::3], values[2::3]
    if len(times) == 1 or t <= times[0]:
        v = values[0]
    elif t >= times[-1]:
        v = values[-1]
    else:
        i = int(np.searchsorted(times, t, side="right")) - 1
        if interpolation == "STEP":
            v = values[i]
        elif interpolation == "CUBICSPLINE":
            span = times[i + 1] - times[i]
            f = (t - times[i]) / span
            v = ((2 * f**3 - 3 * f**2 + 1) * values[i] + span * (f**3 - 2 * f**2 + f) * out[i]
                 + (3 * f**2 - 2 * f**3) * values[i + 1] + span * (f**3 - f**2) * into[i + 1])
        else:
            f = (t - times[i]) / (times[i + 1] - times[i])
            a, b = values[i], values[i + 1]
            if rotation and np.dot(a, b) < 0:
                b = -b
            v = a * (1 - f) + b * f
    if rotation:
        v = v / np.linalg.norm(v)
    return np.array(v, float)


def _quat_matrix(q):
    x, y, z, w = q
    return np.array([[1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w)],
                     [2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w)],
                     [2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y)]])


def _compose(t, r, s):
    m = np.eye(4)
    m[:3, :3] = _quat_matrix(r) * s
    m[:3, 3] = t
    return m


def _decompose(m):
    t = m[:3, 3].copy()
    s = np.linalg.norm(m[:3, :3], axis=0)
    r = m[:3, :3] / s
    w = np.sqrt(max(0.0, 1 + r[0, 0] + r[1, 1] + r[2, 2])) / 2
    if w > 1e-6:
        q = np.array([(r[2, 1] - r[1, 2]) / (4 * w), (r[0, 2] - r[2, 0]) / (4 * w), (r[1, 0] - r[0, 1]) / (4 * w), w])
    else:
        i = int(np.argmax(np.diag(r)))
        j, k = (i + 1) % 3, (i + 2) % 3
        q = np.zeros(4)
        q[i] = np.sqrt(max(0.0, 1 + r[i, i] - r[j, j] - r[k, k])) / 2
        q[j] = (r[j, i] + r[i, j]) / (4 * q[i])
        q[k] = (r[k, i] + r[i, k]) / (4 * q[i])
        q[3] = (r[k, j] - r[j, k]) / (4 * q[i])
    return t, q / np.linalg.norm(q), s


def edge_counts(indices):
    """{(a, b): number of triangles using the undirected edge}."""
    tri = np.asarray(indices, np.int64).reshape(-1, 3)
    edges = np.sort(np.concatenate([tri[:, [0, 1]], tri[:, [1, 2]], tri[:, [2, 0]]]), axis=1)
    uniq, counts = np.unique(edges, axis=0, return_counts=True)
    return uniq, counts
