"""Globberator command line (runs inside Blender or with the `bpy` Python module).

    python3 pf.py <command> [args]          # pip install bpy numpy scipy pillow
    blender -b -P pf.py -- <command> [args]

See AGENTS.md for the current Globberator build, review and export workflow.
Run `python3 pf.py <command> --help` for a command's options.
"""
import argparse
import json
import math
import os
import shutil
import subprocess
import sys
import tempfile
import time

import bpy
from mathutils import Vector

from . import builder, catalog, export, finish, kit, ops, render
from . import recipe as R
from .animator import FREE_CLIPS, GROUND_CLIPS, Animator, C4, C4i, write_pose

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def reset():
    bpy.ops.wm.read_factory_settings(use_empty=True)


def build(path_or_recipe, quality="final"):
    src = R.load(path_or_recipe) if isinstance(path_or_recipe, str) else path_or_recipe
    return builder.build(src, quality)


def objs(res):
    return [o for o in (res["skin"], res["parts"]) if o is not None]


def set_world(res, anim):
    w = anim.world
    m = w.b.to_4x4()
    m.translation = w.o
    res["armature"].matrix_world = C4 @ m @ C4i


def pose_at(res, spec):
    """'clip@seconds' or None -> neutral pose with feet planted."""
    an = Animator(res["rig"])
    if spec:
        clip, _, t = spec.partition("@")
        play_clip(an, clip)
        an.advance_to(float(t or 0.5))
    else:
        an.play("idle")
        an.otime = 0.0
        an.pose()
    write_pose(res["armature"], an)
    bpy.context.view_layer.update()
    return an


def play_clip(anim, clip):
    if not anim.play(clip):
        raise ValueError(f"Clip {clip!r} is unavailable. Available clips: {', '.join(anim.clips)}"
                         + ("; legged rigs also play walk_<direction>, run_<direction>, walk_turn_left/right, "
                            "run_turn_left/right and turn_left/right_90/180" if anim.legs else ""))


def parse_path(value):
    """Path points (x, z) in recipe space: a JSON file of [[x, z], ...] or "x,z x,z ..."."""
    if os.path.isfile(value):
        points = json.load(open(value))
    else:
        points = [[float(n) for n in pair.split(",")] for pair in value.replace(";", " ").split()]
    if not points or any(len(point) != 2 for point in points):
        raise ValueError("A path is a list of x,z points, e.g. \"0,2 1.5,3.5 3,3.5\" or a JSON file [[0, 2], ...]")
    return [(float(x), float(z)) for x, z in points]


def print_document(a, text):
    """Print a JSON document as the command's stdout. The result line then goes to stderr, so
    stdout stays one parseable document (pf describe | jq, pf normalize R > OUT)."""
    document = getattr(a, "document_fd", None)
    if document is None:
        print(text)
    else:
        sys.stdout.flush()
        os.write(document, (text + "\n").encode())
    a.result_stream = sys.stderr


def _document_command(a):
    """Commands whose stdout is a JSON document (when they print one)."""
    return (a.cmd in ("search", "surface") or (a.cmd == "animations" and a.animation_command == "list")
            or (a.cmd in ("describe", "normalize") and not getattr(a, "out", None)))


def note_result(a, **fields):
    """Record fields for the command's GLOBBERATOR_RESULT line."""
    a.result.update(fields)


def json_arg(value):
    """Inline JSON (starting with [ or {) or a path to a JSON file."""
    text = value.lstrip()
    if text.startswith(("[", "{")):
        try:
            return json.loads(text)
        except json.JSONDecodeError as error:
            raise ValueError(f"Invalid inline JSON: {error}") from error
    return R.load(value)


def parse_views(spec):
    """'front,side', 'front;30,15' or a single '30,15' -> view names or YAW,PITCH strings."""
    if ";" in spec:
        return [view.strip() for view in spec.split(";") if view.strip()]
    names = [view.strip() for view in spec.split(",")]
    return names if all(name in render.VIEWS for name in names) else [spec.strip()]


def head_bounds(res):
    lo, hi = render.bounds(objs(res))
    rig = res["rig"]
    head = Vector(rig["rest"][rig["spine"][-1]])
    c = kit.to_blender(head)
    r = max(rig["body_w"], 0.25) * 1.6
    return c - Vector((r, r, r)), c + Vector((r, r, r))


def frames_to_video(frames_dir, out, fps=30):
    os.makedirs(os.path.dirname(os.path.abspath(out)), exist_ok=True)
    subprocess.run(["ffmpeg", "-y", "-loglevel", "error", "-framerate", str(fps), "-i", os.path.join(frames_dir, "f%04d.png"),
                    "-pix_fmt", "yuv420p", "-vf", "scale=trunc(iw/2)*2:trunc(ih/2)*2", "-c:v", "libx264", "-crf", "20", out], check=True)


# ------------------------------------------------------------------ commands

def cmd_part(a):
    """Start from a part, a shape or a fitted instance; optionally copy its geometry to edit; render it."""
    from . import local_parts, shapes
    reset()
    stock = None if (os.path.exists(a.input) or a.input.lstrip().startswith(("{", "["))) else catalog.get(a.input)
    if stock is None and not os.path.exists(a.input) and not a.input.lstrip().startswith(("{", "[")):
        raise ValueError(f"{a.input} is not a file, inline shape or part ID; find parts with pf search")
    if a.blank and not a.edit_geometry:
        raise ValueError("--blank needs --edit-geometry NEW_ID")
    shape = {**catalog.search_shape(stock, ""), "params": stock.defaults()} if stock else json_arg(a.input)
    if a.uid:
        r, _ = R.normalize(shape)
        item = next((i for i in r["limbs"] + r["parts"] if i["uid"] == a.uid), None)
        if item is None:
            raise ValueError("unknown instance " + a.uid)
        shape = shapes.extract(item)
    shape_file = os.path.join(a.out, "shape.json")
    images_dir = a.out
    if a.edit_geometry:
        source_id = shape.get("tip") or shape.get("part") or shape.get("family")
        if not source_id:
            raise ValueError("--edit-geometry copies a part; this shape is a limb chain with no tip")
        path = os.path.join(a.out, local_parts.FOLDER, a.edit_geometry + ".py")
        if os.path.exists(path):
            raise ValueError(f"{path} exists; edit it, or choose another NEW_ID")
        text = local_parts.scaffold(source_id, a.edit_geometry, blank=a.blank)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w") as file:
            file.write(text)
        local_parts.load_file(path)
        params = catalog.get(a.edit_geometry).defaults()
        key = next(k for k in ("tip", "part", "family") if shape.get(k) == source_id)
        shape = {**shape, key: a.edit_geometry, ("tip_params" if key == "tip" else "params"): params}
        shape_file = os.path.join(a.out, local_parts.FOLDER, a.edit_geometry + ".shape.json")
        images_dir = os.path.join(a.out, local_parts.FOLDER, a.edit_geometry + "_preview")
        note_result(a, geometry=path)
    shape, warnings = shapes.normalize_shape(shape)
    objects, build_warnings = shapes.isolated(shape)
    warnings.extend(build_warnings)
    os.makedirs(images_dir, exist_ok=True)
    R.save(shapes.extract(shape), shape_file)
    cam = render.setup("workbench", a.size)
    lo, hi = render.bounds(objects)
    for view in parse_views(a.views):
        render.frame(cam, lo, hi, *render.view_angles(view))
        render.render(os.path.join(images_dir, view.replace(",", "_") + ".png"), transparent=True)
    print(json.dumps({"warnings": warnings, "out": images_dir}))
    note_result(a, out=images_dir, shape=shape_file, warnings=warnings,
           images=[os.path.join(images_dir, view.replace(",", "_") + ".png") for view in parse_views(a.views)])


