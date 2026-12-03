"""Recipe: the versioned, human-readable description of a creature.

Coordinates use +Y up and +Z forward (the creature faces +Z). Conversion to
Blender's Z-up happens only when objects are created (kit.to_blender).

`normalize` fills defaults, clamps everything into the allowed (style) ranges
and reports each change as a warning, so the AI loop can learn from it.
"""
import json
import math

from . import catalog, file_format, placement, sockets
from .spine import Spine

FORMAT = file_format.RECIPE_FORMAT
VERSION = 3
LIMITS = {
    "vertebrae": [2, 16], "spine_y": [0.0, 8.0], "spine_z": [-8.0, 8.0], "radius": [0.04, 2.5],
    "limbs": 12, "segments": [1, 5], "segment_len": [0.02, 3.5], "limb_radius": [0.02, 1.2],
    "parts": 80, "scale": [0.2, 4.0], "offset": [-0.6, 0.6],
}


def default_recipe():
    return {
        "format": FORMAT, "version": VERSION, "name": "Blob", "construction": "solid",
        "spine": [
            {"y": 0.55, "z": -0.6, "w": 0.32, "h": 0.32}, {"y": 0.6, "z": -0.2, "w": 0.45, "h": 0.42},
            {"y": 0.62, "z": 0.25, "w": 0.45, "h": 0.42}, {"y": 0.7, "z": 0.65, "w": 0.33, "h": 0.32},
            {"y": 0.75, "z": 0.95, "w": 0.26, "h": 0.25},
        ],
        "limbs": [], "parts": [],
    }


def load(path):
    with open(path) as f:
        return json.load(f)


def to_json(recipe):
    return json.dumps(recipe, indent=2, sort_keys=True) + "\n"


def save(recipe, path):
    with open(path, "w") as f:
        f.write(to_json(recipe))


def _num(v, d):
    return round(float(v), 4) if isinstance(v, (int, float)) and not isinstance(v, bool) else d


def _clamp(v, r, what, warns):
    c = min(max(v, r[0]), r[1])
    if abs(c - v) > 1e-6:
        warns.append("%s clamped %.3f -> %.3f" % (what, v, c))
    return round(c, 4)


def wrap_angle(a):
    a = (a + 180.0) % 360.0 - 180.0
    return round(a, 4)


def _vec(v, d):
    if isinstance(v, (list, tuple)) and len(v) == 3:
        return [_num(v[0], 0.0), _num(v[1], 0.0), _num(v[2], 0.0)]
    return list(d)


def _unique(uid, used):
    uid = str(uid).strip() or "x"
    base, k = uid, 2
    while uid in used:
        uid = "%s_%d" % (base, k)
        k += 1
    used.add(uid)
    return uid


