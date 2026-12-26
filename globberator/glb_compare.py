"""Compare two skinned, animated GLBs by content, without Blender.

`compare` backs `python3 blender_tools.py glb import`: an imported GLB against a Blender re-export
(same mesh, weights, rig, clips and metadata), and `rig_check` the file against
another GLB of the same rig (same joints, binds and clips). Every check names what it
compared and the worst difference found, so a failure says where to look.
"""
import numpy as np

from .glb import Glb, edge_counts

# Tolerances for a re-export of the same asset. Exact checks have none.
TOLERANCE = {
    "position": 1e-6,       # metres
    "inverse_bind": 1e-5,
    "normal": 1e-3,
    "color": 1e-4,
    "weight": 1e-5,         # after dropping influences <= MIN_INFLUENCE, as the exporter does
    "duration": 1e-6,       # seconds
    "joint_motion": 1e-5,   # metres, world joint positions sampled through each clip
    "joint_basis": 1e-4,    # world rotation and scale matrix elements, dimensionless
}
# Blender before 5.0 stores custom normals compressed per face corner. The worst
# corner measured after a round trip was 0.0036 (about 0.2 degrees).
COMPRESSED_NORMAL = 5e-3
SAMPLES = 240
# Blender's glTF exporter (4.2 to 5.3) drops influences at or below this weight and
# renormalises the rest. The source is pruned the same way before weights are compared.
MIN_INFLUENCE = 1e-4


def _load(g):
    return g if isinstance(g, Glb) else Glb(g)


def _tol(report, key):
    return report.get("tolerance", {}).get(key, TOLERANCE[key])


def _check(report, name, ok, **detail):
    report["checks"][name] = dict(ok=bool(ok), **detail)
    if not ok:
        report["differences"].append(name)


def compare_rig(a, b, report, samples=SAMPLES, prefix=""):
    """Joints by name, parents, inverse binds, clip names, durations and sampled world joint transforms."""
    names_a, parents_a, ibm_a = a.skin()
    names_b, parents_b, ibm_b = b.skin()
    _check(report, prefix + "joints", set(names_a) == set(names_b),
           missing=sorted(set(names_a) - set(names_b)), extra=sorted(set(names_b) - set(names_a)))
    shared = [n for n in names_a if n in ibm_b]
    wrong_parent = [n for n in shared if parents_a[n] != parents_b[n]]
    _check(report, prefix + "joint_parents", not wrong_parent, mismatched=wrong_parent)
    worst = max((float(np.abs(ibm_a[n] - ibm_b[n]).max()) for n in shared), default=0.0)
    _check(report, prefix + "inverse_bind", worst <= _tol(report, "inverse_bind"), max_difference=worst)

    clips_a, clips_b = a.animations(), b.animations()
    _check(report, prefix + "clips", set(clips_a) == set(clips_b),
           missing=sorted(set(clips_a) - set(clips_b)), extra=sorted(set(clips_b) - set(clips_a)))
    durations, motion, bases = {}, {}, {}
    for clip in sorted(set(clips_a) & set(clips_b)):
        start_a, end_a = a.time_range(clips_a[clip])
        start_b, end_b = b.time_range(clips_b[clip])
        da, db = end_a - start_a, end_b - start_b
        durations[clip] = [round(da, 6), round(db, 6)]
        worst, worst_basis = 0.0, 0.0
        for t in np.linspace(0.0, max(da, db), samples):
            wa, wb = a.world_pose(clips_a[clip], start_a + t), b.world_pose(clips_b[clip], start_b + t)
            for n in shared:
                delta = np.abs(wa[n][:3, :4] - wb[n][:3, :4])
                worst = max(worst, float(delta[:, 3].max()))
                worst_basis = max(worst_basis, float(delta[:, :3].max()))
        motion[clip] = worst
        bases[clip] = worst_basis
    bad = [c for c, (da, db) in durations.items() if abs(da - db) > _tol(report, "duration")]
    _check(report, prefix + "clip_durations", not bad, durations=durations, mismatched=bad)
    bad = [c for c, e in motion.items() if e > _tol(report, "joint_motion")]
    _check(report, prefix + "joint_motion", not bad, max_difference_m=motion, mismatched=bad)
    bad = [c for c, e in bases.items() if e > _tol(report, "joint_basis")]
    _check(report, prefix + "joint_basis", not bad, max_difference=bases, mismatched=bad)
    # Nodes above the root joint (Blender adds the armature object) must not move the rig.
    roots = [n for n in names_b if parents_b[n] is None]
    rest = b.world_pose(None, 0.0)
    worst = 0.0
    for name in roots:
        node = next(i for i in range(len(b.nodes)) if b.name(i) == name)
        p = b.parent.get(node)
        if p is not None:
            worst = max(worst, float(np.abs(rest[b.name(p)] - np.eye(4)).max()))
    _check(report, prefix + "root_ancestors_identity", worst <= 1e-6, max_difference=worst)
    return shared


