"""Coded checks that gate `pf review --accept`.

`pf review` runs these on the built `final` scene. Two kinds of result:

- Failures block acceptance and cannot be answered: proportions outside tolerance, a reference copied
  from the model's own anchors, a build with no surface. Tolerance overrides above CAPS are rejected.
- Warnings each carry a stable ID. Acceptance is refused while any warning is open. Fix it, or answer
  it in the checks file with {"id": ID, "reason": "..."}. An answer that matches no current warning is
  stale and also blocks, and so does one reason pasted on more than REUSE_LIMIT answers.

Warnings: build and normalization warnings, tip fits, detached islands (seating), islands hidden
inside the body, parts mostly buried in the body, and duplicate placements.
"""
import hashlib
import json
import re

import numpy as np

DEFAULTS = {"proportion": .05, "seating": .005}   # relative ratio error; fraction of body length
CAPS = {"proportion": .15, "seating": .02}
MIN_VISIBLE = .25        # buried: share of a part's surface outside the body
COPIED_PX = 2.0          # reference points this close to the model's anchors look copied
REUSE_LIMIT = 3          # one reason on more answers than this blocks
MIN_REASON = 12          # characters
NOTICE_AFTER = 5         # answered warnings before the result asks you to check with the user
DUPLICATE = {"u": .02, "theta": 5.0, "offset": .02}


def load_spec(path):
    """Read and validate a checks file. Returns (spec, sha256), or ({}, None) without a path."""
    if not path:
        return {}, None
    data = open(path, "rb").read()
    spec = json.loads(data)
    if not isinstance(spec, dict):
        raise ValueError(f"{path}: expected a JSON object")
    unknown = set(spec) - {"reference", "answers", "tolerances"}
    if unknown:
        hint = " (allow entries are now answers: {\"id\": ID, \"reason\": ...})" if "allow" in unknown else ""
        raise ValueError(f"{path}: unknown keys {sorted(unknown)}{hint}")
    ids = []
    for item in spec.get("answers", []):
        if not isinstance(item, dict) or not isinstance(item.get("id"), str) \
                or len(str(item.get("reason") or "").strip()) < MIN_REASON:
            raise ValueError(f"{path}: each answer needs an \"id\" and a \"reason\" of at least "
                             f"{MIN_REASON} characters")
        ids.append(item["id"])
    if len(ids) != len(set(ids)):
        raise ValueError(f"{path}: answer IDs must be unique")
    for key, item in spec.get("tolerances", {}).items():
        if key not in DEFAULTS or not isinstance(item, dict) or len(str(item.get("reason") or "").strip()) < MIN_REASON:
            raise ValueError(f"{path}: tolerance {key!r} must be one of {sorted(DEFAULTS)} "
                             f"with \"value\" and a \"reason\" of at least {MIN_REASON} characters")
        if not 0 < float(item["value"]) <= CAPS[key]:
            raise ValueError(f"{path}: tolerance {key!r} {item['value']} is above its cap {CAPS[key]}")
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


def _slug(text):
    """Lowercase words without numbers, so small numeric changes keep the same ID."""
    return "-".join(re.findall(r"[a-z_]+", re.sub(r"[-+]?\d*\.?\d+(e[-+]?\d+)?", " ", text.lower())))[:80]


def _at(point):
    """Rounded world position, for messages."""
    return ",".join(f"{round(float(c), 2):g}" for c in point)


def finding(kind, subject, message):
    return {"id": f"{kind}:{subject}", "message": message}


