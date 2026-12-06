"""One JSON file per library part: what it is, where it goes and what each control does.

Files live in globberator/data/parts/<id>.json and ship read-only with the add-on.
Agents read them (or `pf.py describe --part ID`) to decide which recipe settings to
change; building never edits them.

Each file has two kinds of field:

* Generated fields come from the part's code and the measured library spec:
  category, summary, attachment, control ranges, default joint chain, joints,
  closest parts, the recipe settings that fit the part, and the builder's source.
  `python3 tools/part_json.py --write` refreshes them; the test suite fails if a file
  is out of date.
* Authored fields are written by hand and checked against renders of each control
  at its minimum and maximum (tools/sweep_controls.py): `purpose`, `limits`, and for
  each control `changes`, `at_min` and `at_max`. The `spec_card` records
  the anatomical target for the part audit. Refreshing keeps these fields.

Limbs also carry `motion`, which the animator reads. Its generated part, one entry per
inner joint of the default chain (`at` is the joint's index along the chain, 0 being
the root), gives the joint's bend at rest and the axis it bends about in the limb's own
frame. The authored part gives the limb's `role`, its `root` joint, each inner joint's
`name`, `type` and `bend_deg`, and its rest pose in each state (`states`). `bend_deg` is
[min, max] degrees of deflection between the two spans meeting at the joint: 0 is
straight, positive bends toward the side the joint bends at rest (about `bend_axis`),
negative bends the other way. A `ball` joint bends any way, so its range is [0, max].
A joint straight at rest has no rest side; its authored `axis` gives one.

Legs and foot tips also have a `stance`, how the foot rolls through a step (STANCES).
Foot tips have generated `contacts`: the `heel`, `sole` and `toe` points of the
underside in the tip's own frame at default controls. Parts with hinged pieces have
`hinges`, the action that drives each hinge (HINGE_ROLES). A rigid surface wing has a
`role` and `states` too; its stowed state is {"fold": "back"}: it turns as one piece to
lie back along the body.
"""
import functools
import math
import inspect
import json
import re
from pathlib import Path

from mathutils import Vector

from . import catalog

ROOT = Path(__file__).resolve().parent
FOLDER = ROOT / "data" / "parts"
AUTHORED = ("purpose", "limits")
AUTHORED_CONTROL = ("changes", "at_min", "at_max")
AUTHORED_MOTION = ("role", "stance", "root", "hinges", "paired_asymmetry", "states")
AUTHORED_JOINT = ("name", "type", "bend_deg", "axis")
ROLES = ("leg", "arm", "wing", "flipper", "tail", "tentacle", "claw")
STATES = ("stand", "move", "stowed", "air", "water")
# heel then toe; on the toe pads, heel raised; on the tip; on the knuckles; on one point.
STANCES = ("plantigrade", "digitigrade", "unguligrade", "knuckle", "point")
# jaw: mouth actions (roar, eat); grip: grasp; fin: swim strokes; spine: raised when alert;
# gill: breathing; eye: looking; lure: idle twitch.
HINGE_ROLES = ("jaw", "grip", "fin", "spine", "gill", "eye", "lure")

with (ROOT / "data" / "part_library.json").open(encoding="utf-8") as _file:
    MEASURED = {entry["id"]: entry for entry in json.load(_file)["parts"]}

_PLACE = ("where it sits on its host: u runs from the rear (0) to the front (1); theta goes around the "
          "cross-section (0 is the left side, 90 the top, -90 the belly). On an upright spine, -90 faces "
          "forward and 90 faces back. pf.py surface RECIPE X Y Z finds u and theta for a point")

# Recipe settings an agent can change for each kind of part, besides `params`.
FIT = {
    "limb": {
        "op": "add_limb with family=ID (set_limb to change)",
        "settings": {
            "u, theta": _PLACE,
            "scale": "uniform size of the whole limb and its tip",
            "rot": "[x, y, z] degrees, turns the limb about its root",
            "params": "this part's controls (below)",
            "tip, tip_params": "a tip part mounted at the end of the chain, with its own controls",
            "mirror": "false keeps a single limb instead of a left and right pair",
            "bend_limits": "one [min, max] degree range (or null) per inner joint; overrides motion.joints[].bend_deg for this asset",
        },
        "not_applied": {
            "segments, radii": "come from the family; to author your own chain, omit family",
            "root_blend, glute_shape, ball_hip, ball_hip_inset": "apply only to limbs with their own segments",
        },
    },
    "tip": {
        "op": "tip=ID and tip_params on an add_limb or set_limb",
        "settings": {
            "tip_params": "this part's controls (below)",
            "scale (of the limb)": "scales the tip together with its limb",
        },
        "not_applied": {},
    },
    "surface": {
        "op": "add_part with part=ID (set_part to change)",
        "settings": {
            "on": "body (default), a limb uid, or a muzzle uid for nose parts",
            "u, theta": _PLACE,
            "offset": "pushes the part out from (positive) or into (negative) the surface",
            "rot": "[x, y, z] degrees, turns the part about its mount",
            "scale": "uniform size",
            "params": "this part's controls (below)",
            "snap": "true moves it to the nearest named socket",
        },
        "not_applied": {},
    },
}
FIT["core"] = {**FIT["surface"], "op": "add_part with part=ID; a core part shapes the body itself"}


