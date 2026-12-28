"""Read binary glTF (GLB) files with NumPy, without Blender.

Used by `python3 blender_tools.py glb compare` and the `python3 blender_tools.py glb import` checks, which must run where
`bpy` is not installed. Only what those checks need is supported: one
binary chunk, accessors, node hierarchy, skins and linear/step animation.
"""
import hashlib
import json
import sys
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
        self.path = str(path)
        if len(data) < 12 or data[:4] != b"glTF":
            self._bad("GLB header", "not a binary glTF file")
        version, size = struct.unpack_from("<II", data, 4)
        if version != 2 or size != len(data):
            self._bad("GLB header", "expected version 2 and the exact file length")
        self.json, self.bin = None, b""
        offset = 12
        seen_bin = False
        while offset < size:
            loc = f"chunk at byte {offset}"
            if size - offset < 8:
                if seen_bin:
                    break  # Some exporters leave a few bytes after a complete BIN.
                self._bad(loc, "incomplete chunk header")
            length, kind = struct.unpack_from("<I4s", data, offset)
            start = offset + 8
            offset = start + length
            if offset > size:
                self._bad(loc, "chunk extends past end of file")
            if self.json is None:
                if kind != b"JSON":
                    self._bad(loc, "first chunk must be JSON")
                try:
                    self.json = json.loads(data[start:offset])
                except (ValueError, RecursionError) as exc:
                    self._bad(loc, f"invalid JSON: {exc}")
                self._dict(self.json, loc)
            elif kind == b"BIN\0" and not seen_bin:
                seen_bin = True
                self.bin = data[start:offset]
            elif kind in (b"JSON", b"BIN\0"):
                self._bad(loc, "duplicate JSON or binary chunk")
            # Unknown chunk types have no meaning to this reader.
        if self.json is None:
            self._bad("GLB", "missing JSON chunk")
        self.nodes = self._list(self.json.get("nodes", []), "nodes")
        self.parent = {}
        for i, node in enumerate(self.nodes):
            loc = f"nodes[{i}]"
            self._dict(node, loc)
            children = node.get("children")
            if children is None:
                continue
            for j, child in enumerate(self._list(children, loc + ".children")):
                where = f"{loc}.children[{j}]"
                self._at(self.nodes, child, where)
                if child in self.parent:
                    self._bad(where, f"node {child} has more than one parent reference")
                self.parent[child] = i
        self._order = [i for i in range(len(self.nodes)) if i not in self.parent]
        for i in self._order:
            children = self.nodes[i].get("children")
            if children is not None:
                self._order.extend(children)
        if len(self._order) != len(self.nodes):
            self._bad("nodes", "cycle in node hierarchy")
        self._rest = {}
        self._channel_cache = {}
        self._clip_locs = {}

    def _bad(self, loc, reason):
        raise ValueError(f"{self.path}: {loc}: {reason}")

    def _dict(self, obj, loc):
        if not isinstance(obj, dict):
            self._bad(loc, "expected an object")
        return obj

    def _list(self, obj, loc):
        if not isinstance(obj, list):
            self._bad(loc, "expected a list")
        return obj

    def _uint(self, v, loc):
        if type(v) is not int or v < 0:
            self._bad(loc, "expected a nonnegative integer")
        return v

    def _at(self, items, i, loc):
        self._list(items, loc)
        if self._uint(i, loc) >= len(items):
            self._bad(loc, f"index {i} is outside the list of {len(items)} entries")
        return items[i]

    def _entry(self, table, i, loc=None):
        loc = loc or f"{table}[{i}]"
        return self._dict(self._at(self.json.get(table), i, loc), loc)

    # ---------------------------------------------------------------- data

    def accessor(self, index):
        """Accessor `index` as a float64 array of shape (count, width)."""
        loc = f"accessors[{index}]"
        acc = self._entry("accessors", index)
        kind = acc.get("type")
        ct = self._uint(acc.get("componentType"), loc + ".componentType")
        if not isinstance(kind, str) or kind not in _WIDTH or ct not in _COMPONENT:
            self._bad(loc, "unsupported accessor shape or component type")
        width = _WIDTH[kind]
        dtype = np.dtype(_COMPONENT[ct]).newbyteorder("<")
        if kind in ("MAT2", "MAT3") and int(kind[-1]) * dtype.itemsize % 4:
            self._bad(loc, "padded matrix columns are not supported")
        count = self._uint(acc.get("count"), loc + ".count")
        normalized = acc.get("normalized", False)
        if not isinstance(normalized, bool):
            self._bad(loc + ".normalized", "expected a boolean")
        if "bufferView" in acc:
            base = self._values(acc, dtype, count, width, loc)
        else:
            # Match the native reader's bound on elements with no backing bytes.
            if count * width > 1 << 27:
                self._bad(loc, "implicit zero array is too large")
            base = None
        if "sparse" in acc:
            loc += ".sparse"
            sparse = self._dict(acc["sparse"], loc)
            n = self._uint(sparse.get("count"), loc + ".count")
            if n > count:
                self._bad(loc + ".count", "exceeds the accessor count")
            ind = self._dict(sparse.get("indices"), loc + ".indices")
            ict = self._uint(ind.get("componentType"), loc + ".indices.componentType")
            if ict not in (5121, 5123, 5125):
                self._bad(loc + ".indices.componentType", "expected an unsigned integer type")
            rows = self._values(ind, np.dtype(_COMPONENT[ict]).newbyteorder("<"), n, 1,
                                loc + ".indices").ravel()
            if n and (np.any(rows >= count) or np.any(rows[1:] <= rows[:-1])):
                self._bad(loc + ".indices", "rows must be in range and strictly increasing")
            vals = self._values(self._dict(sparse.get("values"), loc + ".values"), dtype, n, width, loc + ".values")
        out = np.zeros((count, width)) if base is None else base.astype(np.float64)
        if "sparse" in acc:
            out[rows] = vals
        if normalized and dtype.kind in "iu":
            np.maximum(out / np.iinfo(dtype).max, -1.0, out=out)
        return out

    def _values(self, descriptor, dtype, count, width, loc):
        vi = descriptor.get("bufferView")
        view = self._entry("bufferViews", vi, loc + ".bufferView")
        where = f"bufferViews[{vi}]"
        if self._uint(view.get("buffer", 0), where + ".buffer") != 0:
            self._bad(where + ".buffer", "only embedded buffer 0 is supported")
        buf = self._entry("buffers", 0)
        if "uri" in buf:
            self._bad("buffers[0].uri", "external buffers are not supported")
        # Accessor storage is bounded by actual BIN bytes. As in the native
        # reader, inaccurate buffer/view lengths alone need not invalidate data.
        start = self._uint(view.get("byteOffset", 0), where + ".byteOffset")
        offset = self._uint(descriptor.get("byteOffset", 0), loc + ".byteOffset")
        item = dtype.itemsize * width
        stride = self._uint(view.get("byteStride", item), where + ".byteStride")
        if stride < item or stride > np.iinfo(np.intp).max:
            self._bad(where + ".byteStride", "stride cannot hold the element or fit a native index")
        end = offset + ((count - 1) * stride + item if count else 0)
        if start + end > len(self.bin):
            self._bad(loc, f"element range exceeds embedded binary data for {where}")
        # The constructor also enforces bounds: it sees only the verified span.
        return np.ndarray((count, width), dtype, buffer=memoryview(self.bin)[start:start + end],
                          offset=offset, strides=(stride, dtype.itemsize))

    def name(self, node):
        n = self._at(self.nodes, node, "nodes")
        name = n.get("name")
        if name is None:
            return f"node{node}"
        if not isinstance(name, str):
            self._bad(f"nodes[{node}].name", "expected a string")
        return name

    # ---------------------------------------------------------------- skin

    def skin(self, index=0):
        """Joint names, {name: parent name or None}, {name: inverse bind matrix}."""
        loc = f"skins[{index}]"
        skin = self._entry("skins", index)
        joints = self._list(skin.get("joints"), loc + ".joints")
        for k, joint in enumerate(joints):
            self._at(self.nodes, joint, f"{loc}.joints[{k}]")
        names = [self.name(j) for j in joints]
        joint_set = set(joints)
        parents = {}
        for j in joints:
            p = self.parent.get(j)
            parents[self.name(j)] = self.name(p) if p in joint_set else None
        if "inverseBindMatrices" in skin:
            values = self._array(skin["inverseBindMatrices"], loc + ".inverseBindMatrices", 16)
            if len(values) < len(joints):
                self._bad(loc + ".inverseBindMatrices", "fewer matrices than joints")
            ibm = values[:len(joints)].reshape(-1, 4, 4).transpose(0, 2, 1)
        else:
            ibm = np.repeat(np.eye(4)[None], len(joints), 0)
        return names, parents, dict(zip(names, ibm))

    def skinned_meshes(self):
        """[(node name, mesh index, skin index)] for every skinned mesh node."""
        result = []
        for i, node in enumerate(self.nodes):
            if "skin" in node and "mesh" in node:
                self._entry("skins", node["skin"], f"nodes[{i}].skin")
                self._entry("meshes", node["mesh"], f"nodes[{i}].mesh")
                result.append((self.name(i), node["mesh"], node["skin"]))
        return result

    def _array(self, ref, loc, width=None, count=None):
        desc = self._entry("accessors", ref, loc)
        kind = desc.get("type")
        if width is not None and (not isinstance(kind, str) or _WIDTH.get(kind) != width):
            self._bad(loc, f"expected {width} components per element")
        if count is not None and desc.get("count") != count:
            self._bad(loc, f"expected {count} elements")
        return self.accessor(ref)

    def _prim(self, mesh, single):
        loc = f"meshes[{mesh}].primitives"
        m = self._entry("meshes", mesh)
        prims = self._list(m.get("primitives"), loc)
        if single and len(prims) != 1:
            self._bad(loc, f"found {len(prims)} primitives; expected one")
        prim = self._dict(self._at(prims, 0, loc), loc + "[0]")
        return m, prim, loc + "[0]"

    def primitive(self, mesh=0):
        """Attributes of a single-primitive mesh plus its triangle indices."""
        _, p, loc = self._prim(mesh, True)
        attrs = self._dict(p.get("attributes"), loc + ".attributes")
        where = loc + ".attributes."
        pos = self._array(attrs.get("POSITION"), where + "POSITION", 3)
        count = len(pos)
        out = {"POSITION": pos}
        for k, ref in attrs.items():
            if k == "POSITION":
                continue
            width = 4 if k.startswith(("JOINTS_", "WEIGHTS_")) else 3 if k == "NORMAL" else None
            out[k] = self._array(ref, where + k, width, count)
        if "indices" in p:
            ix = self._array(p["indices"], loc + ".indices", 1).ravel()
            if np.any(~np.isfinite(ix)) or np.any(ix < 0) or np.any(ix >= count) or np.any(ix != np.floor(ix)):
                self._bad(loc + ".indices", "expected vertex indices within POSITION")
            out["indices"] = ix.astype(np.int64)
        else:
            out["indices"] = np.arange(count, dtype=np.int64)
        if len(out["indices"]) % 3:
            self._bad(loc + ".indices", "expected complete triangles")
        # The comparator resolves influences by indexing the associated skin.
        for _, mi, si in self.skinned_meshes():
            if mi != mesh:
                continue
            joints = self._list(self._entry("skins", si).get("joints"), f"skins[{si}].joints")
            for k, values in out.items():
                if k.startswith("JOINTS_"):
                    weights = out.get("WEIGHTS_" + k[7:])
                    if weights is None:
                        self._bad(where + k, "missing paired weights")
                    invalid = (~np.isfinite(values) | (values < 0) | (values >= len(joints))
                               | (values != np.floor(values)))
                    if np.any(invalid & (weights != 0)) or (len(joints) == 0 and np.any(invalid)):
                        self._bad(where + k, f"expected joint indices within skins[{si}].joints")
                    # The comparator indexes the joint name even for zero-weight
                    # slots. Canonicalize just invalid unused slots in this view;
                    # accessor() still exposes the source data unchanged.
                    values[invalid] = 0
        return out

    def shapes(self, mesh=0):
        """{name: how far each vertex moves} for a mesh's morph targets."""
        m, p, loc = self._prim(mesh, False)
        targets = self._list(p.get("targets", []), loc + ".targets")
        if not targets:
            return {}
        extras = m.get("extras")
        names = extras.get("targetNames") if isinstance(extras, dict) else None
        names = names or [f"target_{i}" for i in range(len(targets))]
        if not isinstance(names, list) or len(names) != len(targets) or not all(isinstance(n, str) for n in names):
            self._bad(f"meshes[{mesh}].extras.targetNames", "expected one name per shape")
        attrs = self._dict(p.get("attributes"), loc + ".attributes")
        pos = self._entry("accessors", attrs.get("POSITION"), loc + ".attributes.POSITION")
        count = self._uint(pos.get("count"), loc + ".attributes.POSITION.count")
        if count * 3 > 1 << 27 and any(isinstance(t, dict) and "POSITION" not in t for t in targets):
            self._bad(loc + ".targets", "implicit zero array is too large")
        result = {}
        for k, (name, target) in enumerate(zip(names, targets)):
            where = f"{loc}.targets[{k}]"
            self._dict(target, where)
            result[name] = (self._array(target["POSITION"], where + ".POSITION", 3, count)
                            if "POSITION" in target else np.zeros((count, 3)))
        return result

    def _clip_loc(self, anim):
        return self._clip_locs.get(id(anim), "animation")

    def _targets(self, anim):
        loc = self._clip_loc(anim)
        channels = self._list(self._dict(anim, loc).get("channels"), loc + ".channels")
        for k, c in enumerate(channels):
            where = f"{loc}.channels[{k}]"
            t = self._dict(self._dict(c, where).get("target"), where + ".target")
            yield c, t, where

    def _sampler(self, anim, c, loc):
        idx = c.get("sampler")
        samplers = self._list(anim.get("samplers"), self._clip_loc(anim) + ".samplers")
        s = self._at(samplers, idx, loc + ".sampler")
        where = f"{self._clip_loc(anim)}.samplers[{idx}]"
        return self._dict(s, where), where

    def _times(self, sampler, where):
        keys = self._array(sampler.get("input"), where + ".input", 1).ravel()
        if not len(keys) or not np.all(np.isfinite(keys)) or np.any(keys[1:] < keys[:-1]):
            self._bad(where + ".input", "expected nonempty nondecreasing finite key times")
        return keys

    def shape_channel(self, anim, mesh):
        """The key times and sampler of the clip's shape weights for a mesh, or None."""
        for c, target, loc in self._targets(anim):
            node = target.get("node")
            if target.get("path") == "weights" and node is not None:
                if self._at(self.nodes, node, loc + ".target.node").get("mesh") == mesh:
                    s, where = self._sampler(anim, c, loc)
                    return self._times(s, where), s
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
            self._vector(still, len(names), f"mesh {mesh} rest weights")
            return {n: np.full(len(times), float(still[i])) for i, n in enumerate(names)}
        keys, s = found
        how = s.get("interpolation", "LINEAR")
        where = self._clip_loc(anim) + " weights sampler"
        self._interpolation(how, where)
        if not names:
            self._bad(where, "weight channel has no shape targets")
        stride = len(names) * (3 if how == "CUBICSPLINE" else 1)
        values = self._array(s.get("output"), where + ".output", 1, len(keys) * stride).reshape(-1, len(names))
        on = np.array([_sample(keys, values, how, t, False) for t in times])
        return {n: on[:, i] for i, n in enumerate(names)}

    def animations(self):
        # Match the Blender importer's NLA track names, including collisions
        # between synthesized names and names explicitly supplied by the file.
        clips = {}
        for i, anim in enumerate(self._list(self.json.get("animations", []), "animations")):
            loc = f"animations[{i}]"
            self._dict(anim, loc)
            self._clip_locs[id(anim)] = loc
            base = anim.get("name") or f"Anim_{i}"
            if not isinstance(base, str):
                self._bad(loc + ".name", "expected a string")
            name = base
            suffix = 1
            while name in clips:
                name = f"{base}.{suffix:03d}"
                suffix += 1
            clips[name] = anim
        return clips

    def time_range(self, anim):
        where = self._clip_loc(anim) + ".samplers"
        times = []
        for k, s in enumerate(self._list(anim.get("samplers"), where)):
            loc = f"{where}[{k}]"
            times.append(self._times(self._dict(s, loc), loc))
        if not times:
            return 0.0, 0.0
        return min(float(t.min()) for t in times), max(float(t.max()) for t in times)

    def duration(self, anim):
        start, end = self.time_range(anim)
        return end - start

    def _vector(self, v, n, loc):
        if (not isinstance(v, list) or len(v) != n
                or any(type(x) not in (int, float) or not (-sys.float_info.max <= x <= sys.float_info.max) for x in v)):
            self._bad(loc, f"expected {n} finite numbers")

    def _interpolation(self, how, loc):
        if how not in ("CUBICSPLINE", "LINEAR", "STEP"):
            self._bad(loc + ".interpolation", "unsupported interpolation")

    def local_rest(self, node):
        n = self._at(self.nodes, node, "nodes")
        if node in self._rest:
            return tuple(x.copy() for x in self._rest[node])
        if "matrix" in n:
            self._vector(n["matrix"], 16, f"nodes[{node}].matrix")
            m = np.array(n["matrix"], float).reshape(4, 4).T
            result = _decompose(m)
        else:
            result = []
            for key, default in (("translation", [0, 0, 0]), ("rotation", [0, 0, 0, 1]), ("scale", [1, 1, 1])):
                if key in n:
                    self._vector(n[key], len(default), f"nodes[{node}].{key}")
                result.append(np.array(n.get(key, default), float))
        self._rest[node] = result
        return tuple(x.copy() for x in result)

    def channels(self, anim):
        """{node: {path: (times, values, interpolation)}} for one animation (cached)."""
        prior = self._channel_cache.get(id(anim))
        if prior is not None and prior[0] is anim:
            return prior[1]
        cache = {}
        for c, target, loc in self._targets(anim):
            path = target.get("path")
            if "node" not in target or path not in ("translation", "rotation", "scale"):
                continue
            node = target["node"]
            self._at(self.nodes, node, loc + ".target.node")
            s, where = self._sampler(anim, c, loc)
            keys = self._times(s, where)
            how = s.get("interpolation", "LINEAR")
            self._interpolation(how, where)
            values = self._array(s.get("output"), where + ".output", 4 if path == "rotation" else 3,
                                 len(keys) * (3 if how == "CUBICSPLINE" else 1))
            cache.setdefault(node, {})[path] = (keys, values, how)
        self._channel_cache[id(anim)] = (anim, cache)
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

        for i in self._order:
            p = self.parent.get(i)
            world[i] = local[i] if p is None else world[p] @ local[i]
        return {self.name(i): world[i] for i in range(len(self.nodes))}

    def scene_extras(self):
        scenes = self._list(self.json.get("scenes", []), "scenes")
        if not scenes:
            return {}
        scene = self._entry("scenes", self.json.get("scene", 0), "scene")
        return scene.get("extras", {})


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