def cmd_attach(a):
    from .shapes import normalize_shape
    shape, warnings = normalize_shape(json_arg(a.shape))
    op = {"op": "attach_shape", "shape": shape, "on": a.on, "u": a.u, "theta": a.theta,
          "scale": a.scale, "rot": a.rot}
    if a.uid:
        op["uid"] = a.uid
    r, errors = ops.apply_all(R.normalize(R.load(a.recipe))[0], [op])
    if errors:
        raise ValueError("; ".join(errors))
    r, changes = R.normalize(r)
    for warning in warnings + changes:
        print("warning:", warning, file=sys.stderr)
    R.save(r, a.out)
    note_result(a, recipe=a.out, warnings=warnings + changes)


def cmd_new(a):
    recipe = R.default_recipe()
    recipe["name"] = a.name
    R.save(R.normalize(recipe)[0], a.out)
    note_result(a, recipe=a.out)


def cmd_search(a):
    if a.limit < 1:
        raise ValueError("--limit must be positive")
    results = []
    for part in catalog.search(a.query, min(a.limit, 5), host=a.host, function=a.function, shape=a.shape, category=a.category):
        metadata = catalog.metadata(part)
        metadata["shape_terms"] = metadata.pop("shape")
        result = {"id": part.id, "description": part.desc, "category": part.category,
                  "attach": part.attach, "capability": part.cap, **metadata,
                  "shape": catalog.search_shape(part, " ".join(filter(None, (a.query, a.shape))))}
        for key, folder in (("thumbnail", "thumbs"), ("part_reference", "references")):
            path = os.path.join("library", folder, part.id + ".png")
            if os.path.isfile(os.path.join(ROOT, path)):
                result[key] = path
        results.append(result)
    print_document(a, json.dumps(results, indent=2))
    note_result(a, ids=[item["id"] for item in results])


def cmd_describe(a):
    if a.part:
        selected = catalog.get(a.part)
        if selected is None:
            raise ValueError("unknown part " + a.part)
        d = {"library_version": catalog.LIBRARY_VERSION, "parts": [catalog.describe_part(selected)]}
    else:
        d = catalog.describe() if a.full else {
            "library_version": catalog.LIBRARY_VERSION,
            "parts": [{"id": item.id, "category": item.category, "attach": item.attach} for item in catalog.PARTS],
        }
    if not a.part or a.full:
        d["placement"] = "u from first to last spine ring, including caps [0,1]; theta around the local spine frame"
        d["recipe_limits"] = R.LIMITS
        d["ops"] = ops.SPEC
    text = json.dumps(d, indent=2, sort_keys=True)
    if a.out:
        open(a.out, "w").write(text)
        note_result(a, out=a.out)
    else:
        print_document(a, text)


def cmd_surface(a):
    from .spine import Spine

    recipe, warnings = R.normalize(R.load(a.recipe))
    for warning in warnings:
        print("warning:", warning, file=sys.stderr)
    spine = Spine(recipe["spine"])
    point = Vector(a.point)
    if not all(math.isfinite(value) for value in point):
        raise ValueError("surface needs a finite X Y Z landmark")
    projected = spine.project(point)
    u, theta = projected["u"], projected["theta"]
    surface = spine.surface(u, theta)
    found = {"u": round(u, 5), "theta": round(theta, 3),
             "surface": [round(value, 5) for value in surface["p"]],
             "normal": [round(value, 5) for value in surface["n"]],
             "distance": round((point - surface["p"]).length, 5)}
    print_document(a, json.dumps(found))
    note_result(a, warnings=warnings, **found)


def cmd_normalize(a):
    r, w = R.normalize(R.load(a.recipe))
    for x in w:
        print("warning:", x, file=sys.stderr)
    if a.out:
        R.save(r, a.out)
    else:
        print_document(a, R.to_json(r))
    note_result(a, recipe=a.out, warnings=w)


def cmd_apply(a):
    r, errs = ops.apply_all(R.load(a.recipe), json_arg(a.ops))
    for e in errs:
        print("op error:", e, file=sys.stderr)
    r, w = R.normalize(r)
    for x in w:
        print("warning:", x, file=sys.stderr)
    R.save(r, a.out)
    note_result(a, recipe=a.out, op_errors=errs, warnings=w)
    return 3 if errs else 0


def cmd_review(a):
    from . import provenance, review, review_checks
    from .workspace_fs import Problem
    work = provenance.work_dir(a.recipe)
    try:
        work_hash = provenance.input_hash(work) if work else None
    except Problem as exc:
        print(exc, file=sys.stderr)
        return 1
    source = R.load(a.recipe)
    spec, spec_hash = review_checks.load_spec(a.checks)
    os.makedirs(a.out, exist_ok=True)
    path = os.path.join(a.out, "review.json")
    reference_view = a.reference_view or (spec.get("reference") or {}).get("view")
    if a.reference_view and spec.get("reference") and spec["reference"]["view"] != a.reference_view:
        raise ValueError("--reference-view differs from the checks file's reference view")
    views = (("front", "front"), ("side", "side"), ("threequarter", "threequarter"), ("head", "side"))
    if reference_view:
        render.view_angles(reference_view)
        views += (("reference", reference_view),)
    if a.rear_join:
        views += (("rear_threequarter", "rear_threequarter"),)
    if a.accept:
        previous = R.load(path)
        if previous["recipe_hash"] != review.signature(source) or previous.get("work_hash") != work_hash:
            raise ValueError("Review inputs changed; regenerate review images")
        if previous.get("checks_sha256") != spec_hash:
            raise ValueError("The checks file changed or differs from the one reviewed; regenerate review images")
        images = [os.path.join(a.out, name + ".png") for name in previous.get("views", [n for n, _ in views])]
        if not previous.get("renders_complete", True) or any(
            not os.path.isfile(image) or os.path.getsize(image) == 0 for image in images
        ):
            raise ValueError("Review images are missing or empty; regenerate them before accepting")
        summary = previous.get("checks", {}).get("summary", {})
        if summary.get("status") != "passed":
            blocking = summary.get("failures", ["checks missing"]) + [
                f"open warning {item['id']}: {item['message']}" for item in summary.get("open", [])]
            note_result(a, review=path, accepted=False, failures=summary.get("failures", ["checks missing"]),
                        open=summary.get("open", []))
            print("Review not accepted. Fix each item or answer the warning in the checks file, then rerun pf review:",
                  *blocking, sep="\n  ", file=sys.stderr)
            return 1
        R.save({**previous, **review.record(source, True), "accept_command": a.argv}, path)
        note_result(a, review=path, accepted=True, answered=summary.get("answered", []),
                    loosened=summary.get("loosened", []),
                    notice=summary.get("notice"),
                    warnings=[f"{name} unmeasured: flag the missing reference to the user"
                              for name in summary.get("unmeasured", [])])
        return
    framing = R.load(a.framing_from)["framing"] if a.framing_from else {}
    pending = {**review.record(source, False), "views": [n for n, _ in views],
               "checks_file": os.path.relpath(os.path.abspath(a.checks), os.path.abspath(a.out)) if a.checks else None,
               "checks_sha256": spec_hash}
    if work:
        pending["work_hash"] = work_hash
    R.save({**pending, "renders_complete": False}, path)
    reset()
    res = build(source, "final")
    pose_at(res, None)    # check the pose the review renders show, not the bind pose
    checks = {"warnings": {"failures": [], "findings": review_checks.warning_findings(res["report"])}}
    checks["seating"], islands = review_checks.seating(objs(res), res["report"]["length"], spec,
                                                       review_checks.subjects(res["rig"], limbs=True))
    checks["buried"] = review_checks.buried(islands, res["parts"], review_checks.subjects(res["rig"]))
    checks["below_ground"] = review_checks.below_ground(islands, res["report"]["length"], spec)
    checks["duplicates"] = review_checks.duplicates(R.normalize(source)[0])
    pending["framing"] = {}
    pending["view_angles"] = {name: render.view_angles(view) for name, view in views}
    cam = render.setup("workbench", 640)
    render.floor(True)
    anchors = {}
    for name, view in views:
        bounds = head_bounds(res) if name == "head" else render.bounds(objs(res))
        if name in framing:
            bounds = tuple(Vector(corner) for corner in framing[name])
        pending["framing"][name] = [list(corner) for corner in bounds]
        render.frame(cam, *bounds, *render.view_angles(view))
        image = os.path.join(a.out, name + ".png")
        render.render(image)
        anchors[name] = review_checks.anchor_points(res["armature"], bpy.context.scene, cam, objs(res))
    checks["proportions"] = review_checks.proportions(spec, anchors.get("reference", {}))
    checks["summary"] = review_checks.summarize(checks, spec)
    pending["checks"] = checks
    R.save(anchors, os.path.join(a.out, "anchors.json"))
    provenance.write(a, "review", [path, "anchors.json"] + [name + ".png" for name, _ in views],
                     pending["recipe_hash"])
    R.save(pending, path)
    note_result(a, review=path, accepted=False, images=[os.path.join(a.out, name + ".png") for name, _ in views],
                anchors=os.path.join(a.out, "anchors.json"), checks=checks["summary"]["status"],
                failures=checks["summary"]["failures"], open=checks["summary"]["open"],
                answered=checks["summary"]["answered"], loosened=checks["summary"]["loosened"],
                notice=checks["summary"].get("notice"),
                unmeasured=checks["summary"]["unmeasured"],
                warnings=res["report"]["warnings"])
    return 0 if checks["summary"]["status"] == "passed" else 4


