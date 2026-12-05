"""Coded checks that gate `pf review --accept`.

Checks run on the built `final` scene when `pf review` renders it:

- warnings: build and normalization warnings, each failing unless allowed with a reason.
- tip_fits: fitted tip proportions outside the part's ranges, allowed the same way.
- seating: every mesh island touches the body (within the seating tolerance) or is enclosed by it.
- proportions: span ratios measured from bone or silhouette anchors in the reference view, compared
  with the same spans in the reference image. Without a reference they are unmeasured, not failed.

The checks file (`pf review --checks FILE`) holds the reference, allowances and tolerance overrides.
Every allowance and override needs a non-empty "reason".
"""
import hashlib
import json
import os

import numpy as np

DEFAULTS = {"proportion": .05, "seating": .005}   # relative ratio error; fraction of body length
SILHOUETTE = ("left", "right", "top", "bottom")


def load_spec(path):
    """Read and validate a checks file. Returns (spec, sha256), or ({}, None) without a path."""
    if not path:
        return {}, None
    data = open(path, "rb").read()
    spec = json.loads(data)
    if not isinstance(spec, dict):
        raise ValueError(f"{path}: expected a JSON object")
    unknown = set(spec) - {"reference", "allow", "tolerances"}
    if unknown:
        raise ValueError(f"{path}: unknown keys {sorted(unknown)}")
    for item in spec.get("allow", []):
        if not str(item.get("reason") or "").strip() or not ({"warning", "detached"} & set(item)):
            raise ValueError(f"{path}: each allow entry needs \"warning\" or \"detached\" and a \"reason\"")
    for key, item in spec.get("tolerances", {}).items():
        if key not in DEFAULTS or not isinstance(item, dict) or not str(item.get("reason") or "").strip():
            raise ValueError(f"{path}: tolerance {key!r} must be one of {sorted(DEFAULTS)} "
                             "with \"value\" and \"reason\"")
        float(item["value"])
    reference = spec.get("reference")
    if reference:
        missing = {"view", "points", "anchors", "spans", "base"} - set(reference)
        if missing:
            raise ValueError(f"{path}: reference needs {sorted(missing)}")
        names = {span["name"] for span in reference["spans"]}
        if reference["base"] not in names:
            raise ValueError(f"{path}: reference base {reference['base']!r} is not a span name")
        for span in reference["spans"]:
            for end in (span["from"], span["to"]):
                if end not in reference["points"] or end not in reference["anchors"]:
                    raise ValueError(f"{path}: span {span['name']!r} end {end!r} needs a point and an anchor")
            if span.get("axis") not in (None, "x", "y"):
                raise ValueError(f"{path}: span {span['name']!r} axis must be \"x\", \"y\" or omitted")
    return spec, hashlib.sha256(data).hexdigest()


def tolerance(spec, key):
    return float(spec.get("tolerances", {}).get(key, {}).get("value", DEFAULTS[key]))


def _allowed(spec, kind, text):
    return next((item["reason"] for item in spec.get("allow", []) if kind in item and item[kind] in text), None)


def warning_findings(report, spec):
    """Build warnings and tip-fit warnings, each with the allowance reason or None."""
    found = {"warnings": [], "tip_fits": []}
    for text in report.get("warnings", []):
        found["warnings"].append({"warning": text, "allowed": _allowed(spec, "warning", text)})
    for limb, fit in sorted(report.get("tip_fits", {}).items()):
        for text in fit.get("warnings", []):
            text = f"{limb}: {text}"
            found["tip_fits"].append({"warning": text, "allowed": _allowed(spec, "warning", text)})
    return found


# Seating