def warning_findings(report):
    found = [finding("warning", _slug(text), text) for text in report.get("warnings", [])]
    for limb, fit in sorted(report.get("tip_fits", {}).items()):
        for text in fit.get("warnings", []):
            found.append(finding("tip_fit", f"{limb}:{_slug(text.split(' ')[0])}", f"{limb}: {text}"))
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
            ring = np.sort(np.array([(f[k], f[(k + 1) % len(f)]) for f in faces for k in range(len(f))]), axis=1)
            _, uses = np.unique(ring, axis=0, return_counts=True)
            islands.append({"object": ob.name, "points": points, "faces": faces, "vertices": vertices,
                            "closed": bool((uses == 2).all()), "lo": points[vertices].min(0), "hi": points[vertices].max(0),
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
    """Ray parity, majority of three directions: robust to a self-intersecting host."""
    from mathutils import Vector
    tree, votes = _tree(island), 0
    for direction in ((0.0, 0.0, 1.0), (1.0, 0.0, 0.0), (0.577, -0.577, 0.577)):
        origin, direction, crossings = Vector(point), Vector(direction).normalized(), 0
        for _ in range(256):
            location, _, _, _ = tree.ray_cast(origin, direction)
            if location is None:
                break
            crossings += 1
            origin = location + direction * 1e-6
        votes += crossings % 2
    return votes >= 2


def seating(objects, body_length, spec):
    """Islands must touch the body (the first object's largest island) within the seating tolerance.
    Detached islands, and islands fully enclosed by a closed surface (invisible), are warnings
    grouped by their dominant bone. Objects must list the skin first."""
    gap = tolerance(spec, "seating") * body_length
    islands = _islands(objects)
    if not islands:
        return {"failures": ["the build has no mesh surface"], "findings": [], "islands": 0}, []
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
    skin = [i for i, island in enumerate(islands) if island["object"] == islands[0]["object"]]
    largest = max(skin, key=lambda i: len(islands[i]["vertices"]))   # the body: the skin's largest island
    body = root(largest)
    groups = {}
    for i, island in enumerate(islands):
        if i == largest:
            island["enclosed"] = 0.0
            continue
        island["enclosed"] = _enclosed_share(island, islands, exclude=i)
        kind = "hidden" if island["enclosed"] >= .999 else "detached" if root(i) != body else None
        if kind:
            groups.setdefault((kind, island["bone"]), []).append(island)
    found = []
    for (kind, bone), members in sorted(groups.items(), key=lambda item: (item[0][0], str(item[0][1]))):
        centers = [_at(m["points"][m["vertices"]].mean(0)) for m in members]
        size = sum(len(m["vertices"]) for m in members)
        where = f"{len(members)} island(s), {size} vertices, at {centers[0]}" + (" ..." if len(centers) > 1 else "")
        message = (f"surface on bone {bone} ({where}) is entirely inside another surface" if kind == "hidden" else
                   f"surface on bone {bone} ({where}) is more than {gap:.4g} m from the body")
        found.append({**finding(kind, bone, message), "centers": centers})
    return {"failures": [], "findings": found, "islands": len(islands), "tolerance_m": gap}, islands


def _enclosed_share(island, islands, exclude, samples=150):
    """Share of an island's sampled vertices enclosed by some other closed island (parity needs a closed host)."""
    points = island["points"][island["vertices"]]
    points = points[::max(1, len(points) // samples)]
    hosts = [other for j, other in enumerate(islands) if j != exclude and other["closed"]
             and (other["lo"] <= island["hi"]).all() and (island["lo"] <= other["hi"]).all()]
    inside = sum(any((h["lo"] <= p).all() and (p <= h["hi"]).all() and _inside(p, h) for h in hosts)
                 for p in points)
    return inside / len(points)


def subjects(rig):
    """Bones whose surface should show: mounted parts (P_*) and limb tips. Limb segments are left out,
    because a limb's root segment is meant to sit inside the body."""
    tips = {rig["names"][limb["bones"][-1]] for limb in rig.get("limbs", []) if limb.get("tip")}
    return lambda bone: bool(bone) and (bone.startswith("P_") or bone in tips)


def buried(islands, parts_object, include=lambda bone: bool(bone) and bone.startswith("P_")):
    """Parts with less than MIN_VISIBLE of their surface outside every other closed island.
    `include(bone)` picks the bones to measure; pass `subjects(rig)` to add limb tips."""
    if parts_object is None:
        return {"failures": [], "findings": []}
    shares = {}
    for island in islands:
        if island["object"] != parts_object.name or not include(island["bone"]):
            continue
        hidden = island["enclosed"]
        total, weight = shares.get(island["bone"], (0.0, 0))
        shares[island["bone"]] = (total + (1 - hidden) * len(island["vertices"]),
                                  weight + len(island["vertices"]))
    found, visible = [], {}
    for bone, (total, weight) in sorted(shares.items()):
        visible[bone] = round(total / weight, 3)
        if visible[bone] < MIN_VISIBLE:
            found.append(finding("buried", bone, f"only {visible[bone]:.0%} of the surface on bone {bone} is "
                                                 f"visible, outside the body and other parts (minimum {MIN_VISIBLE:.0%})"))
    return {"failures": [], "findings": found, "visible": visible}


def duplicates(recipe):
    """Two instances of the same part or limb at nearly the same place."""
    found = []
    for kind, key in (("parts", "part"), ("limbs", "family")):
        items = recipe.get(kind, [])
        for i, a in enumerate(items):
            for b in items[i + 1:]:
                if a.get(key) != b.get(key) or a.get("on", "body") != b.get("on", "body"):
                    continue
                if all(abs(float(a.get(f, 0)) - float(b.get(f, 0))) <= DUPLICATE[f] for f in DUPLICATE):
                    found.append(finding("duplicate", f"{a['uid']}+{b['uid']}",
                                         f"{kind[:-1]}s {a['uid']} and {b['uid']} ({a.get(key) or 'chain'}) sit "
                                         "at the same place; edit one with set_part or set_limb instead"))
    return {"failures": [], "findings": found}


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

    mapped = {name: anchors[anchor] for name, anchor in reference["anchors"].items() if anchor in anchors}
    copied = [name for name, point in reference["points"].items()
              if name in mapped and np.linalg.norm(np.subtract(point, mapped[name])) <= COPIED_PX]
    if len(copied) >= 2 and len(copied) * 2 >= len(reference["points"]):
        return {"status": "failed", "failures": [
            f"reference points {sorted(copied)} match the model's own anchors within {COPIED_PX:g} px; "
            "measure them in the reference image"]}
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


def summarize(checks, spec):
    """Apply answers to warnings. Blocking: failures, open warnings, stale answers, reused reasons."""
    answers = {item["id"]: item["reason"] for item in spec.get("answers", [])}
    failures = [f"{name}: {text}" for name, check in checks.items() for text in check.get("failures", [])]
    open_, answered, current = [], [], set()
    for name, check in checks.items():
        for item in check.get("findings", []):
            current.add(item["id"])
            item["answer"] = answers.get(item["id"])
            (answered if item["answer"] else open_).append(item)
    stale = sorted(set(answers) - current)
    failures += [f"answer {answer!r} matches no current warning; remove it" for answer in stale]
    counts = {}
    for reason in answers.values():
        counts[" ".join(reason.lower().split())] = counts.get(" ".join(reason.lower().split()), 0) + 1
    failures += [f"the reason {reason!r} answers {count} warnings; write a specific reason for each"
                 for reason, count in counts.items() if count > REUSE_LIMIT]
    unmeasured = [name for name, check in checks.items() if check.get("status") == "unmeasured"]
    summary = {"status": "failed" if failures or open_ else "passed", "failures": failures,
               "open": [{"id": i["id"], "message": i["message"]} for i in open_],
               "answered": [{"id": i["id"], "message": i["message"], "reason": i["answer"]} for i in answered],
               "unmeasured": unmeasured}
    if len(answered) > NOTICE_AFTER:
        summary["notice"] = f"{len(answered)} warnings answered: check with the user before delivering"
    return summary