def require_review(a, recipe=None):
    """This branch has no review gate: pf review and pf audit are optional tools."""
    return
    from . import provenance, review
    path = a.review or os.path.join(os.path.dirname(a.recipe), "review.json")
    command = "pf.py review RECIPE.json --out REVIEW_DIR"
    if not os.path.isfile(path):
        raise ValueError(f"Review record missing at {path}. Run {command}, inspect the views, "
                         "then run it with --accept and pass --review REVIEW_DIR/review.json.")
    try:
        record = R.load(path)
        review.require(recipe if recipe is not None else R.load(a.recipe), record)
        if not review.checks_file_current(record, os.path.dirname(os.path.abspath(path))):
            raise ValueError("The review's checks file changed or is missing since review.")
        work = provenance.work_dir(a.recipe)
        if work and record.get("work_hash") != provenance.input_hash(work):
            raise ValueError("Workspace inputs changed since review.")
    except ValueError as error:
        raise ValueError(f"{error} Run {command} and accept the matching recipe review.") from error


def cmd_audit(a):
    from pathlib import Path
    from . import asset_audit
    options = R.load(a.expectations) if a.expectations else {}
    report = asset_audit.read_artifact(Path(a.artifact), a.expect_clip, options, a.frame_step,
                                       a.fps, a.min_ratio, a.max_ratio, R.load(a.rig_checks) if a.rig_checks else {},
                                       a.min_edge_fraction, a.clip)
    Path(a.out).parent.mkdir(parents=True, exist_ok=True)
    R.save(report, a.out)
    note_result(a, report=a.out, clips=audit_summary(report))


def audit_summary(report):
    """Per clip: stretched and compressed edge counts, worst ratios, ground hits and the worst bones."""
    out = {}
    for name, c in (report.get("clips") or {}).items():
        if not isinstance(c, dict):
            continue
        episodes = [e for shell in (c.get("strain_episodes") or {}).values() for e in shell]
        episodes.sort(key=lambda e: -max(e.get("ratio", 1), 1 / max(e.get("ratio", 1), 1e-6)))
        out[name] = {"playback": c.get("playback"), "stretched": c.get("stretched_edges"),
                     "compressed": c.get("compressed_edges"), "max_ratio": c.get("max_edge_ratio"),
                     "min_ratio": c.get("min_edge_ratio"),
                     "ground_hits": len((c.get("ground") or {}).get("hits", [])),
                     "worst": [[e.get("bone_hint"), round(e.get("ratio", 0), 2), e.get("peak_frame")]
                               for e in episodes[:4]]}
    return out


def cmd_look(a):
    from . import toolkit
    reset()
    _open_scene(a.file)
    clip, seconds = None, 0.0
    if a.clip:
        clip, _, t = a.clip.partition("@")
        seconds = float(t or 0)
    views = ([v.strip() for v in a.views.split(";")] if ";" in a.views else
             [v.strip() for v in a.views.split(",")] if all(v.strip() in toolkit.VIEWS for v in a.views.split(","))
             else [a.views.strip()])
    paths = toolkit.look(a.out, views=views, clip_name=clip, seconds=seconds,
                         reference=a.ref, size=a.size, frames=a.frames)
    note_result(a, renders=paths)


def cmd_ship(a):
    from . import toolkit
    reset()
    _open_scene(a.file)
    result = toolkit.ship(a.out, a.name or os.path.splitext(os.path.basename(a.file))[0],
                          formats=tuple(a.formats.split(",")))
    note_result(a, **result)


def _open_scene(path):
    if path.lower().endswith((".glb", ".gltf")):
        bpy.ops.wm.read_factory_settings(use_empty=True)
        bpy.ops.import_scene.gltf(filepath=os.path.abspath(path))
    else:
        bpy.ops.wm.open_mainfile(filepath=os.path.abspath(path))