def normalize(src):
    """Returns (recipe, warnings)."""
    w = []
    src = src if isinstance(src, dict) else {}
    templates = src.get("shapes", {})
    def expand(item):
        if not isinstance(item, dict) or "shape" not in item:
            return item
        key = item["shape"]
        base = templates.get(key) if isinstance(templates, dict) and isinstance(key, str) else None
        if not isinstance(base, dict):
            w.append("unknown shape %s" % key)
            return item
        return {**base, **item}

    r = {"format": FORMAT, "version": VERSION, "name": str(src.get("name", "Untitled"))}
    if src.get("construction") in ("solid", "metaball"):
        r["construction"] = src["construction"]
    if src.get("locomotion") in ("axial_vertical", "axial_lateral", "paddling", "flight", "crawl"):
        r["locomotion"] = src["locomotion"]
    elif src.get("locomotion"):
        w.append("unknown locomotion profile %s" % src["locomotion"])
    if src.get("gait") == "humanoid":
        r["gait"] = "humanoid"
    if isinstance(src.get("ground_y"), (float, int)):
        r["ground_y"] = float(src["ground_y"])
    s_in = src.get("spine")
    if not isinstance(s_in, list) or len(s_in) < 2:
        w.append("spine missing or too short; using default spine")
        s_in = default_recipe()["spine"]
    if len(s_in) > LIMITS["vertebrae"][1]:
        w.append("spine truncated to %d vertebrae" % LIMITS["vertebrae"][1])
        s_in = s_in[:LIMITS["vertebrae"][1]]
    spine = []
    reserved = {"@rear", "@front"} | {str(v["id"]) for v in s_in if isinstance(v, dict) and "id" in v}
    ring_ids = {"@rear", "@front"}
    def ring_id(index, v):
        if "id" in v and str(v["id"]) not in ring_ids:
            return _unique(v["id"], ring_ids)
        proposal = _unique("r%d" % index, reserved)
        ring_ids.add(proposal)
        return proposal
    for i, v in enumerate(s_in):
        v = v if isinstance(v, dict) else {}
        spine.append({
            "id": ring_id(i, v),
            "y": _clamp(_num(v.get("y"), 0.6), LIMITS["spine_y"], "spine[%d].y" % i, w),
            "z": _clamp(_num(v.get("z"), 0.0), LIMITS["spine_z"], "spine[%d].z" % i, w),
            "w": _clamp(_num(v.get("w"), 0.3), LIMITS["radius"], "spine[%d].w" % i, w),
            "h": _clamp(_num(v.get("h", v.get("w")), 0.3), LIMITS["radius"], "spine[%d].h" % i, w),
        })
    r["spine"] = spine
    surface = Spine(spine)
    def locate(raw, item):
        if item.get("on", "body") != "body":
            return
        saved = raw.get("bind")
        u = surface.resolve(saved)
        if u is None:
            if saved is not None:
                w.append("invalid strip on %s; rebound at its last position" % item["uid"])
            u = item["u"]
        item["bind"] = surface.bind(u)
        item["u"] = round(u, 9)

    used = set()
    limbs = []
    l_in = src.get("limbs") if isinstance(src.get("limbs"), list) else []
    if len(l_in) > LIMITS["limbs"]:
        w.append("only %d limbs allowed" % LIMITS["limbs"])
    for i, l in enumerate(l_in[:LIMITS["limbs"]]):
        l = expand(l)
        if not isinstance(l, dict):
            continue
        uid = _unique(l.get("uid", "limb%d" % i), used)
        family = catalog.get(l.get("family")) if isinstance(l.get("family"), str) else None
        if l.get("family") and (family is None or family.preset is None):
            w.append("limb %s: unknown limb family '%s'" % (uid, l["family"]))
            family = None
        raw_params = dict(l["params"]) if isinstance(l.get("params"), dict) else {}
        socket = family.socket if family else None
        default_tip = socket["default_tip"] if socket else ""
        inherited = {}
        # Import effector controls from pre-socket recipes at normalization.
        if socket:
            for key, dest in socket.get("legacy_controls", {}).items():
                if key in raw_params:
                    value = raw_params.pop(key)
                    if dest:
                        inherited[dest] = value
                    elif value == 0:
                        default_tip = ""
        shape_params = catalog.normalize_params(family, raw_params, uid, w) if family else None
        shape = family.preset(shape_params) if family else l
        tip = str(l.get("tip", shape.get("tip", default_tip)) or "")
        if not tip and default_tip and src.get("version", 1) < 3:
            tip = default_tip
        custom_socket = l.get("socket") if not family else None
        if custom_socket is not None:
            try:
                kind = custom_socket["kind"]
                if kind not in ("hand", "foot"):
                    raise ValueError
                forward, normal = (_vec(custom_socket[key], [0, 0, 0]) for key in ("forward", "normal"))
                sockets.basis(normal, forward)
                socket = {"kind": kind, "joint": "terminal", "forward": forward, "normal": normal}
            except (KeyError, TypeError, ValueError):
                w.append("limb %s: invalid socket, using the chain default" % uid)
        tip_params = {}
        if tip:
            part = catalog.get(tip)
            if part is None:
                w.append("limb %s: unknown tip part '%s' removed" % (uid, tip))
                tip = ""
            elif part.attach != "tip":
                w.append("limb %s: part '%s' is not a limb tip; removed" % (uid, tip))
                tip = ""
            elif (family and not socket) or (socket and socket["kind"] not in part.mount["kinds"]):
                w.append("limb %s: incompatible tip '%s' removed" % (uid, tip))
                tip = ""
            else:
                supplied = l.get("tip_params", shape.get("tip_params", {}))
                params = dict(inherited) if tip == default_tip else {}
                if isinstance(supplied, dict):
                    params.update(supplied)
                tip_params = catalog.normalize_params(part, params, "limb %s tip" % uid, w)
        if tip and socket and socket.get("mounted_profile"):
            shape = family.preset({**shape_params, "_mounted_tip": True})
        s_src = shape.get("segments")
        if not isinstance(s_src, list) or not s_src:
            w.append("limb %s has no segments; using a default leg" % uid)
            s_src = [[0.1, -0.3, 0.0], [0.0, -0.3, 0.0]]
        segs = []
        for k, sv in enumerate(s_src if family else s_src[:LIMITS["segments"][1]]):
            x, y, z = _vec(list(sv), [0.0, -0.3, 0.0]) if family else _vec(sv, [0.0, -0.3, 0.0])
            ln = (x * x + y * y + z * z) ** 0.5
            lo, hi = (0.001, 8.0) if family else LIMITS["segment_len"]
            if ln < lo:
                w.append("limb %s segment %d too short" % (uid, k))
                x, y, z = (0.0, -lo, 0.0) if ln < 1e-6 else (x / ln * lo, y / ln * lo, z / ln * lo)
            elif ln > hi:
                w.append("limb %s segment %d too long (%.2f), scaled to %.2f" % (uid, k, ln, hi))
                x, y, z = x / ln * hi, y / ln * hi, z / ln * hi
            segs.append([round(x, 4), round(y, 4), round(z, 4)])
        r_src = list(shape.get("radii", [])) if family else (l.get("radii") if isinstance(l.get("radii"), list) else [])
        radii = []
        for k in range(len(segs) + 1):
            dr = 0.12 + (0.06 - 0.12) * k / len(segs)
            rv = _num(r_src[k], dr) if k < len(r_src) else (_num(r_src[-1], dr) if r_src else dr)
            radii.append(_clamp(rv, (0.001, 3.0) if family else LIMITS["limb_radius"], "limb %s radius %d" % (uid, k), w))
        # Symmetry rules: author on the +X side; near the midline snaps to centre (x = 0).
        raw = wrap_angle(_num(l.get("theta"), -45.0))
        theta, centre = placement.centred(raw, placement.symmetry(family) if family else "any")
        if l.get("mirror") is False and src.get("version", 1) >= 2:
            theta, centre = raw, False
        if src.get("version", 1) == 1 and abs(raw) > 90.0:
            segs = [[-sg[0], sg[1], sg[2]] for sg in segs]
        limb_rot = [wrap_angle(a) for a in _vec(l.get("rot"), [0, 0, 0])]
        if src.get("version", 1) == 1 and centre:
            segs = [[0.0, sg[1], sg[2]] for sg in segs]
        limbs.append({
            "uid": uid, "u": _clamp(_num(l.get("u"), 0.5), [0.0, 1.0], "limb %s u" % uid, w),
            "theta": round(theta, 4), "segments": segs, "radii": radii,
            "tip": tip, "tip_params": tip_params,
            "motion": l["motion"] if l.get("motion") in ("tail", "fin", "wing") else shape.get("motion", "auto"),
            "scale": _clamp(_num(l.get("scale"), 1.0), LIMITS["scale"], uid + ".scale", w),
            "rot": limb_rot,
        })
        if "tip_fit_ranges" in l:
            ranges = l["tip_fit_ranges"]
            if (isinstance(ranges, dict) and all(isinstance(v, list) and len(v) == 2 and
                    all(type(x) in (float, int) and math.isfinite(x) for x in v) and v[0] <= v[1]
                    for v in ranges.values())):
                limbs[-1]["tip_fit_ranges"] = ranges
            else:
                w.append(f"limb {uid}: expected finite [min, max] pairs for tip_fit_ranges")
        if family and "socket_forward" in shape:
            limbs[-1]["socket_forward"] = list(shape["socket_forward"])
        if socket and not family:
            limbs[-1]["socket"] = socket
        if l.get("mirror") is False and src.get("version", 1) >= 2:
            limbs[-1]["mirror"] = False
        if "bend_limits" in l:
            limits = l["bend_limits"]
            if (isinstance(limits, list) and len(limits) == len(segs) - 1
                    and all(value is None or (isinstance(value, list) and len(value) == 2
                            and all(type(x) in (float, int) for x in value)
                            and -180 <= value[0] <= value[1] <= 180) for value in limits)):
                limbs[-1]["bend_limits"] = limits
            else:
                w.append("limb %s: bend_limits needs one [min,max] degree range or null per internal joint" % uid)
        if family:
            limbs[-1].update(family=family.id, params=shape_params)
            ignored = [key for key in ("root_blend", "glute_shape", "ball_hip", "ball_hip_inset") if key in l]
            if ignored:
                w.append("limb %s: %s apply only to limbs with their own segments; family %s keeps its sculpt"
                         % (uid, ", ".join(ignored), family.id))
        else:
            for key in ("root_blend", "glute_shape"):
                if key in l:
                    limbs[-1][key] = _clamp(_num(l[key], 0), [0.0, 1.0], uid + "." + key, w)
            if l.get("ball_hip") is True:
                limbs[-1]["ball_hip"] = True
                if "ball_hip_inset" in l:
                    limbs[-1]["ball_hip_inset"] = _clamp(
                        _num(l["ball_hip_inset"], 0), [0.0, 0.75], uid + ".ball_hip_inset", w
                    )
        locate(l, limbs[-1])
    r["limbs"] = limbs
    limb_ids = {l["uid"] for l in limbs}
    parts = []
    has_core = False
    p_in = src.get("parts") if isinstance(src.get("parts"), list) else []
    source_parts = [expand(p) for p in p_in[:LIMITS["parts"]]]
    seats = {str(p["uid"]).strip(): part.surface_mount["seat"] for p in source_parts
             if isinstance(p, dict) and "uid" in p and (part := catalog.get(str(p.get("part", ""))))
             and "seat" in part.surface_mount}
    for i, p in enumerate(source_parts):
        if not isinstance(p, dict):
            continue
        pid = str(p.get("part", ""))
        part = catalog.get(pid)
        if part is None:
            w.append("unknown part '%s' removed" % pid)
            continue
        if part.attach in ("tip", "limb"):
            w.append("part '%s' belongs in limbs (removed from surface parts)" % pid)
            continue
        core = part.attach == "core"
        if core and has_core:
            w.append("only one body plan is allowed; removed '%s'" % pid)
            continue
        has_core |= core
        uid = _unique(p.get("uid", "p%d" % i), used)
        on = str(p.get("on", "body"))
        on_seat = on in seats and seats[on] == part.surface_mount.get("accepts_seat")
        if on != "body" and on not in limb_ids and not on_seat:
            w.append("part %s attached to unknown limb '%s'; moved to body" % (uid, on))
            on = "body"
        if part.host == "limb" and on == "body":
            w.append("part '%s' requires a host limb (removed)" % pid)
            continue
        if core:
            on = "body"
        rot = _vec(p.get("rot", [0, 0, 0]), [0.0, 0.0, 0.0])
        theta = wrap_angle(_num(p.get("theta"), 90.0))
        single = p.get("mirror") is False and src.get("version", 1) >= 2
        if on == "body" and not single:
            raw = theta
            mode = "any"
            if part.symmetry is not None or src.get("version", 1) == 1:
                mode = placement.symmetry(part)
            elif p.get("bind") and abs(raw) != 90:
                mode = "pair"  # retain previously bound angles on load, including legacy pairs
            theta, centre = placement.centred(raw, mode)
            if abs(raw) > 90.0:
                rot = [rot[0], -rot[1], -rot[2]]       # reflected to the +X side
            if centre:
                rot = [rot[0], 0.0, 0.0]               # a centred part stays symmetric
        parts.append({
            "uid": uid, "part": pid, "on": on,
            "u": _clamp(_num(p.get("u"), 0.9), [0.0, 1.0], "part %s u" % uid, w),
            "theta": round(theta, 4),
            "offset": _clamp(_num(p.get("offset"), 0.0), LIMITS["offset"], "part %s offset" % uid, w),
            "rot": [wrap_angle(a) for a in rot],
            "scale": _clamp(_num(p.get("scale"), 1.0), LIMITS["scale"], "part %s scale" % uid, w),
            "params": catalog.normalize_params(part, p.get("params", {}), "part %s" % uid, w),
        })
        if single:
            parts[-1]["mirror"] = False
        locate(p, parts[-1])
    placed_seats = {p["uid"]: catalog.get(p["part"]).surface_mount.get("seat") for p in parts}
    for p in parts:
        part = catalog.get(p["part"])
        seat = part.surface_mount.get("accepts_seat")
        if seat and p["on"] != "body" and p["on"] not in limb_ids and placed_seats.get(p["on"]) != seat:
            w.append("part %s has no %s seat; moved to body" % (p["uid"], seat))
            p.update(on="body", **part.hint)
            locate({}, p)
    r["parts"] = parts
    return r, w
