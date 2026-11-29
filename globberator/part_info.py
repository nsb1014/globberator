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
  each control `changes`, `at_min` and `at_max`. Refreshing keeps them.
"""
import functools
import inspect
import json
import re
from pathlib import Path

from . import catalog

ROOT = Path(__file__).resolve().parent
FOLDER = ROOT / "data" / "parts"
AUTHORED = ("purpose", "limits")
AUTHORED_CONTROL = ("changes", "at_min", "at_max")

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
            "bend_limits": "one [min, max] degree range (or null) per inner joint",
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
    if part.symmetry is not None:
        info["attach"]["symmetry"] = part.symmetry
    measured = MEASURED.get(part.id, {})
    if measured.get("penetration"):
        pen = measured["penetration"]
        info["attach"]["sinks_in"] = {"fraction_of_root_radius": pen.get("default_fraction_of_root_radius"),
                                      "overlap": pen.get("overlap_regions", [])}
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
    if part.bones:
        info["hinges"] = [{"name": b["name"], "axis": _round(list(b["axis"])), "angle": b.get("angle")}
                          for b in part.bones]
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
    for key, value in generated_info.items():
        if key == "controls":
            controls = {}
            for name, ranges in value.items():
                old = existing.get("controls", {}).get(name, {})
                controls[name] = {**ranges, **{k: old.get(k, "") for k in AUTHORED_CONTROL}}
            out["controls"] = controls
        elif key != "id":
            out[key] = value
    out["limits"] = existing.get("limits", [])
    return out


def path(pid):
    return FOLDER / f"{pid}.json"


def load(pid):
    """A part's JSON, or None if it has none."""
    try:
        with path(pid).open(encoding="utf-8") as file:
            return json.load(file)
    except FileNotFoundError:
        return None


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
            if missing:
                problems.append(f"{part.id}: unwritten {', '.join(missing)}")
    for file in FOLDER.glob("*.json"):
        if file.stem not in known:
            problems.append(f"{file.name}: no such part")
    return problems