def _unwrap(fn):
    """The function that shapes the part, through partials and sizing wrappers."""
    for _ in range(6):
        if isinstance(fn, functools.partial):
            inner = [a for a in fn.args if inspect.isfunction(a)]
            fn = inner[-1] if inner else fn.func
            continue
        cells = [c.cell_contents for c in (getattr(fn, "__closure__", None) or ())
                 if inspect.isfunction(getattr(c, "cell_contents", None))]
        if not cells:
            break
        fn = cells[-1]
    return fn


def _source(fn):
    fn = _unwrap(fn)
    try:
        path = Path(inspect.getsourcefile(fn)).resolve()
        line = inspect.getsourcelines(fn)[1]
        return f"{path.relative_to(ROOT.parent)}:{line} ({fn.__name__})"
    except (TypeError, OSError, ValueError):
        return None


def _round(value):
    if isinstance(value, float):
        return round(value, 4)
    if isinstance(value, (list, tuple)):
        return [_round(v) for v in value]
    if isinstance(value, dict):
        return {k: _round(v) for k, v in value.items()}
    return value


def chain_joints(segments):
    """Rest bend (degrees) and bend axis (unit, limb frame) of each inner joint of a chain."""
    joints = []
    for k in range(1, len(segments)):
        a, b = Vector(segments[k - 1]), Vector(segments[k])
        axis = a.cross(b)
        straight = axis.length < 1e-6 * max(a.length * b.length, 1e-9)
        joints.append({"at": k, "rest_bend_deg": round(math.degrees(a.angle(b, 0.0)), 1),
                       "bend_axis": None if straight else _round(list(axis.normalized()))})
    return joints


def foot_contacts(part):
    """Heel, sole and toe of a foot tip's underside, in its own frame at default controls.

    The underside is every point within 15% of the foot's height of its lowest point;
    the heel and toe are its rearmost and foremost points (+Z is forward), the sole
    its centre.
    """
    from .builder import part_points, underside_contacts
    from . import finish
    try:
        contacts = underside_contacts(part_points(part, part.defaults()))
    finally:
        finish.clear_cache()
    return {k: _round(list(v)) for k, v in contacts.items()}