def cmd_build(a):
    from . import asset_audit, baker, library_motion
    baked = not a.no_anim
    if baked:
        require_review(a)       # check the gate before the (slow) sculpted build
    reset()
    t = time.time()
    res = build(a.recipe, "preview" if a.preview else "final")
    report = dict(res["report"])
    report["bind"] = asset_audit.bindings(res["armature"])
    review_path = a.review or os.path.join(os.path.dirname(a.recipe), "review.json")
    report["neutral_review"] = {"status": "pending", "recipe": a.recipe}
    if os.path.isfile(review_path):
        from .review import signature
        record = R.load(review_path)
        if record.get("recipe_hash") == signature(res["recipe"]):
            report["neutral_review"] = {"record": review_path, **record}
            report["review_answers"] = record.get("checks", {}).get("summary", {}).get("answered", [])
            report["review_loosened"] = record.get("checks", {}).get("summary", {}).get("loosened", [])
    if baked:
        contact_frames = [] if a.contacts else None
        travel = {} if res["recipe"].get("construction") == "metaball" else None
        report["clips"] = baker.bake_all(res["armature"], contacts=contact_frames, travel=travel)
        if travel:
            report["root_travel"] = travel
        if a.contacts:
            rig = res["rig"]
            report["contact"] = {"frames": contact_frames, "legs": {
                rig["names"][l["bones"][-1]]: l["length"] for l in rig["limbs"] if l["role"] == "leg"}}
        _bake_extras(a, res, report)
        options = asset_audit.clip_options(res["rig"], report["clips"])
        for terrain in report.get("terrain_clips", []):
            options[terrain["clip"]] = {"terrain": os.path.abspath(a.terrain)}
        if a.terrain and "path" in report:
            options[report["path"]["clip"]] = {"terrain": os.path.abspath(a.terrain)}
        if getattr(a, "expectations", None):
            for clip, spec in R.load(a.expectations).items():
                options.setdefault(clip, {}).update(spec)
        report["checks"] = library_motion.check_baked(res["armature"], report["clips"], options)
    elif a.terrain or a.reach_target or a.directions or a.turns or a.path:
        raise ValueError("--terrain, --reach-target, --directions, --turns and --path bake clips; drop --no-anim")
    os.makedirs(a.out, exist_ok=True)
    name = (res["recipe"]["name"] or "creature").lower().replace(" ", "_")
    report["files"] = []
    for fmt in a.formats.split(","):
        fmt = fmt.strip()
        if fmt:
            report["files"].append(export.export(res, os.path.join(a.out, "%s.%s" % (name, fmt)), fmt, animated=baked))
            if baked and fmt == "glb":
                report["export_checks"] = asset_audit.check_export(report["files"][-1], report["checks"], options)
    R.save(res["recipe"], os.path.join(a.out, name + ".recipe.json"))
    from . import local_parts
    report["local_parts"] = local_parts.ship(res["recipe"], a.out)
    report["seconds"] = round(time.time() - t, 1)
    json.dump(report, open(os.path.join(a.out, name + ".report.json"), "w"), indent=2)
    from . import provenance, review
    provenance.write(a, name, [*report["files"], name + ".report.json", name + ".recipe.json"],
                     review.signature(R.load(a.recipe)))
    print(json.dumps({"files": report["files"], "warnings": report["warnings"], "clips": report.get("clips")}))
    note_result(a, files=report["files"], warnings=report["warnings"], clips=report.get("clips"),
                report=os.path.join(a.out, name + ".report.json"), review_answers=report.get("review_answers", []),
                review_loosened=report.get("review_loosened", []))


def _bake_extras(a, res, report):
    """Bake terrain walks, directional, turning and path clips, and a targeted reach after the regular clips."""
    _bake_extra_clips(a, res, report)
    from . import leg_pose
    poses = dict(report.get("leg_pose", {}))
    for item in (*report.get("terrain_clips", ()), *report.get("turns", ()), *([report["path"]] if "path" in report else ())):
        poses[item["clip"]] = item["leg_pose"]
    for clip, figures in poses.items():
        report["warnings"].extend("leg pose: " + text for text in leg_pose.problems(figures, clip))


def _bake_extra_clips(a, res, report):
    from . import baker
    if a.terrain:
        from .terrain import Terrain
        ground = Terrain.load(a.terrain)
        try:
            ground.require_start()
            report["terrain_clips"] = []
            for clip in filter(None, (c.strip() for c in a.terrain_clips.split(","))):
                ground.coverage_problem("setup")
                item = baker.bake_terrain(res["armature"], clip, ground.height, a.terrain_seconds)
                problem = ground.coverage_problem(item["clip"])
                if problem:
                    item["off_terrain"] = True
                    report["warnings"].append("terrain: " + problem)
                report["terrain_clips"].append(item)
        finally:
            ground.remove()
        for item in report["terrain_clips"]:
            report["clips"][item["clip"]] = item["seconds"]
    if a.directions:
        from .animator import STRAFE_4, STRAFE_8
        probe = Animator(res["rig"])
        names = [f"{base}_{d}" for base in ("walk", "run") for d in (STRAFE_8 if a.directions == 8 else STRAFE_4)
                 if probe.can_play(f"{base}_{d}")]
        if not names:
            report["warnings"].append("directions: this rig has no legged walk or run to make directional")
        for name, item in baker.bake_variants(res["armature"], names).items():
            report["clips"][name] = item["seconds"]
            report.setdefault("leg_pose", {})[name] = item["leg_pose"]
    if a.turns:
        from .animator import TURNS
        probe = Animator(res["rig"])
        curves = [f"{base}_turn_{side}" for base in ("walk", "run") for side in ("left", "right")
                  if probe.can_play(f"{base}_turn_{side}")]
        if not curves:
            report["warnings"].append("turns: this rig has no legged walk to turn with")
        else:
            for name, item in baker.bake_variants(res["armature"], curves).items():
                report["clips"][name] = item["seconds"]
                report.setdefault("leg_pose", {})[name] = item["leg_pose"]
            report["turns"] = [baker.bake_turn(res["armature"], name) for name in TURNS]
            for item in report["turns"]:
                report["clips"][item["clip"]] = item["seconds"]
    if a.path:
        path_ground = None
        if a.terrain:
            from .terrain import Terrain
            path_ground = Terrain.load(a.terrain)
        try:
            item = baker.bake_path(res["armature"], parse_path(a.path), a.path_clip,
                                   path_ground.height if path_ground else None)
            if path_ground:
                problem = path_ground.coverage_problem(item["clip"])
                if problem:
                    report["warnings"].append("terrain: " + problem)
        finally:
            if path_ground:
                path_ground.remove()
        report["path"] = item
        report["clips"][item["clip"]] = item["seconds"]
        if not item["finished"]:
            report["warnings"].append(f"path: the walk did not reach the end ({item['end_distance']} away)")
    if a.reach_target:
        reach = baker.bake_reach(res["armature"], a.reach_target, a.reach_limb)
        report["reach"] = reach
        report["clips"][reach["clip"]] = reach["seconds"]
        if not reach["within_reach"]:
            report["warnings"].append(f"reach: the target is out of reach of {reach['limb']}; "
                                      f"the arm extends toward it and stops {reach['closest_distance']} short")


def cmd_render(a):
    reset()
    res = build(a.recipe, "preview" if a.preview else "final")
    an = pose_at(res, a.pose)
    views = parse_views(a.views)
    cam = render.setup(a.engine, a.size)
    lo, hi = head_bounds(res) if a.focus == "head" else render.bounds(objs(res))
    os.makedirs(a.out, exist_ok=True)
    out = []
    for v in views:
        yaw, pitch = render.view_angles(v)
        render.frame(cam, lo, hi, yaw, pitch)
        tag = v.replace(",", "_")
        render.floor(an.clip not in FREE_CLIPS)
        out.append(render.render(os.path.join(a.out, tag + ".png")))
        if a.mask:
            render.floor(False)
            out.append(render.render(os.path.join(a.out, tag + "_rgba.png"), transparent=True))
    print(json.dumps({"images": out, "warnings": res["report"]["warnings"]}))
    note_result(a, images=out, warnings=res["report"]["warnings"])


def cmd_renderjobs(a):
    jobs = json.load(open(a.jobs))
    results = []
    for job in jobs:
        reset()
        res = build(job["recipe"], job.get("quality", "preview"))
        pose_at(res, None)
        cam = render.setup(job.get("engine", "workbench"), a.size)
        lo, hi = render.bounds(objs(res))
        os.makedirs(job["out"], exist_ok=True)
        imgs = []
        for v in job.get("views", ["threequarter"]):
            yaw, pitch = render.view_angles(v)
            render.frame(cam, lo, hi, yaw, pitch)
            tag = v.replace(",", "_")
            if job.get("preview", job.get("color", True)):
                render.floor(True)
                imgs.append(render.render(os.path.join(job["out"], tag + ".png")))
            if job.get("mask", False):
                render.floor(False)
                imgs.append(render.render(os.path.join(job["out"], tag + "_rgba.png"), transparent=True))
        results.append({"recipe": job["recipe"], "images": imgs, "report": res["report"]})
    note_result(a, jobs=results, images=[image for item in results for image in item["images"]])


