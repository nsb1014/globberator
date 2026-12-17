"""Globberator command line.

    python3 pf.py rust <command> [args]     # the Rust engine, the default builder
    python3 pf.py <command> [args]          # Blender commands: pip install bpy numpy scipy pillow
    blender -b -P pf.py -- <command> [args]

See AGENTS.md for the build, review, handoff and export workflow. The other
commands drive Blender: the handoff stage, GLB tools and the optional Blender
builder (docs/blender-builder.md).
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
    """Render a standalone draft, or extract one selected instance to local coordinates."""
    from . import shapes
    reset()
    shape = R.load(a.input)
    if a.uid:
        r, _ = R.normalize(shape)
        item = next((i for i in r["limbs"] + r["parts"] if i["uid"] == a.uid), None)
        if item is None:
            raise ValueError("unknown instance " + a.uid)
        shape = shapes.extract(item)
    shape, warnings = shapes.normalize_shape(shape)
    objects, build_warnings = shapes.isolated(shape)
    warnings.extend(build_warnings)
    os.makedirs(a.out, exist_ok=True)
    R.save(shapes.extract(shape), os.path.join(a.out, "shape.json"))
    cam = render.setup("workbench", a.size)
    lo, hi = render.bounds(objects)
    for view in a.views.split(","):
        render.frame(cam, lo, hi, *render.view_angles(view))
        render.render(os.path.join(a.out, view + ".png"), transparent=True)
    print(json.dumps({"warnings": warnings, "out": a.out}))


def cmd_attach(a):
    from .shapes import normalize_shape
    shape, warnings = normalize_shape(R.load(a.shape))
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


def cmd_new(a):
    recipe = R.default_recipe()
    recipe["name"] = a.name
    R.save(R.normalize(recipe)[0], a.out)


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
    print(json.dumps(results, indent=2))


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
    else:
        print(text)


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
    print(json.dumps({"u": round(u, 5), "theta": round(theta, 3),
                      "surface": [round(value, 5) for value in surface["p"]],
                      "normal": [round(value, 5) for value in surface["n"]],
                      "distance": round((point - surface["p"]).length, 5)}))


def cmd_normalize(a):
    r, w = R.normalize(R.load(a.recipe))
    for x in w:
        print("warning:", x, file=sys.stderr)
    if a.out:
        R.save(r, a.out)
    else:
        print(R.to_json(r))


def cmd_apply(a):
    r, errs = ops.apply_all(R.load(a.recipe), json.load(open(a.ops)))
    for e in errs:
        print("op error:", e, file=sys.stderr)
    r, w = R.normalize(r)
    for x in w:
        print("warning:", x, file=sys.stderr)
    R.save(r, a.out)
    return 3 if errs else 0


def cmd_review(a):
    from . import provenance, review
    from .workspace_fs import Problem
    work = provenance.work_dir(a.recipe)
    try:
        work_hash = provenance.input_hash(work) if work else None
    except Problem as exc:
        print(exc, file=sys.stderr)
        return 1
    source = R.load(a.recipe)
    os.makedirs(a.out, exist_ok=True)
    path = os.path.join(a.out, "review.json")
    views = (("front", "front"), ("side", "side"), ("threequarter", "threequarter"), ("head", "side"))
    if getattr(a, "reference_view", None):
        render.view_angles(a.reference_view)
        views += (("reference", a.reference_view),)
    if getattr(a, "rear_join", False):
        views += (("rear_threequarter", "rear_threequarter"),)
    if a.accept:
        previous = R.load(path)
        if previous["recipe_hash"] != review.signature(source) or previous.get("work_hash") != work_hash:
            raise ValueError("Review inputs changed; regenerate review images")
        images = [os.path.join(a.out, name + ".png") for name in previous.get("views", [n for n, _ in views])]
        if not previous.get("renders_complete", True) or any(
            not os.path.isfile(image) or os.path.getsize(image) == 0 for image in images
        ):
            raise ValueError("Review images are missing or empty; regenerate them before accepting")
        R.save({**previous, **review.record(source, True, a.accept), "accept_command": a.argv}, path)
        return
    framing = R.load(a.framing_from)["framing"] if getattr(a, "framing_from", None) else {}
    pending = {**review.record(source, False, ""), "views": [n for n, _ in views]}
    if work:
        pending["work_hash"] = work_hash
    R.save({**pending, "renders_complete": False}, path)
    reset()
    res = build(source, "final")
    pose_at(res, None)
    pending["framing"] = {}
    pending["view_angles"] = {name: render.view_angles(view) for name, view in views}
    cam = render.setup("workbench", 640)
    render.floor(True)
    for name, view in views:
        bounds = head_bounds(res) if name == "head" else render.bounds(objs(res))
        if name in framing:
            bounds = tuple(Vector(corner) for corner in framing[name])
        pending["framing"][name] = [list(corner) for corner in bounds]
        render.frame(cam, *bounds, *render.view_angles(view))
        render.render(os.path.join(a.out, name + ".png"))
    provenance.write(a, "review", [path] + [name + ".png" for name, _ in views], pending["recipe_hash"])
    R.save(pending, path)


def require_review(a, recipe=None):
    from . import provenance, review
    path = a.review or os.path.join(os.path.dirname(a.recipe), "review.json")
    command = "pf.py review RECIPE.json --out REVIEW_DIR"
    if not os.path.isfile(path):
        raise ValueError(f"Review record missing at {path}. Run {command}, inspect the views, "
                         "then run it with --accept NOTE and pass --review REVIEW_DIR/review.json.")
    try:
        record = R.load(path)
        review.require(recipe if recipe is not None else R.load(a.recipe), record)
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
                                       a.min_edge_fraction, a.clip, strict=a.strict, surface_strain=a.surface_strain)
    Path(a.out).parent.mkdir(parents=True, exist_ok=True)
    motion = sorted(name for name in (a.expect_moving or ())
                    if report["clips"].get(name, {}).get("playback") != "moving")
    report["missing_motion"] = motion
    if motion:
        report["status"] = "needs review"
    R.save(report, a.out)
    print(json.dumps({"report": a.out, "status": report["status"], "missing_clips": report["missing_clips"],
                      "unexpected_clips": report["unexpected_clips"], "missing_motion": motion,
                      "clips": audit_summary(report)}))
    if a.strict and (report["status"] != "measured" or not report["clips"] or not report["bind"]["meshes"]
                     or report["bind"]["missing_expected"]
                     or any(m["unweighted"] for m in report["bind"]["meshes"].values())):
        return 4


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
        if "surface_strain" in c:
            out[name]["surface_peaks"] = {mesh: {kind: peak["frame"] for kind, peak in data["peaks"].items()}
                                          for mesh, data in c["surface_strain"].items() if data["peaks"]}
    return out


def cmd_look(a):
    from . import toolkit
    _open_scene(a.file)
    clip, seconds = None, 0.0
    if a.clip:
        clip, _, t = a.clip.partition("@")
        seconds = float(t or 0)
    views = ([v.strip() for v in a.views.split(";")] if ";" in a.views else
             [v.strip() for v in a.views.split(",")] if all(v.strip() in toolkit.VIEWS for v in a.views.split(","))
             else [a.views.strip()])
    if a.frames and (a.frames < 2 or not clip or "@" in a.clip):
        raise ValueError("--frames needs at least 2 frames and --clip NAME without a timestamp")
    if a.size < 16:
        raise ValueError("--size must be at least 16 pixels")
    paths = toolkit.look(a.out, views=views, clip_name=clip, seconds=seconds,
                         reference=a.ref, size=a.size, frames=a.frames)
    print(json.dumps({'renders': paths}))


def cmd_ship(a):
    from . import provenance, toolkit
    if not a.file.lower().endswith('.blend'):
        raise ValueError('ship expects an editable .blend scene')
    inputs = provenance.ship_inputs(a.file, a.source) if a.source else None
    _open_scene(a.file)
    stem = a.name or os.path.splitext(os.path.basename(a.file))[0]
    result = toolkit.ship(a.out, stem, formats=tuple(a.formats.split(",")), exact=a.exact)
    if inputs:
        provenance.write_ship(a, stem, result["paths"], inputs)
    else:
        provenance.forget_ship_outputs(a.out, stem, result["paths"])
    print(json.dumps(result))


def _open_scene(path):
    if path.lower().endswith((".glb", ".gltf")):
        bpy.ops.wm.read_factory_settings(use_empty=True)
        bpy.ops.import_scene.gltf(filepath=os.path.abspath(path))
    else:
        if not path.lower().endswith(".blend"):
            raise ValueError("look expects .blend, .glb or .gltf")
        bpy.ops.wm.open_mainfile(filepath=os.path.abspath(path), load_ui=False, use_scripts=False)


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
    report["seconds"] = round(time.time() - t, 1)
    json.dump(report, open(os.path.join(a.out, name + ".report.json"), "w"), indent=2)
    from . import provenance, review
    provenance.write(a, name, [*report["files"], name + ".report.json", name + ".recipe.json"],
                     review.signature(R.load(a.recipe)))
    print(json.dumps({"files": report["files"], "warnings": report["warnings"], "clips": report.get("clips")}))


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
    views = a.views.split(";") if ";" in a.views else a.views.split(",") if all(v in render.VIEWS for v in a.views.split(",")) else [a.views]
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
    print("RESULT " + json.dumps(results))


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
    print(json.dumps(report, indent=2))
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


def _recipe_commands(sub):
    s = sub.add_parser("new", help="start a blank Blender-builder recipe (Rust: pf rust new)",
                       description="Create a recipe for the optional Blender builder (docs/blender-builder.md). "
                                   "The format field identifies the on-disk recipe schema.")
    s.add_argument("--out", required=True)
    s.add_argument("--name", default="Creature")

    s = sub.add_parser("normalize", help="clamp a recipe into the style ranges and print warnings")
    s.add_argument("recipe")
    s.add_argument("--out")

    s = sub.add_parser("apply", help="apply a JSON array of editor operations")
    s.add_argument("recipe")
    s.add_argument("ops")
    s.add_argument("--out", required=True)

    s = sub.add_parser("surface", help="estimate body attachment coordinates from a recipe-space landmark")
    s.add_argument("recipe")
    s.add_argument("point", metavar="XYZ", type=float, nargs=3)


def _part_commands(sub):
    s = sub.add_parser("search", help="find active part families using plain language")
    s.add_argument("query", nargs="?", default="")
    s.add_argument("--limit", type=int, default=5)
    s.add_argument("--category", choices=sorted(catalog.by_category()), help="library category")
    s.add_argument("--host", help="eligible attachment host")
    s.add_argument("--function", help="required biological function")
    s.add_argument("--shape", help="silhouette keywords")

    s = sub.add_parser("describe", help="part catalog, recipe limits and operations as JSON")
    s.add_argument("--out")
    s.add_argument("--part")
    s.add_argument("--full", action="store_true")

    s = sub.add_parser("part", help="preview a local shape or extract one instance")
    s.add_argument("input")
    s.add_argument("--uid")
    s.add_argument("--out", required=True)
    s.add_argument("--size", type=int, default=384)
    s.add_argument("--views", default="front,side,threequarter")

    s = sub.add_parser("attach", help="attach a local shape to a creature")
    s.add_argument("recipe")
    s.add_argument("shape")
    s.add_argument("--out", required=True)
    s.add_argument("--on", default="body")
    s.add_argument("--u", required=True, type=float)
    s.add_argument("--theta", required=True, type=float)
    s.add_argument("--uid")
    s.add_argument("--scale", type=float, default=1.0)
    s.add_argument("--rot", type=float, nargs=3, default=[0, 0, 0])

    s = sub.add_parser("thumbs", help="render palette thumbnails")
    s.add_argument("--out", default=os.path.join(ROOT, "library", "thumbs"))
    s.add_argument("--size", type=int, default=200)
    s.add_argument("--part")

    s = sub.add_parser("library", help="export parts as standalone GLBs (default params)")
    s.add_argument("--out", required=True)
    s.add_argument("--part")


def _build_commands(sub):
    s = sub.add_parser("ship", help="export a Blender scene's skinned mesh and baked clips")
    s.add_argument("file", help="editable .blend with one armature and clips on named NLA tracks")
    s.add_argument("--out", required=True)
    s.add_argument("--name", help="output stem; defaults to the source file's stem")
    s.add_argument("--formats", default="glb,blend", help="comma-separated: glb, blend")
    s.add_argument("--source", help="authoring script under a managed workspace's work/src/ to record in provenance")
    s.add_argument("--exact", action="store_true",
                   help="write clip keys at their own times and custom properties as extras (scenes from pf glb import)")

    s = sub.add_parser("audit", help="sample a saved rig or reimport an exact GLB")
    s.add_argument("artifact")
    s.add_argument("--out", required=True)
    s.add_argument("--clip", action="append", help="measure only these clips (default: all)")
    s.add_argument("--surface-strain", action="store_true",
                   help="locate connected patches of area loss and principal stretch per mesh")
    s.add_argument("--min-edge-fraction", type=float, default=.0005, help="minimum rest edge / mesh diagonal")
    s.add_argument("--expect-clip", action="append", help="declare the exact clip inventory, one name per flag")
    s.add_argument("--expect-moving", action="append", help="clip that must move the skin (repeatable)")
    s.add_argument("--strict", action="store_true", help="exit 4 after writing the report if delivery/binding/playback checks fail; strain is diagnostic")
    s.add_argument("--expectations", help="build-local JSON keyed by clip name")
    s.add_argument("--rig-checks", help="JSON with expected bones and controlled section bends")
    s.add_argument("--frame-step", type=float, default=2.0, help="sample every N frames (default: 2; use 1 for every frame)")
    s.add_argument("--min-ratio", type=float, default=.35)
    s.add_argument("--max-ratio", type=float, default=2.)
    s.add_argument("--fps", type=int, default=30, help="timeline fps for GLB import")

    s = sub.add_parser("review", help="render assembly review views and record acceptance")
    s.add_argument("recipe")
    s.add_argument("--out", required=True)
    s.add_argument("--reference-view", help="named view or camera yaw,pitch in degrees")
    s.add_argument("--framing-from", help="reuse an earlier review.json camera bounds")
    s.add_argument("--rear-join", action="store_true", help="include rear three-quarter evidence")
    s.add_argument("--accept", metavar="INSPECTION_NOTE")

    s = sub.add_parser("build", help="export a reviewed creature (glb, fbx, usdz, obj, blend)")
    s.add_argument("--review")
    s.add_argument("recipe")
    s.add_argument("--out", required=True)
    s.add_argument("--expectations", help="build-local clip expectations JSON")
    s.add_argument("--contacts", action="store_true", help="include walk stance samples in the build report")
    _motion_options(s, terrain_clips=True)
    s.add_argument("--formats", default="glb,blend")
    s.add_argument("--no-anim", action="store_true")
    s.add_argument("--preview", action="store_true")

    s = sub.add_parser("character", help="compile a classified creature into neutral-clay assets")
    s.add_argument("brief")
    s.add_argument("--out", required=True)


def _media_commands(sub):
    s = sub.add_parser("look", help="render reference views or a clip contact sheet from an existing asset")
    s.add_argument("file", help=".blend, .glb or .gltf")
    s.add_argument("--out", required=True)
    s.add_argument("--ref", help="optional reference image for the contact sheet")
    s.add_argument("--views", default="threequarter,side,front,top", help="comma-separated names, or semicolon-separated names and yaw,pitch pairs")
    s.add_argument("--clip", help="NAME or NAME@SECONDS")
    s.add_argument("--frames", type=int, default=0, help="sample this many frames of --clip NAME")
    s.add_argument("--size", type=int, default=640, help="render width in pixels")
    s = sub.add_parser("render", help="render still views")
    s.add_argument("recipe")
    s.add_argument("--out", required=True)
    s.add_argument("--size", type=int, default=512)
    s.add_argument("--engine", default="workbench")
    s.add_argument("--preview", action="store_true")
    s.add_argument("--views", default="front,side,threequarter")
    s.add_argument("--mask", action="store_true")
    s.add_argument("--pose")
    s.add_argument("--focus")

    for name, seconds, helptext in (("animate", 4.0, "render a clip to video"),
                                    ("turntable", 6.0, "render a turntable video")):
        s = sub.add_parser(name, help=helptext)
        s.add_argument("recipe")
        s.add_argument("--out", required=True)
        s.add_argument("--size", type=int, default=420)
        s.add_argument("--engine", default="workbench")
        s.add_argument("--preview", action="store_true")
        s.add_argument("--review")
        s.add_argument("--seconds", type=float, default=seconds)
        s.add_argument("--view", default="threequarter")
        s.add_argument("--inplace", action="store_true")
        if name == "animate":
            s.add_argument("--clip", default="walk", help="e.g. walk, crawl, swim, fly, glide or reach when supported")
            _motion_options(s)

    s = sub.add_parser("renderjobs", help="batch renders for the AI fitter")
    s.add_argument("jobs")
    s.add_argument("--size", type=int, default=256)

    s = sub.add_parser("gallery", help="contact sheet of several recipes")
    s.add_argument("recipes", nargs="+")
    s.add_argument("--out", required=True)
    s.add_argument("--size", type=int, default=320)
    s.add_argument("--cols", type=int, default=0)
    s.add_argument("--view", default="threequarter")
    s.add_argument("--engine", default="workbench")
    s.add_argument("--pose")
    s.add_argument("--preview", action="store_true")


def _animation_commands(sub):
    from .animation_catalog import ARCHETYPES

    s = sub.add_parser("animations", help="select library animations for a completed creature")
    animation = s.add_subparsers(dest="animation_command", required=True)
    s = animation.add_parser("list", help="show compatibility and native binding status")
    s.add_argument("recipe", metavar="CREATURE")
    s.add_argument("--type", dest="archetype", choices=ARCHETYPES, help="inspect a specific body-plan deck")
    s = animation.add_parser("bake", help="bake selected native bindings to a new GLB")
    s.add_argument("recipe", metavar="CREATURE")
    s.add_argument("--entry", action="append", required=True)
    s.add_argument("--out", required=True)
    s.add_argument("--review")
    s.add_argument("--expectations", help="build-local clip expectations JSON")
    s.add_argument("--accept-review", action="store_true", help="export after reviewing contact or deformation findings")


def build_parser():
    ap = argparse.ArgumentParser(prog="pf", description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    for group in (_recipe_commands, _part_commands, _build_commands, _media_commands, _animation_commands):
        group(sub)
    from . import workspace
    workspace.commands(sub)
    s = sub.add_parser("test", help="run the test suite (source checkout)")
    s.add_argument("--fast", action="store_true")
    s = sub.add_parser("rust", add_help=False,
                       help="run the Rust engine, the default builder, or hand off a dense rig to Blender (pf rust --help)")
    s.add_argument("rust_args", nargs=argparse.REMAINDER)
    s = sub.add_parser("glb", add_help=False,
                       help="open a skinned GLB as an editable scene, compare GLBs (pf glb --help, docs/glb-import.md)")
    s.add_argument("glb_args", nargs=argparse.REMAINDER)
    return ap


def main(argv=None):
    argv = sys.argv[1:] if argv is None else list(argv)
    a = build_parser().parse_args(argv)
    a.argv = argv
    if a.cmd == "rust":
        from . import local_engine
        return local_engine.main(a.rust_args)
    if a.cmd == "glb":
        from . import glb_import
        return glb_import.main(a.glb_args)
    if a.cmd in ("workspace", "project"):
        from . import workspace
        return workspace.run(a)
    code = globals()["cmd_" + a.cmd](a)
    return code or 0