def _islands(objects):
    """Connected surface islands of the evaluated meshes, in world space."""
    import bpy
    from scipy.sparse import coo_matrix
    from scipy.sparse.csgraph import connected_components

    depsgraph = bpy.context.evaluated_depsgraph_get()
    islands = []
    for ob in objects:
        if ob is None or ob.type != "MESH":
            continue
        evaluated = ob.evaluated_get(depsgraph)
        mesh = evaluated.to_mesh()
        world = evaluated.matrix_world
        points = np.array([tuple(world @ v.co) for v in mesh.vertices], dtype=float)
        polygons = [tuple(p.vertices) for p in mesh.polygons]
        names = [g.name for g in ob.vertex_groups]
        heaviest = {v.index: names[max(v.groups, key=lambda g: g.weight).group]
                    for v in mesh.vertices if v.groups and max(v.groups, key=lambda g: g.weight).group < len(names)}
        evaluated.to_mesh_clear()
        if not polygons:
            continue
        edges = np.array([(p[i], p[(i + 1) % len(p)]) for p in polygons for i in range(len(p))])
        count = len(points)
        graph = coo_matrix((np.ones(len(edges)), (edges[:, 0], edges[:, 1])), shape=(count, count))
        _, labels = connected_components(graph, directed=False)
        members = {}
        for polygon in polygons:
            members.setdefault(labels[polygon[0]], []).append(polygon)
        for label, faces in members.items():
            vertices = np.flatnonzero(labels == label)
            bones = [heaviest[v] for v in vertices if v in heaviest]
            islands.append({"object": ob.name, "points": points, "faces": faces, "vertices": vertices,
                            "lo": points[vertices].min(0), "hi": points[vertices].max(0),
                            "bone": max(set(bones), key=bones.count) if bones else None})
    return islands


def _tree(island):
    from mathutils.bvhtree import BVHTree
    if "tree" not in island:
        island["tree"] = BVHTree.FromPolygons([tuple(p) for p in island["points"]], island["faces"])
    return island["tree"]