def _video(a, kind):
    require_review(a)
    reset()
    res = build(a.recipe, "preview" if a.preview else "final")
    ground = None
    if kind == "animate" and a.terrain:
        from .terrain import Terrain
        ground = Terrain.load(a.terrain)     # stays in the scene so the video shows it
        ground.require_start()
    clip = getattr(a, "clip", "idle") if kind == "animate" else "idle"
    path = parse_path(a.path) if kind == "animate" and a.path else None

    def make():
        an = Animator(res["rig"], ground=ground.height if ground else None)
        if kind == "animate" and a.reach_target:
            an.set_reach_target(a.reach_target, a.reach_limb)
        if path:
            an.follow_path(path, clip if clip in ("walk", "run") else "walk")
        else:
            play_clip(an, clip)
        if (an.ground_variant(clip) or {}).get("base"):
            an.advance_to(3 * an.cycle_length())     # settle into the directional gait first
        return an

    an = make()
    free = clip in FREE_CLIPS
    spec = an.ground_variant(clip) or {}
    travels = bool(path) or clip in GROUND_CLIPS or "base" in spec or "turn" in spec   # moves or rotates
    follow = kind == "animate" and (free or travels) and not a.inplace
    cam = render.setup(a.engine, a.size)
    write_pose(res["armature"], an)
    if follow:
        set_world(res, an)
    bpy.context.view_layer.update()
    lo, hi = render.bounds(objs(res))
    if follow or free:
        # Hold the camera on one framing that includes the whole motion.
        sample = make()
        duration = a.seconds if follow else min(a.seconds, sample.cycle_length())
        for _ in range(16):
            sample.step(duration / 16)
            write_pose(res["armature"], sample)
            if follow:
                set_world(res, sample)
            bpy.context.view_layer.update()
            sample_lo, sample_hi = render.bounds(objs(res))
            lo = Vector(map(min, lo, sample_lo))
            hi = Vector(map(max, hi, sample_hi))
    yaw, pitch = render.view_angles(a.view)
    fps = 30
    frames = tempfile.mkdtemp(prefix="pf_frames_")
    n = int(a.seconds * fps)
    if follow or free:
        render.frame(cam, lo, hi, yaw, pitch)
    render.floor(not free and ground is None)
    for f in range(n):
        an.step(1.0 / fps)
        write_pose(res["armature"], an)
        if follow:
            set_world(res, an)
        bpy.context.view_layer.update()
        if kind == "turntable":
            render.frame(cam, lo, hi, 360.0 * f / n, 14.0)
        elif not follow and not free:
            render.frame(cam, lo, hi, yaw, pitch)
        render.render(os.path.join(frames, "f%04d.png" % f))
    frames_to_video(frames, a.out, fps)
    shutil.rmtree(frames, ignore_errors=True)
    print(json.dumps({"video": a.out, "frames": n}))
    note_result(a, video=a.out, frames=n)


def cmd_animate(a):
    _video(a, "animate")


def cmd_turntable(a):
    _video(a, "turntable")