def compare_regions(a, b, ma, mb, source_of, report):
    """Compare named source regions through the same vertex map as skin weights.

    Only Globberator's region contract is checked; arbitrary GLBs may have
    unrelated custom attributes. The numeric IDs are local to the region table.
    """
    source_meta = a.scene_extras().get("globberator")
    if "_REGION" not in ma or not isinstance(source_meta, dict) or "regions" not in source_meta:
        return

    def labels(g, mesh):
        meta = g.scene_extras().get("globberator")
        names = meta.get("regions") if isinstance(meta, dict) else None
        if (not isinstance(names, list) or not names
                or not all(isinstance(n, str) and n for n in names)
                or len(set(names)) != len(names)):
            raise ValueError("missing or invalid scene region names")
        rows = mesh.get("_REGION")
        if rows is None:
            raise ValueError("missing _REGION vertex attribute")
        if rows.shape != (len(mesh["POSITION"]), 1):
            raise ValueError("_REGION must be one scalar per vertex")
        ids = rows[:, 0]
        if (not np.isfinite(ids).all() or (ids < 0).any()
                or (ids >= len(names)).any() or (ids != np.floor(ids)).any()):
            raise ValueError("_REGION contains invalid region indices")
        return np.asarray(names, dtype=object)[ids.astype(np.int64)]

    try:
        expected = labels(a, ma)
        actual = labels(b, mb)
    except ValueError as exc:
        _check(report, "regions", False, reason=str(exc))
        return
    mismatch = np.flatnonzero(expected[source_of] != actual)
    _check(report, "regions", not len(mismatch), vertices_changed=int(len(mismatch)),
           examples=[dict(vertex=int(i), expected=expected[source_of[i]], actual=actual[i])
                     for i in mismatch[:20]])