def _touch(a, b, gap):
    if _tree(a).overlap(_tree(b)):
        return True
    small, large = (a, b) if len(a["vertices"]) <= len(b["vertices"]) else (b, a)
    points = small["points"][small["vertices"]]
    points = points[::max(1, len(points) // 400)]
    tree = _tree(large)
    return any((hit := tree.find_nearest(tuple(p), gap))[0] is not None for p in points)


def _inside(point, island):
    """Ray parity test: is the point enclosed by a closed island?"""
    from mathutils import Vector
    tree, origin, direction, crossings = _tree(island), Vector(point), Vector((0.0, 0.0, 1.0)), 0
    for _ in range(256):
        location, _, _, _ = tree.ray_cast(origin, direction)
        if location is None:
            break
        crossings += 1
        origin = location + direction * 1e-6
    return crossings % 2 == 1


def seating(objects, body_length, spec):
    """Every island touches the body group within the seating tolerance, or sits inside it."""
    gap = tolerance(spec, "seating") * body_length
    islands = _islands(objects)
    if not islands:
        return {"status": "failed", "failures": ["the build has no mesh surface"], "islands": 0}
    parent = list(range(len(islands)))

    def root(i):
        while parent[i] != i:
            parent[i] = parent[parent[i]]
            i = parent[i]
        return i

    for i, a in enumerate(islands):
        for j in range(i + 1, len(islands)):
            b = islands[j]
            if root(i) == root(j) or (a["lo"] - gap > b["hi"]).any() or (b["lo"] - gap > a["hi"]).any():
                continue
            if _touch(a, b, gap):
                parent[root(j)] = root(i)
    body = root(max(range(len(islands)), key=lambda i: len(islands[i]["vertices"])))
    group = [isl for i, isl in enumerate(islands) if root(i) == body]
    detached, enclosed, failures = [], 0, []
    for i, island in enumerate(islands):
        if root(i) == body:
            continue
        point = island["points"][island["vertices"][0]]
        if any((host["lo"] <= island["lo"]).all() and (island["hi"] <= host["hi"]).all() and _inside(point, host)
               for host in group):
            enclosed += 1
            continue
        center = island["points"][island["vertices"]].mean(0)
        entry = {"object": island["object"], "bone": island["bone"], "vertices": int(len(island["vertices"])),
                 "center": [round(float(c), 4) for c in center],
                 "allowed": _allowed(spec, "detached", island["bone"] or "")}
        detached.append(entry)
        if not entry["allowed"]:
            failures.append(f"detached surface near bone {island['bone']} at {entry['center']} "
                            f"({entry['vertices']} vertices) is more than {gap:.4g} m from the body")
    return {"status": "failed" if failures else "passed", "failures": failures, "islands": len(islands),
            "enclosed": enclosed, "detached": detached, "tolerance_m": gap}


# Proportions

def anchor_points(arm, scene, camera, mask=None):
    """Pixel positions of every bone head and tail, plus silhouette extremes from the render mask."""
    from bpy_extras.object_utils import world_to_camera_view
    width = scene.render.resolution_x
    height = scene.render.resolution_y
    points = {}
    for bone in arm.pose.bones:
        for end in ("head", "tail"):
            co = world_to_camera_view(scene, camera, arm.matrix_world @ getattr(bone, end))
            points[f"{bone.name}.{end}"] = [round(co.x * width, 1), round((1 - co.y) * height, 1)]
    if mask is not None and mask.any():
        ys, xs = np.nonzero(mask)
        for side, pick in (("left", xs == xs.min()), ("right", xs == xs.max()),
                           ("top", ys == ys.min()), ("bottom", ys == ys.max())):
            points["silhouette." + side] = [round(float(xs[pick].mean()), 1), round(float(ys[pick].mean()), 1)]
    return points


def image_mask(path):
    from PIL import Image
    with Image.open(path) as image:
        return np.asarray(image.convert("RGBA"))[:, :, 3] >= 128


def _span(a, b, axis):
    a, b = np.asarray(a, float), np.asarray(b, float)
    if axis == "x":
        return abs(a[0] - b[0])
    if axis == "y":
        return abs(a[1] - b[1])
    return float(np.linalg.norm(a - b))


def proportions(spec, anchors):
    """Compare span ratios to the base span, reference image vs reference-view render."""
    reference = spec.get("reference")
    if not reference:
        return {"status": "unmeasured", "failures": [], "reason": "no reference in the checks file"}
    limit = tolerance(spec, "proportion")
    failures, missing = [], sorted({reference["anchors"][e] for s in reference["spans"] for e in (s["from"], s["to"])}
                                   - set(anchors))
    if missing:
        return {"status": "failed", "failures": [f"unknown anchors {missing}; see anchors.json"]}

    def lengths(points):
        return {s["name"]: _span(points[s["from"]], points[s["to"]], s.get("axis")) for s in reference["spans"]}

    target = lengths(reference["points"])
    model = lengths({name: anchors[anchor] for name, anchor in reference["anchors"].items()})
    base = reference["base"]
    if target[base] <= 0 or model[base] <= 0:
        return {"status": "failed", "failures": [f"base span {base!r} has zero length"]}
    rows = {}
    for name in target:
        if name == base:
            continue
        want, got = target[name] / target[base], model[name] / model[base]
        error = abs(got - want) / want if want else float("inf")
        rows[name] = {"reference": round(want, 4), "model": round(got, 4), "error": round(error, 4)}
        if error > limit:
            failures.append(f"{name}/{base} is {got:.3f}, reference {want:.3f} ({error:.1%} > {limit:.0%})")
    return {"status": "failed" if failures else "passed", "failures": failures, "base": base,
            "tolerance": limit, "ratios": rows}


def summarize(checks):
    """Overall status: failed if any check failed, else passed. Lists unmeasured checks."""
    failures = [f"{name}: {text}" for name, check in checks.items() for text in check.get("failures", [])]
    unmeasured = [name for name, check in checks.items() if check.get("status") == "unmeasured"]
    return {"status": "failed" if failures else "passed", "failures": failures, "unmeasured": unmeasured}


def warning_checks(report, spec):
    found = warning_findings(report, spec)
    result = {}
    for key, items in found.items():
        failures = [item["warning"] for item in items if not item["allowed"]]
        result[key] = {"status": "failed" if failures else "passed", "failures": failures, "items": items}
    return result