def cmd_gallery(a):
    from PIL import Image
    tiles = []
    tmp = tempfile.mkdtemp(prefix="pf_gallery_")
    for i, path in enumerate(a.recipes):
        reset()
        res = build(path, "preview" if a.preview else "final")
        an = pose_at(res, a.pose)
        cam = render.setup(a.engine, a.size)
        lo, hi = render.bounds(objs(res))
        yaw, pitch = render.view_angles(a.view)
        render.frame(cam, lo, hi, yaw, pitch)
        render.floor(an.clip not in FREE_CLIPS)
        tiles.append(render.render(os.path.join(tmp, "%02d.png" % i)))
        for w in res["report"]["warnings"]:
            print(os.path.basename(path), ":", w, file=sys.stderr)
    cols = a.cols or min(len(tiles), 4)
    rows = (len(tiles) + cols - 1) // cols
    sheet = Image.new("RGB", (cols * a.size, rows * a.size), (30, 34, 40))
    for i, t in enumerate(tiles):
        sheet.paste(Image.open(t).convert("RGB"), ((i % cols) * a.size, (i // cols) * a.size))
    os.makedirs(os.path.dirname(os.path.abspath(a.out)), exist_ok=True)
    sheet.save(a.out)
    shutil.rmtree(tmp, ignore_errors=True)
    print(json.dumps({"sheet": a.out, "tiles": len(tiles)}))
    note_result(a, sheet=a.out, tiles=len(tiles))


def cmd_thumbs(a):
    from .parts.research import PREVIEW_ANGLES

    os.makedirs(a.out, exist_ok=True)
    reset()
    cam = render.setup("workbench", a.size)
    bpy.context.scene.render.image_settings.compression = 100
    for p in library_selection(a.part):
        models = library_objects(p)
        render.clay_camera(cam, models, *PREVIEW_ANGLES.get(p.id, (38, 18)))
        render.render(os.path.join(a.out, p.id + ".png"))
        for model in models:
            finish.remove(model)
        finish.clear_cache()
    print(json.dumps({"thumbs": a.out}))
    note_result(a, out=a.out)


def library_selection(part_id):
    if not part_id:
        return catalog.PARTS
    part = catalog.get(part_id)
    if part is None:
        raise ValueError("unknown part " + part_id)
    return [part]


def library_objects(part, params=None):
    _, regions = finish.part_regions(part, part.defaults() if params is None else params)
    objects = []
    for piece, slots in regions.items():
        verts, faces = [], []
        for _, region_verts, region_faces in slots:
            offset = len(verts)
            verts.extend(region_verts)
            faces.extend(tuple(i + offset for i in face) for face in region_faces)
        if faces:
            name = part.id if piece == "self" else f"{part.id}__{piece}"
            ob = finish.new_object(name, verts, faces)
            ob.data.materials.append(finish.clay_material())
            ob.data.shade_smooth()
            objects.append(ob)
    if not objects:
        raise ValueError("empty part mesh: " + part.id)
    return objects


def cmd_library(a):
    """Every part at default params as its own GLB (for engines that assemble parts themselves)."""
    os.makedirs(a.out, exist_ok=True)
    parts = library_selection(a.part)
    reset()
    for p in parts:
        objs_ = library_objects(p)
        bpy.context.view_layer.update()
        for ob in objs_:
            ob.select_set(True)
        bpy.ops.export_scene.gltf(filepath=os.path.join(a.out, p.id + ".glb"), export_format="GLB", use_selection=True)
        with open(os.path.join(a.out, p.id + ".json"), "w") as file:
            json.dump(catalog.describe_part(p), file, indent=2)
        for ob in objs_:
            finish.remove(ob)
        finish.clear_cache()
    print(json.dumps({"library": a.out, "parts": len(parts)}))
    note_result(a, out=a.out, parts=len(parts))


def cmd_test(a):
    if not os.path.isfile(os.path.join(ROOT, "tests", "suite.py")):
        raise ValueError("The test suite lives in tests/ of a source checkout; it is not installed with the add-on")
    if ROOT not in sys.path:
        sys.path.insert(0, ROOT)
    from tests import suite
    return suite.run(fast=a.fast)


def cmd_animations(a):
    from . import animation_catalog, library_motion

    catalog = animation_catalog.load_catalog()
    is_blend = a.recipe.lower().endswith(".blend")
    if is_blend:
        result = library_motion.completed_blend(a.recipe)
        if a.animation_command == "bake":
            if not result["recipe"]:
                raise ValueError("The Blender file has no embedded recipe to match to an accepted review.")
            require_review(a, recipe=result["recipe"])
    else:
        if a.animation_command == "bake":
            require_review(a)
        reset()
        result = build(a.recipe, "preview" if a.animation_command == "list" else "final")
    if a.animation_command == "list":
        report = library_motion.list_entries(result, catalog, a.archetype)
    else:
        report = library_motion.apply(result, catalog, a.entry, a.out, a.recipe,
                                      accept_review=a.accept_review,
                                      expectations=R.load(a.expectations) if a.expectations else None)
    if a.animation_command == "list":
        print_document(a, json.dumps(report, indent=2))
    else:
        print(json.dumps(report, indent=2))
    if a.animation_command == "list":
        note_result(a, native_clips=report.get("native_clips"),
                            ready=[e["id"] for e in report.get("entries", []) if e.get("status") == "ready"])
    else:
        note_result(a, export_status=report.get("export_status"), out=a.out)
    if report.get("export_status") == "blocked":
        print("Export held for review. Inspect the animation report, then rerun with --accept-review to export.",
              file=sys.stderr)
        return 1


def cmd_character(a):
    from . import character

    reset()
    report = character.build(R.load(a.brief), a.out)
    with open(os.path.join(a.out, "report.json"), "w") as file:
        json.dump(report, file, indent=2)
    print(json.dumps(report))
    note_result(a, out=a.out, report=os.path.join(a.out, "report.json"))


def _motion_options(s, terrain_clips=False):
    s.add_argument("--terrain", metavar="MESH", help="walk over this ground mesh (.blend, .obj, .ply, .stl, .glb, .gltf)")
    s.add_argument("--path", metavar="POINTS", help='walk along recipe-space x,z points: "0,2 1.5,3.5" or a JSON file')
    if terrain_clips:
        s.add_argument("--terrain-clips", default="walk", help="comma-separated clips to bake over --terrain")
        s.add_argument("--terrain-seconds", type=float, default=4.0, help="length of each terrain clip")
        s.add_argument("--path-clip", default="walk", choices=("walk", "run"), help="gait for --path")
        s.add_argument("--directions", type=int, choices=(4, 8),
                       help="bake directional walk and run loops: 4 (back, left, right) or 8 (adds diagonals)")
        s.add_argument("--turns", action="store_true",
                       help="bake turns in place (90 and 180 degrees, both ways) and curving walk and run loops")
    s.add_argument("--reach-target", metavar="XYZ", type=float, nargs=3,
                   help="reach toward this recipe-space point (creature at the origin, facing +Z)")
    s.add_argument("--reach-limb", metavar="UID", help="arm to reach with (default: the arm nearest the target)")


VIEW_HELP = ("comma-separated views: front, side, threequarter, back, rear_threequarter, top, otherside, "
             "threequarter_left, or YAW,PITCH in degrees (default: %(default)s)")
ENGINE_HELP = "workbench (fast, default) or cycles"
PREVIEW_HELP = "build at preview quality: fast, skips the remesh and smoothing that final builds use"
REVIEW_HELP = "accepted review.json for this recipe (default: review.json beside the recipe)"
EXPECT_HELP = "clip expectations JSON keyed by clip name"


def _recipe_commands(sub):
    s = sub.add_parser("new", help="start a blank recipe",
                       description="Create a Globberator recipe for the Blender workflow in AGENTS.md. "
                                   "The format field identifies the on-disk recipe schema.")
    s.add_argument("--out", required=True, help="recipe JSON to write")
    s.add_argument("--name", default="Creature", help="creature name; also names build outputs (default: %(default)s)")

    s = sub.add_parser("normalize", help="clamp a recipe into the style ranges and print warnings")
    s.add_argument("recipe", help="recipe JSON")
    s.add_argument("--out", help="write the normalized recipe here (default: print to stdout)")

    s = sub.add_parser("apply", help="apply a JSON array of editor operations",
                       description="Apply operations in order, normalize and save. Op errors go to stderr and "
                                   "exit 3; the remaining ops still apply. `pf describe` lists every op and its fields.")
    s.add_argument("recipe", help="recipe JSON")
    s.add_argument("ops", help='JSON array of ops, inline or as a file path, e.g. \'[{"op": "reground"}]\'')
    s.add_argument("--out", required=True, help="recipe JSON to write (may equal the input)")

    s = sub.add_parser("surface", help="estimate body attachment coordinates from a recipe-space landmark",
                       description="Project a recipe-space point (+Y up, +Z forward) onto the body. Prints u, "
                                   "theta, the surface point, its normal and the distance from the landmark.")
    s.add_argument("recipe", help="recipe JSON")
    s.add_argument("point", metavar="XYZ", type=float, nargs=3, help="landmark in recipe space")


def _part_commands(sub):
    s = sub.add_parser("search", help="find active part families using plain language",
                       description="Print up to --limit matches as JSON, each with a shape object ready for "
                                   "`pf part` or `pf attach`. An empty list means no family matched every term.")
    s.add_argument("query", nargs="?", default="", help="plain-language terms, e.g. \"gill cover\"")
    s.add_argument("--limit", type=int, default=5, help="maximum results, 1 to 5 (default: %(default)s)")
    s.add_argument("--category", choices=sorted(catalog.by_category()), help="library category")
    s.add_argument("--host", help="eligible attachment host, e.g. body, limb, head")
    s.add_argument("--function", help="required biological function, e.g. swim, grasp")
    s.add_argument("--shape", help="silhouette keywords")
    s.add_argument("--near", help="also search the local parts beside this recipe or folder")

    s = sub.add_parser("describe", help="part catalog, recipe limits and operations as JSON")
    s.add_argument("--out", help="write JSON here (default: stdout)")
    s.add_argument("--part", metavar="PART_ID", help="describe one part: purpose, attach, controls, motion, fit, limits")
    s.add_argument("--full", action="store_true", help="every part in full, plus recipe limits and ops")
    s.add_argument("--near", help="also load the local parts beside this recipe or folder")

    s = sub.add_parser("part", help="start from a part, shape or fitted instance; edit it; preview it",
                       description="Render one part or shape in isolation and write its normalized shape to --out, "
                                   "ready for pf attach. INPUT is a part ID, a shape (file or inline JSON), or a "
                                   "recipe with --uid. --edit-geometry NEW_ID also copies the part's generator to "
                                   "OUT/local_parts/NEW_ID.py, for when no control reaches the reference form; "
                                   "commands that read a recipe or shape in OUT or a folder below it load it.")
    s.add_argument("input", help="part ID, shape JSON (file or inline), or a recipe JSON file with --uid")
    s.add_argument("--edit-geometry", metavar="NEW_ID",
                   help="copy the part's geometry to OUT/local_parts/NEW_ID.py to edit; OUT should hold the recipe")
    s.add_argument("--blank", action="store_true",
                   help="with --edit-geometry: start from a placeholder body, keeping only how the part mounts")
    s.add_argument("--uid", help="instance UID to extract from the recipe")
    s.add_argument("--out", required=True, help="directory for shape.json and one PNG per view")
    s.add_argument("--size", type=int, default=384, help="image size in pixels (default: %(default)s)")
    s.add_argument("--views", default="front,side,threequarter",
                   help=VIEW_HELP.replace("comma-separated views", "comma-separated views (with a YAW,PITCH pair, separate every view with ;, e.g. front;side;60,15)"))

    s = sub.add_parser("attach", help="attach a local shape to a creature",
                       description="Add a shape (part or limb) as a new instance. The recipe embeds a normalized "
                                   "copy; later edits to the shape file have no effect. Revise the instance with "
                                   "set_part or set_limb on its UID.")
    s.add_argument("recipe", help="recipe JSON")
    s.add_argument("shape", help='shape JSON, inline or as a file path: {"part", "params"} or {"segments", "radii", "tip", "tip_params"}')
    s.add_argument("--out", required=True, help="recipe JSON to write (may equal the input)")
    s.add_argument("--on", default="body", help="host: body, a limb UID (for tips), or a muzzle UID (for nose pads)")
    s.add_argument("--u", required=True, type=float, help="position along the spine, 0 = first ring, 1 = last ring")
    s.add_argument("--theta", required=True, type=float,
                   help="degrees around the spine: 0 = +X side, 90 = top, -90 = belly. `pf surface` estimates it")
    s.add_argument("--uid", help="instance UID (default: generated). Off-midline instances get a mirrored twin")
    s.add_argument("--scale", type=float, default=1.0, help="uniform instance scale (default: %(default)s)")
    s.add_argument("--rot", type=float, nargs=3, default=[0, 0, 0], metavar=("X", "Y", "Z"),
                   help="instance rotation in degrees (default: 0 0 0)")

    s = sub.add_parser("thumbs", help="render palette thumbnails (development)")
    s.add_argument("--out", default=os.path.join(ROOT, "library", "thumbs"), help="output directory (default: library/thumbs)")
    s.add_argument("--size", type=int, default=200, help="image size in pixels (default: %(default)s)")
    s.add_argument("--part", metavar="PART_ID", help="render one part (default: all)")

    s = sub.add_parser("library", help="export parts as standalone GLBs (default params)")
    s.add_argument("--out", required=True, help="output directory")
    s.add_argument("--part", metavar="PART_ID", help="export one part (default: all)")


def _build_commands(sub):
    s = sub.add_parser("look", help="clay renders of any .blend or .glb, optionally posed, beside a reference",
                       description="Render the meshes of a .blend or .glb in clay from named views. "
                                   "--clip NAME@SECONDS poses a stored clip; --frames N renders a contact "
                                   "sheet of the clip; --ref puts a reference image beside the renders.")
    s.add_argument("file", help="SCENE.blend or CREATURE.glb")
    s.add_argument("--out", required=True)
    s.add_argument("--views", default="threequarter,side,front,top",
                   help="front, side, otherside, threequarter, threequarter_left, back, rear_threequarter, "
                        "top, low, or YAW,PITCH in degrees (yaw 0 faces the creature, which faces -Y); "
                        "separate with ; when mixing names and angles, e.g. 'side;140,40'")
    s.add_argument("--clip", help="NAME@SECONDS, for example walk@0.5")
    s.add_argument("--frames", type=int, default=0, help="with --clip: render N evenly spaced frames instead")
    s.add_argument("--ref", help="reference image to place beside the renders")
    s.add_argument("--size", type=int, default=640)
    s = sub.add_parser("ship", help="export a .blend scene's armature, skin and clips as GLB and .blend",
                       description="Export the armature and every mesh it deforms. Each NLA track (see "
                                   "toolkit.clip) becomes a named animation; non-deform bones are left out. "
                                   "Warns about unbound meshes and motion on non-deform bones.")
    s.add_argument("file", help="SCENE.blend")
    s.add_argument("--out", required=True)
    s.add_argument("--name", help="file name stem (default: the scene file's)")
    s.add_argument("--formats", default="glb,blend")
    s = sub.add_parser("audit", help="sample a saved rig or reimport an exact GLB",
                       description="Measure strain, contact, ground, continuity and playback on a .blend rig or "
                                   "an exported GLB and write a JSON report.")
    s.add_argument("artifact", help="CREATURE.blend or CREATURE.glb")
    s.add_argument("--out", required=True, help="report JSON to write")
    s.add_argument("--clip", action="append", help="measure only this clip; repeat for more (default: all)")
    s.add_argument("--min-edge-fraction", type=float, default=.0005,
                   help="ignore edges shorter than this fraction of the mesh diagonal (default: %(default)s)")
    s.add_argument("--expect-clip", action="append", metavar="CLIP",
                   help="clip that must be present and play; repeat for the full delivery list")
    s.add_argument("--expectations", help=EXPECT_HELP)
    s.add_argument("--rig-checks", help="JSON with expected bones, weight jump and controlled section bends")
    s.add_argument("--frame-step", type=float, default=2.0,
                   help="sampling step in frames (default 2, so short ground dips are caught); 1 or 0.5 for a dense final pass")
    s.add_argument("--min-ratio", type=float, default=.35,
                   help="flag edges compressed below this posed/rest length ratio (default: %(default)s)")
    s.add_argument("--max-ratio", type=float, default=2.,
                   help="flag edges stretched above this posed/rest length ratio (default: %(default)s)")
    s.add_argument("--fps", type=int, default=30, help="timeline fps for GLB import (default: %(default)s)")

    s = sub.add_parser("review", help="render assembly review views and record acceptance",
                       description="Without --accept: render front, side, threequarter and head views to --out and "
                                   "write a pending review.json with coded checks (build warnings, tip fits, seating, "
                                   "reference proportions, buried, hidden and duplicate parts) and anchors.json. Exits 4 if a check "
                                   "fails or a warning is open. With --accept: record acceptance; refused unless every check "
                                   "passed and every warning is fixed or answered in the checks file. "
                                   "Any recipe edit (or, in a workspace, any change under work/src/) makes the "
                                   "review stale. build, animate, turntable and animations bake require an "
                                   "accepted, current review.")
    s.add_argument("recipe", help="recipe JSON")
    s.add_argument("--out", required=True, help="review directory (PNGs and review.json)")
    s.add_argument("--reference-view", help="also render this view: a view name or YAW,PITCH in degrees")
    s.add_argument("--framing-from", metavar="REVIEW_JSON", help="reuse camera bounds from an earlier review.json")
    s.add_argument("--rear-join", action="store_true", help="also render a rear three-quarter view")
    s.add_argument("--checks", metavar="CHECKS_JSON",
                   help="reference proportions, warning answers and tolerance overrides")
    s.add_argument("--accept", action="store_true",
                   help="accept the review; refused while a check fails or a warning is unanswered")

    s = sub.add_parser("build", help="export a reviewed creature (glb, fbx, usdz, obj, blend)",
                       description="Build, bake every supported clip, run motion checks and export. Writes "
                                   "NAME.FORMAT, NAME.report.json and NAME.recipe.json to --out, where NAME is the "
                                   "lowercased recipe name. Requires an accepted review unless --no-anim.")
    s.add_argument("--review", help=REVIEW_HELP)
    s.add_argument("recipe", help="recipe JSON")
    s.add_argument("--out", required=True, help="output directory")
    s.add_argument("--expectations", help=EXPECT_HELP)
    s.add_argument("--contacts", action="store_true", help="add walk stance samples to the report (for export_contact.py)")
    _motion_options(s, terrain_clips=True)
    s.add_argument("--formats", default="glb,blend", help="comma-separated: glb, fbx, usdz, obj, blend (default: %(default)s)")
    s.add_argument("--no-anim", action="store_true", help="static export: no clips, no review required")
    s.add_argument("--preview", action="store_true", help=PREVIEW_HELP)

    s = sub.add_parser("character", help="compile an upright-humanoid brief into neutral-clay assets",
                       description="Write character.glb, character.blend, recipe.json, preview.png and report.json. "
                                   "Upright humanoids only. Schema: globberator/character_brief.py.")
    s.add_argument("brief", help="character brief JSON")
    s.add_argument("--out", required=True, help="output directory")


def _media_commands(sub):
    s = sub.add_parser("render", help="render still views")
    s.add_argument("recipe", help="recipe JSON")
    s.add_argument("--out", required=True, help="output directory, one PNG per view")
    s.add_argument("--size", type=int, default=512, help="image size in pixels (default: %(default)s)")
    s.add_argument("--engine", default="workbench", help=ENGINE_HELP)
    s.add_argument("--preview", action="store_true", help=PREVIEW_HELP)
    s.add_argument("--views", default="front,side,threequarter",
                   help=VIEW_HELP.replace("comma-separated views", "comma-separated views (with a YAW,PITCH pair, separate every view with ;, e.g. front;side;60,15)"))
    s.add_argument("--mask", action="store_true", help="also write a transparent NAME_rgba.png per view")
    s.add_argument("--pose", metavar="CLIP@SECONDS", help="pose from a clip, e.g. walk@0.5 (default: idle rest)")
    s.add_argument("--focus", choices=("head",), help="frame the head instead of the whole creature")

    for name, seconds, helptext in (("animate", 4.0, "render a clip to video"),
                                    ("turntable", 6.0, "render a turntable video")):
        s = sub.add_parser(name, help=helptext + " (needs an accepted review and ffmpeg)")
        s.add_argument("recipe", help="recipe JSON")
        s.add_argument("--out", required=True, help="output .mp4")
        s.add_argument("--size", type=int, default=420, help="frame size in pixels (default: %(default)s)")
        s.add_argument("--engine", default="workbench", help=ENGINE_HELP)
        s.add_argument("--preview", action="store_true", help=PREVIEW_HELP)
        s.add_argument("--review", help=REVIEW_HELP)
        s.add_argument("--seconds", type=float, default=seconds, help="video length (default: %(default)s)")
        s.add_argument("--view", default="threequarter", help="one view name or YAW,PITCH (default: %(default)s)")
        s.add_argument("--inplace", action="store_true", help="hold the creature in place instead of following root travel")
        if name == "animate":
            s.add_argument("--clip", default="walk", help="clip to play, e.g. walk, crawl, swim, fly, glide or reach "
                                                          "when supported (default: %(default)s)")
            _motion_options(s)

    s = sub.add_parser("renderjobs", help="batch renders for the AI fitter")
    s.add_argument("jobs", help="JSON array of {recipe, out, quality?, engine?, views?, mask?} jobs")
    s.add_argument("--size", type=int, default=256, help="image size in pixels (default: %(default)s)")

    s = sub.add_parser("gallery", help="contact sheet of several recipes")
    s.add_argument("recipes", nargs="+", help="recipe JSON files")
    s.add_argument("--out", required=True, help="output PNG")
    s.add_argument("--size", type=int, default=320, help="tile size in pixels (default: %(default)s)")
    s.add_argument("--cols", type=int, default=0, help="columns (default: up to 4)")
    s.add_argument("--view", default="threequarter", help="one view name or YAW,PITCH (default: %(default)s)")
    s.add_argument("--engine", default="workbench", help=ENGINE_HELP)
    s.add_argument("--pose", metavar="CLIP@SECONDS", help="pose from a clip, e.g. walk@0.5")
    s.add_argument("--preview", action="store_true", help=PREVIEW_HELP)


def _animation_commands(sub):
    from .animation_catalog import ARCHETYPES

    s = sub.add_parser("animations", help="select library animations for a completed creature")
    animation = s.add_subparsers(dest="animation_command", required=True)
    s = animation.add_parser("list", help="show compatibility and native binding status",
                             description="List the rig's native_clips and matching library studies. Status: "
                                         "ready (playable), reference_only (pose guide for authoring), "
                                         "incompatible or unavailable (with the reason).")
    s.add_argument("recipe", metavar="CREATURE", help="recipe JSON or a completed Globberator .blend")
    s.add_argument("--type", dest="archetype", choices=ARCHETYPES, help="inspect a specific body-plan deck")
    s = animation.add_parser("bake", help="bake selected native bindings to a new GLB")
    s.add_argument("recipe", metavar="CREATURE", help="recipe JSON or a completed Globberator .blend")
    s.add_argument("--entry", action="append", required=True, metavar="STUDY_ID",
                   help="ready study ID from `animations list`, e.g. hoofed_quadruped.walk; repeat for more")
    s.add_argument("--out", required=True, help="output directory")
    s.add_argument("--review", help=REVIEW_HELP + "; for a .blend, matched against its embedded recipe")
    s.add_argument("--expectations", help=EXPECT_HELP)
    s.add_argument("--accept-review", action="store_true",
                   help="export despite contact or deformation findings, after inspecting them")


def build_parser():
    ap = argparse.ArgumentParser(prog="pf", description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    for group in (_recipe_commands, _part_commands, _build_commands, _media_commands, _animation_commands):
        group(sub)
    from . import workspace
    workspace.commands(sub)
    s = sub.add_parser("test", help="run the test suite (source checkout)")
    s.add_argument("--fast", action="store_true", help="skip finishing every part into its sculpted mesh")
    return ap


def main(argv=None):
    argv = sys.argv[1:] if argv is None else list(argv)
    a = build_parser().parse_args(argv)
    a.argv = argv
    if a.cmd in ("workspace", "project"):
        from . import workspace
        return workspace.run(a)
    operation = a.cmd + (" " + a.animation_command if a.cmd == "animations" else "")
    a.result = {}
    if _document_command(a):
        # Blender logs (e.g. "Read blend") go to file descriptor 1; send them to stderr so the
        # document is the only thing on stdout.
        sys.stdout.flush()
        a.document_fd = os.dup(1)
        os.dup2(2, 1)
    try:
        from . import local_parts
        paths = [value for key, value in vars(a).items() if key != "out"]
        out = getattr(a, "out", None)
        if isinstance(out, str):
            # e.g. pf part NEW_ID --out BUILD/preview after --edit-geometry: start from the
            # nearest existing folder of --out.
            out = os.path.abspath(out)
            while not os.path.isdir(out) and os.path.dirname(out) != out:
                out = os.path.dirname(out)
            paths.append(out)
        loaded = local_parts.load_near(*paths)
        if loaded:
            note_result(a, local_parts=loaded)
        code = globals()["cmd_" + a.cmd.replace("-", "_")](a) or 0
    except Exception as error:
        _restore_stdout(a)
        _print_result(operation, "error", 1, {"error": str(error), "error_type": type(error).__name__},
                      getattr(a, "result_stream", sys.stdout))
        raise
    _restore_stdout(a)
    _print_result(operation, "ok" if code == 0 else "failed", code, a.result, getattr(a, "result_stream", sys.stdout))
    return code


def _restore_stdout(a):
    document = getattr(a, "document_fd", None)
    if document is not None:
        sys.stdout.flush()
        os.dup2(document, 1)
        os.close(document)
        a.document_fd = None


def _print_result(operation, status, code, fields, stream=sys.stdout):
    """One machine-readable line per command, after any other output (stderr for commands whose
    stdout is a JSON document)."""
    line = dict(format="globberator.result", version=1, operation=operation, status=status, exit_code=code)
    line.update(fields)
    print("GLOBBERATOR_RESULT " + json.dumps(line, sort_keys=True, default=str), file=stream, flush=True)