def generated(part):
    """The fields of a part's JSON that come from its code and the measured spec."""
    traits = catalog.metadata(part)
    info = {
        "id": part.id,
        "category": part.category,
        "summary": part.desc,
        "search_terms": traits["shape"],
        "function": traits["function"],
        "construction": traits["construction"],
        "attach": {"kind": part.attach, "host": traits["host"], "orient": part.orient,
                   "default_position": _round(part.hint)},
    }
    if part.surface_mount:
        info["attach"]["surface_mount"] = part.surface_mount
    if part.socket:
        info["attach"]["compatible_tips"] = sorted(p.id for p in catalog.PARTS
                                                 if p.mount and part.socket["kind"] in p.mount["kinds"])
    if part.symmetry is not None:
        info["attach"]["symmetry"] = part.symmetry
    measured = MEASURED.get(catalog.source(part.id), {})
    if measured.get("penetration"):
        pen = measured["penetration"]
        info["attach"]["sinks_in"] = {"fraction_of_root_radius": pen.get("default_fraction_of_root_radius"),
                                      "overlap": pen.get("overlap_regions", [])}
    if part.preset:
        info["attach"]["pivot_inset_in_root_radii"] = part.root_inset
    if part.mount:
        info["attach"]["socket_kinds"] = part.mount["kinds"]
        info["attach"]["reference_radius"] = part.mount["radius"]
        info["attach"]["compatible_families"] = sorted(p.id for p in catalog.PARTS
                                                      if p.socket and p.socket["kind"] in part.mount["kinds"])
    if part.cap:
        info["capability"] = part.cap
    info["controls"] = {
        name: {"min": _round(low), "max": _round(high), "default": _round(default),
               **({"whole_numbers": True} if name in part.discrete else {})}
        for name, (low, high, default) in part.params.items()
    }
    if part.preset:
        chain = part.preset(part.defaults())
        info["chain"] = {"segments": _round(chain["segments"]), "radii": _round(chain["radii"]),
                         "motion": chain.get("motion", "auto")}
        if measured.get("joints"):
            info["chain"]["joints"] = [{"name": j["name"], "type": j["type"], "range_deg": j.get("range_deg")}
                                       for j in measured["joints"]]
    motion = {}
    if part.preset and part.attach == "limb":
        if part.socket:
            motion["socket"] = {k: v for k, v in part.socket.items() if k != "legacy_controls"}
        motion["joints"] = chain_joints(chain["segments"])
    if part.attach == "tip" and part.cap == "foot":
        motion["contacts"] = foot_contacts(part)
    if motion or part.bones or (part.attach in ("surface", "core") and part.cap == "flap"):
        info["motion"] = motion
    if part.bones:
        ctx = part.build(part.defaults())
        info["hinges"] = [{"name": b["name"], "axis": _round(list(b["axis"])), "angle": b["angle"],
                           "default_pivot": _round(list(ctx.pivots[b["name"]])),
                           "range_deg": sorted((0, b["angle"]))} for b in part.bones]
    if "closest" in traits:
        info["closest"] = traits["closest"]
        info["differs"] = traits["differs"]
    for key in ("regions", "locomotion", "motion", "joint"):
        if key in traits:
            info[key] = traits[key]
    info["fit"] = FIT[part.attach]
    source = _source(part.build_fn)
    if source:
        info["source"] = source
    return info


def merge(generated_info, existing):
    """Generated fields from the code, authored fields kept from the existing file."""
    out = {"id": generated_info["id"]}
    existing = existing or {}
    out["purpose"] = existing.get("purpose", "")
    if "spec_card" in existing:
        out["spec_card"] = existing["spec_card"]
    for key, value in generated_info.items():
        if key == "controls":
            controls = {}
            for name, ranges in value.items():
                old = existing.get("controls", {}).get(name, {})
                controls[name] = {**ranges, **{k: old.get(k, "") for k in AUTHORED_CONTROL}}
            out["controls"] = controls
        elif key == "motion":
            old = existing.get("motion", {})
            motion = {k: old[k] for k in AUTHORED_MOTION[:-1] if k in old}
            if "joints" in value:
                old_joints = {j.get("at"): j for j in old.get("joints", [])}
                motion["joints"] = [{**{k: old_joints.get(j["at"], {})[k] for k in AUTHORED_JOINT[:2]
                                        if k in old_joints.get(j["at"], {})},
                                     **j,
                                     **{k: old_joints.get(j["at"], {})[k] for k in AUTHORED_JOINT[2:]
                                        if k in old_joints.get(j["at"], {})}}
                                    for j in value["joints"]]
            if "socket" in value:
                motion["socket"] = value["socket"]
            if "contacts" in value:
                motion["contacts"] = value["contacts"]
            if "states" in old:
                motion["states"] = old["states"]
            out[key] = motion
        elif key != "id":
            out[key] = value
    out["limits"] = existing.get("limits", [])
    return out