def compare_mesh(a, b, report, allow_splits=True):
    """The one skinned mesh of each file: vertices, triangles, normals, colours and weights."""
    ma_list, mb_list = a.skinned_meshes(), b.skinned_meshes()
    if len(ma_list) != 1 or len(mb_list) != 1:
        _check(report, "single_skinned_mesh", False, source=len(ma_list), result=len(mb_list))
        return
    ma, mb = a.primitive(ma_list[0][1]), b.primitive(mb_list[0][1])
    pa, pb = ma["POSITION"], mb["POSITION"]
    _check(report, "triangles", len(ma["indices"]) == len(mb["indices"]),
           source=len(ma["indices"]) // 3, result=len(mb["indices"]) // 3)

    if len(pa) == len(pb) and np.abs(pa - pb).max() <= _tol(report, "position"):
        source_of = np.arange(len(pb))      # same order: compare index for index
        dist = np.abs(pa - pb).max(axis=1)
    else:
        if len(np.unique(pa.round(9), axis=0)) != len(pa):
            _check(report, "vertex_match", False, reason="source has coincident vertices and the order changed; vertex identity is ambiguous. Use the dense editable handoff where possible; no correspondence was guessed.")
            return
        dist, source_of = _match(pa, pb)
    worst = float(dist.max()) if len(dist) else 0.0
    covered = np.zeros(len(pa), bool)
    covered[source_of] = True
    _check(report, "positions", worst <= _tol(report, "position") and covered.all(),
           max_difference=worst, unmatched_source_vertices=int((~covered).sum()))

    edges, counts = edge_counts(ma["indices"])
    nonmanifold = set(edges[counts > 2].ravel().tolist())
    uses = np.bincount(source_of, minlength=len(pa))
    split = set(np.nonzero(uses > 1)[0].tolist())
    unexpected = sorted(split - nonmanifold) if allow_splits else sorted(split)
    _check(report, "vertex_splits", not unexpected, source_vertices=len(pa), result_vertices=len(pb),
           split=len(split), nonmanifold_source_edges=int((counts > 2).sum()), unexpected=unexpected[:20])

    def canon(tri):
        tri = tri.reshape(-1, 3)
        k = np.argmin(tri, axis=1)
        rolled = np.stack([np.roll(t, -s) for t, s in zip(tri, k)]) if len(tri) else tri
        return set(map(tuple, rolled.tolist()))
    _check(report, "triangle_set", canon(ma["indices"]) == canon(source_of[mb["indices"]]))

    for key, tol in (("NORMAL", "normal"), ("COLOR_0", "color")):
        if key not in ma:
            continue
        if key not in mb:
            _check(report, key.lower(), False, reason="missing in result")
            continue
        width = min(ma[key].shape[1], mb[key].shape[1], 3)
        diff = float(np.abs(ma[key][source_of, :width] - mb[key][:, :width]).max())
        _check(report, key.lower(), diff <= _tol(report, tol), max_difference=diff)

    compare_regions(a, b, ma, mb, source_of, report)

    sa, sb = a.shapes(ma_list[0][1]), b.shapes(mb_list[0][1])
    if sa or sb:
        shared = [n for n in sa if n in sb]
        moved = {n: float(np.abs(sa[n][source_of] - sb[n]).max()) for n in shared}
        _check(report, "shapes", set(sa) == set(sb) and all(d <= _tol(report, "position") for d in moved.values()),
               missing=sorted(set(sa) - set(sb)), extra=sorted(set(sb) - set(sa)), max_difference=moved)
        clips_a, clips_b, played = a.animations(), b.animations(), {}
        for clip in sorted(set(clips_a) & set(clips_b)):
            (start_a, end_a), (start_b, end_b) = a.time_range(clips_a[clip]), b.time_range(clips_b[clip])
            t = np.linspace(0.0, max(end_a - start_a, end_b - start_b), SAMPLES)
            # A step or a curve can differ only between two samples: look at each key and either side of it.
            for g, clips, mesh, start in ((a, clips_a, ma_list[0][1], start_a), (b, clips_b, mb_list[0][1], start_b)):
                keyed = g.shape_channel(clips[clip], mesh)
                if keyed is not None:
                    k = keyed[0] - start
                    t = np.concatenate([t, k, 0.5 * (k[1:] + k[:-1])])
            wa = a.shape_weights(clips_a[clip], ma_list[0][1], start_a + t)
            wb = b.shape_weights(clips_b[clip], mb_list[0][1], start_b + t)
            played[clip] = max((float(np.abs(wa[n] - wb[n]).max()) for n in shared), default=0.0)
        bad = [c for c, d in played.items() if d > 1e-4]
        _check(report, "shape_motion", not bad, max_difference=played, mismatched=bad)

    names_a, _, _ = a.skin(ma_list[0][2])
    names_b, _, _ = b.skin(mb_list[0][2])
    column = {n: i for i, n in enumerate(names_a)}

    def weights(m, names, rows):
        out = np.zeros((len(m["POSITION"]), len(names_a)))
        for layer in range(10):
            j, w = m.get(f"JOINTS_{layer}"), m.get(f"WEIGHTS_{layer}")
            if j is None:
                break
            for c in range(j.shape[1]):
                cols = np.array([column.get(names[int(x)], -1) for x in j[:, c]])
                ok = cols >= 0
                np.add.at(out, (np.nonzero(ok)[0], cols[ok]), w[ok, c])
        return out[rows]
    if set(names_a) <= set(names_b):
        wa = _prune(weights(ma, names_a, source_of))
        wb = _prune(weights(mb, names_b, np.arange(len(pb))))
        diff = np.abs(wa - wb).max(axis=1)
        changed = int((diff > _tol(report, "weight")).sum())
        _check(report, "weights", changed == 0, max_difference=float(diff.max()) if len(diff) else 0.0,
               vertices_changed=changed)


def _prune(w):
    w[w <= MIN_INFLUENCE] = 0.0
    return w / np.maximum(w.sum(axis=1, keepdims=True), 1e-12)


def _match(source, result, cell=1e-5):
    """Nearest source vertex for each result vertex, searching the neighbouring grid cells."""
    keys = np.floor(source / cell).astype(np.int64)
    table = {}
    for i, k in enumerate(map(tuple, keys)):
        table.setdefault(k, []).append(i)
    offsets = [(x, y, z) for x in (-1, 0, 1) for y in (-1, 0, 1) for z in (-1, 0, 1)]
    dist = np.full(len(result), np.inf)
    index = np.zeros(len(result), np.int64)
    for j, (p, k) in enumerate(zip(result, map(tuple, np.floor(result / cell).astype(np.int64)))):
        for dx, dy, dz in offsets:
            for i in table.get((k[0] + dx, k[1] + dy, k[2] + dz), ()):
                d = float(np.abs(source[i] - p).max())
                if d < dist[j]:
                    dist[j], index[j] = d, i
    return dist, index


def compare_extras(a, b, report):
    sa, sb = a.scene_extras().get("globberator"), b.scene_extras().get("globberator")
    _check(report, "scene_extras", sa == sb, present=[sa is not None, sb is not None])
    clips_a, clips_b = a.animations(), b.animations()
    bad = [c for c in clips_a if c in clips_b and
           clips_a[c].get("extras", {}).get("globberator") != clips_b[c].get("extras", {}).get("globberator")]
    _check(report, "clip_extras", not bad, mismatched=bad)
    # Identical event timestamps no longer match the motion if only the
    # animation keys move. Untagged clips still compare in elapsed time.
    shifted = []
    for name in sorted(clips_a.keys() & clips_b.keys()):
        metadata = clips_a[name].get("extras", {}).get("globberator")
        if isinstance(metadata, dict) and metadata.get("events"):
            delta = a.time_range(clips_a[name])[0] - b.time_range(clips_b[name])[0]
            if abs(delta) > _tol(report, "duration"):
                shifted.append(name)
    _check(report, "event_timeline", not shifted, mismatched=shifted)


def compare(source, result, allow_splits=True, samples=SAMPLES, tolerance=None):
    """Full content comparison of a source GLB and a re-export. `differences` lists failed checks.

    allow_splits permits extra result vertices only where the source has edges
    shared by more than two triangles. `tolerance` overrides entries of TOLERANCE.
    """
    a, b = _load(source), _load(result)
    report = {"source": a.path, "result": b.path, "checks": {}, "differences": [],
              "allow_splits": allow_splits, "tolerance": dict(TOLERANCE, **(tolerance or {}))}
    compare_rig(a, b, report, samples)
    compare_mesh(a, b, report, allow_splits)
    compare_extras(a, b, report)
    report["ok"] = not report["differences"]
    return report


def rig_check(reference, source, samples=60):
    """`source` against another GLB of the same rig: same joints, binds, clips and motion."""
    a, b = _load(reference), _load(source)
    report = {"reference": a.path, "source": b.path, "checks": {}, "differences": []}
    compare_rig(a, b, report, samples)
    if len(b.skinned_meshes()) != 1:
        _check(report, "single_skinned_mesh", False, meshes=len(b.skinned_meshes()))
    report["ok"] = not report["differences"]
    return report