def motion_problems(motion, part):
    """What a part's motion data lacks or gets wrong (empty when complete or not moving)."""
    if motion is None:
        return []
    problems = []
    if part.bones:
        roles = motion.get("hinges") or {}
        for bone in part.bones:
            if roles.get(bone["name"]) not in HINGE_ROLES:
                problems.append(f"motion.hinges.{bone['name']} (one of {', '.join(HINGE_ROLES)})")
    if part.attach == "tip" and part.cap == "foot":
        if motion.get("role") != "foot":
            problems.append("motion.role (foot)")
        if motion.get("stance") not in STANCES:
            problems.append(f"motion.stance (one of {', '.join(STANCES)})")
    if part.attach in ("surface", "core") and part.cap == "flap":
        if motion.get("role") != "wing":
            problems.append("motion.role (wing)")
        states = motion.get("states") or {}
        for name in STATES:
            state = states.get(name)
            if not (state == "rest" or state in STATES or (isinstance(state, dict) and state.get("fold") == "back")):
                problems.append(f"motion.states.{name}: 'rest', a state name, or {{\"fold\": \"back\"}}")
    if "joints" not in motion:
        return problems
    if motion.get("role") == "leg" and motion.get("stance") not in STANCES:
        problems.append(f"motion.stance (one of {', '.join(STANCES)})")
    if motion.get("role") not in ROLES:
        problems.append(f"motion.role (one of {', '.join(ROLES)})")
    root = motion.get("root") or {}
    if not root.get("name") or not root.get("type"):
        problems.append("motion.root.name/type")
    for j in motion.get("joints", []):
        where = f"motion.joints[at={j['at']}]"
        missing = [k for k in AUTHORED_JOINT[:3] if k not in j]
        if missing:
            problems.append(f"{where}.{'/'.join(missing)}")
            continue
        low, high = j["bend_deg"]
        if not -180 <= low <= high <= 180:
            problems.append(f"{where}.bend_deg must be an ordered range within [-180, 180]")
        elif j["type"] in ("ball", "hydrostatic") and low < 0:
            problems.append(f"{where}.bend_deg of a {j['type']} joint starts at 0 or more (it bends any way)")
        elif not low - 1 <= j["rest_bend_deg"] <= high + 1:
            problems.append(f"{where}.bend_deg {j['bend_deg']} excludes its rest bend {j['rest_bend_deg']}")
        if j["bend_axis"] is None and j["type"] == "hinge" and not j.get("axis"):
            problems.append(f"{where}.axis (it is straight at rest)")
    states = motion.get("states") or {}
    n = len(motion.get("joints", []))
    for name in STATES:
        state = states.get(name)
        if state is None:
            problems.append(f"motion.states.{name}")
        elif isinstance(state, str):
            if state != "rest" and state not in STATES:
                problems.append(f"motion.states.{name}: 'rest', a state name, or {{\"bend\": [...]}}")
        elif len(state.get("bend", ())) != n:
            problems.append(f"motion.states.{name}.bend needs one value per inner joint ({n})")
        else:
            for j, value in zip(motion["joints"], state["bend"]):
                if value is not None and "bend_deg" in j and not j["bend_deg"][0] <= value <= j["bend_deg"][1]:
                    problems.append(f"motion.states.{name}.bend at={j['at']} {value} is outside {j['bend_deg']}")
    return problems


def path(pid):
    return FOLDER / f"{catalog.source(pid)}.json"


def load(pid):
    """A part's JSON, or None if it has none."""
    try:
        with path(pid).open(encoding="utf-8") as file:
            return json.load(file)
    except FileNotFoundError:
        return None


@functools.lru_cache(maxsize=None)
def _motion(pid):
    return json.dumps((load(pid) or {}).get("motion", {}))


def motion(pid):
    """A part's motion data (an empty dict for a part that has none)."""
    return json.loads(_motion(pid))


def dump(info):
    """Indented JSON with short lists of numbers kept on one line."""
    text = json.dumps(info, indent=2, ensure_ascii=False)
    return re.sub(r"\[\s*(-?[\d.e+-]+(?:,\s*-?[\d.e+-]+)*)\s*\]",
                  lambda m: "[" + ", ".join(v.strip() for v in m.group(1).split(",")) + "]", text) + "\n"


def check(require_authored=True):
    """Problems with the part files: missing, stale, or (optionally) unwritten fields."""
    problems = []
    known = set()
    for part in catalog.PARTS:
        known.add(part.id)
        existing = load(part.id)
        if existing is None:
            problems.append(f"{part.id}: no {path(part.id).relative_to(ROOT.parent)}")
            continue
        expected = merge(generated(part), existing)
        if dump(expected) != dump(existing):
            changed = sorted(k for k in set(expected) | set(existing) if expected.get(k) != existing.get(k))
            problems.append(f"{part.id}: out of date ({', '.join(changed)}); run tools/part_json.py --write")
        if require_authored:
            missing = [key for key in AUTHORED[:1] if not existing.get(key)]
            missing += [f"controls.{name}.{key}" for name, control in existing.get("controls", {}).items()
                        for key in AUTHORED_CONTROL if not control.get(key)]
            spec = existing.get("spec_card") or {}
            for field in ("reference_anatomy", "measurement_basis", "default_proportions",
                          "rest_pose", "reference_views", "control_invariants"):
                if not spec.get(field):
                    missing.append("spec_card." + field)
            missing += motion_problems(existing.get("motion"), part)
            if missing:
                problems.append(f"{part.id}: unwritten {', '.join(missing)}")
    for file in FOLDER.glob("*.json"):
        if file.stem not in known:
            problems.append(f"{file.name}: no such part")
    return problems
