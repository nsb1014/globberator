"""Select storyboard entries for a completed creature and bake native bindings."""
from collections import Counter
import json
from pathlib import Path
import re
from tempfile import TemporaryDirectory

import bpy

from . import asset_audit, baker, deformation, export, file_format
from .animator import GROUND_CLIPS, IDLE_LOOP, MOTION_CAPABILITIES, Animator, _paddles
from .character import _verify_glb


def completed_blend(path):
    """Load one completed Globberator creature, preserving its rig and mesh data."""
    bpy.ops.wm.open_mainfile(filepath=str(Path(path).resolve()), load_ui=False, use_scripts=False)
    scene = bpy.context.scene
    rigs = [obj for obj in scene.objects if obj.type == "ARMATURE" and file_format.ARMATURE_RIG in obj]
    if len(rigs) != 1:
        raise ValueError("Expected one completed Globberator armature in the Blender file")
    arm = rigs[0]
    meshes = [obj for obj in scene.objects if obj.type == "MESH"
              and any(mod.type == "ARMATURE" and mod.object == arm for mod in obj.modifiers)]
    if not 1 <= len(meshes) <= 2 or any(obj.parent != arm for obj in meshes):
        raise ValueError("Expected the normal Globberator skin and optional detail mesh parented to the armature")
    rig = baker.rig_of(arm)
    if not set(rig["names"]) <= {bone.name for bone in arm.data.bones}:
        raise ValueError("The completed rig is missing bones declared in its Globberator metadata")
    skin = next((obj for obj in meshes if obj.name.endswith("_skin")), meshes[0])
    return {
        "armature": arm, "skin": skin, "parts": next((obj for obj in meshes if obj != skin), None),
        "rig": rig, "recipe": json.loads(arm.get(file_format.ARMATURE_RECIPE, "{}")),
        "report": json.loads(arm.get(file_format.ARMATURE_REPORT, "{}")),
    }


def find_archetypes(rig, recipe):
    """Infer plausible decks from the generated rig's anatomy and motion profile."""
    limbs = rig["limbs"]
    parts = rig["parts"]
    names = {part.get("part", "") for part in (*parts, *recipe.get("parts", ()))}
    families = {limb.get("family", "") for limb in limbs}
    tips = {limb.get("tip", "") for limb in limbs}
    legs = [limb for limb in limbs if limb["role"] == "leg"]
    profile = rig.get("locomotion")
    wings = any(limb["role"] == "wing" for limb in limbs) or any(part.get("cap") == "flap" for part in parts)
    decks = set()
    if len(legs) == 1:
        decks.add("hopper")
    elif len(legs) == 2 and (not wings or rig.get("gait") == "humanoid"):
        decks.add("biped")
    elif len(legs) == 4:
        if all(limb.get("tip") == "foot_hoof" for limb in legs):
            decks.add("hoofed_quadruped")
        elif all(limb.get("tip") in {"foot_paw", "paw_padded", "paw_digitigrade"} for limb in legs):
            decks.add("pawed_quadruped")
    elif len(legs) == 6:
        decks.add("hexapod")

    if "multianchor_glide_membrane" in names:
        decks.add("glider")
    if wings:
        decks.add("glider")
        if any("bat_" in family for family in families) or "bat_tail_membrane" in names:
            decks.add("bat")
        elif len(legs) >= 6 or any("insect" in item for item in families | names) or "elytron" in names:
            decks.add("flying_insect")
        elif any("feather" in item or "avian" in item for item in families | names):
            decks.add("bird")
    if len(legs) >= 2 and (tips & {"foot_grasping", "hand_basic"} or "arm_grasping" in families):
        decks.add("climber")

    if profile == "axial_vertical" or "flukes_cetacean" in names:
        decks.add("cetacean")
    fins = any(limb["role"] == "fin" for limb in limbs) or any("fin" in name for name in names)
    if (profile == "axial_lateral" and fins) or any("fish_" in item for item in names):
        decks.add("fish")
    if profile == "paddling" or any(limb.get("motion_cap") == "paddle" for limb in limbs):
        decks.add("paddler")
    if "bell_radial" in names:
        decks.add("radial")
    elif (not legs and not wings and not fins and profile not in {"axial_vertical", "paddling"}
          and (profile == "axial_lateral" or rig["body_len"] > 4 * max(rig["body_h"], rig["body_w"]))):
        decks.add("serpentine")

    return sorted(decks)


def assess(entry, animator, archetypes):
    """Distinguish missing rig capability from a storyboard with no implementation."""
    clip = entry.get("native_clip")
    if entry["archetype"] not in archetypes:
        status = "incompatible"
        reason = f"Rig does not match the {entry['archetype']} deck"
    elif not clip:
        status = "reference_only"
        reason = "This sheet has no native Animator binding"
    elif entry["id"] == "hoofed_quadruped.gallop" and "hoofed_gallop" not in MOTION_CAPABILITIES:
        status = "unavailable"
        reason = "The runtime does not implement hoofed gallop"
    elif clip == "crawl" and animator.rig.get("locomotion") != "crawl":
        status = "incompatible"
        reason = "Set the recipe locomotion profile to crawl and rebuild to enable this clip"
    elif entry["id"] == "cetacean.fluke_cruise" and animator.rig.get("locomotion") != "axial_vertical":
        status = "incompatible"
        reason = "Fluke-powered cruising requires the axial_vertical locomotion profile"
    elif entry["id"] == "cetacean.flipper_bank_left" and not (
            any(p["cap"] == "paddle" for p in animator.rig["parts"])
            or any(_paddles(limb) for limb in animator.rig["limbs"])):
        status = "incompatible"
        reason = "Flipper banking requires a paddle part or limb"
    elif clip not in animator.clips or (clip in ("walk", "run", "hop") and not animator.legs):
        status = "incompatible"
        reason = f"The completed rig cannot perform the {clip!r} clip"
    elif clip in ("roar", "bite") and not any(
            part.get("cap") == "mouth" and part.get("jaws") for part in animator.rig["parts"]):
        status = "incompatible"
        reason = "The creature needs an articulated mouth"
    elif clip == "wave" and not animator.arms:
        status = "incompatible"
        reason = "The creature needs an articulated arm"
    else:
        status = "ready"
        reason = "The native clip is supported by this rig"
    return {**entry, "status": status, "reason": reason}


def list_entries(result, catalog, archetype=None):
    archetypes = find_archetypes(result["rig"], result["recipe"])
    animator = Animator(result["rig"])
    known = {entry["archetype"] for entry in catalog}
    if archetype and archetype not in known:
        raise ValueError(f"Unknown creature type {archetype!r}. Available types: {', '.join(sorted(known))}")
    displayed = [archetype] if archetype else archetypes
    entries = [assess(entry, animator, archetypes) for entry in catalog
               if entry["archetype"] in displayed]
    result = {"archetypes": archetypes, "native_clips": list(animator.clips), "entries": entries}
    if not displayed:
        result["message"] = ("No body plan matched this rig's anatomy. "
                             "Use --type TYPE to inspect a deck and see compatibility reasons.")
    return result


def _contact_check(rig, clip, length):
    an = Animator(rig)
    planted_actions = ("walk_halt", "landing", "startle", "peck", "scan", "hand_feed")
    if clip not in (*GROUND_CLIPS, *planted_actions) or not an.legs:
        return {"status": "not_applicable", "method": "stance-foot targets for supported ground clips"}
    if clip == "walk_halt":
        an.play("walk")
        an.advance_to(2 * an.cycle_length())
    elif clip in planted_actions:
        an.play("idle")
        an.advance_to(IDLE_LOOP)
    an.play(clip)
    samples = max(8, round(length * baker.FPS))
    dt = length / samples
    if clip in GROUND_CLIPS:
        for _ in range(samples * 3):
            an.step(dt)
    stance = 0
    drift = 0.0
    frames = []
    for sample in range(samples):
        if clip in ("walk", "run"):
            frames.append({"time": sample / baker.FPS, "travel": list(an.world.o),
                           "stance": [rig["names"][leg["bones"][-1]] for leg in an.legs if not leg["swinging"]]})
        for leg in an.legs:
            if not leg["swinging"]:
                stance += 1
                error = (an.posed_sole(leg) - leg["plant"]).length
                drift = max(drift, error / max(leg["length"], .01))
        an.step(dt)
    schedule = {"legs": {rig["names"][leg["bones"][-1]]: leg["length"] for leg in an.legs}, "frames": frames}
    return {**({"schedule": schedule} if frames else {}), "status": "review" if not stance or drift > .05 else "pass",
            "method": "sampled native stance-foot targets in world space",
            "samples": samples, "stance_samples": stance, "max_drift_leg_lengths": round(drift, 5)}


def check_baked(arm, durations, options=None):
    """Shared by normal builds, selected native studies and build-local drivers."""
    rig = baker.fitted_rig_of(arm)
    tracks = [t for t in arm.animation_data.nla_tracks if t.name in durations]
    metrics = asset_audit.inspect_tracks(arm, tracks, options if options is not None else
                                        asset_audit.clip_options(rig, durations))
    flagged = set(deformation.flagged_clips(metrics))
    checks = {}
    for clip in durations:
        checks[clip] = {
            "contacts": _contact_check(rig, clip, durations[clip]),
            "deformation": {"status": "unavailable" if "sample_frames" not in metrics.get(clip, {}) else
                            "inconclusive" if metrics[clip].get("checks") == "inconclusive" else
                            "review" if clip in flagged else "pass",
                            **metrics.get(clip, {})},
        }

    return checks


def apply(result, catalog, entry_ids, out, source_path, *, accept_review=False, expectations=None):
    """Bake only the explicitly selected native bindings and write checked outputs."""
    if not entry_ids:
        raise ValueError("Select at least one animation entry")
    archetypes = find_archetypes(result["rig"], result["recipe"])
    animator = Animator(result["rig"])
    entries = {entry["id"]: entry for entry in catalog}
    selections = []
    problems = []
    for entry_id, count in Counter(entry_ids).items():
        if count > 1:
            problems.append(f"{entry_id}: selected more than once")
        if entry_id not in entries:
            problems.append(f"{entry_id}: unknown animation entry")
            continue
        entry = assess(entries[entry_id], animator, archetypes)
        if entry["status"] == "ready":
            selections.append(entry)
        else:
            problems.append(f"{entry_id}: {entry['reason']}")
    if problems:
        raise ValueError("Animation selection failed:\n" + "\n".join(problems))
    # Multiple library entries may document the same native action. Bake it
    # once and preserve each selection's metadata in the report.
    native_clips = list(dict.fromkeys(entry["native_clip"] for entry in selections))
    arm = result["armature"]
    arm.data.pose_position = "POSE"
    travel = {}
    durations = baker.bake_all(arm, clips=native_clips, travel=travel)
    options = asset_audit.clip_options(result["rig"], durations)
    for clip, spec in (expectations or {}).items():
        options.setdefault(clip, {}).update(spec)
    checks = check_baked(arm, durations, options)

    out = Path(out)
    out.mkdir(parents=True, exist_ok=True)
    name = result["recipe"].get("name") or result["report"].get("name") or arm.name
    stem = re.sub(r"[^a-z0-9_-]+", "_", name.lower()).strip("_-") or "creature"
    glb = out / (stem + ".animated.glb")
    report_path = out / (stem + ".animation-report.json")
    blockers = {clip: [name for name, check in clip_checks.items()
                       if check["status"] in {"review", "unavailable"}]
                for clip, clip_checks in checks.items()}
    blockers = {clip: names for clip, names in blockers.items() if names}
    blocked = bool(blockers) and not accept_review
    report = {
        "source": str(source_path), "archetypes": archetypes, "files": [str(report_path)],
        "export_status": "blocked" if blocked else "exported",
        "review_checks": blockers, "review_accepted": bool(blockers) and accept_review,
        "entries": selections, "motion_source": "native Animator bindings",
        "clips": durations, "root_travel": travel, "checks": checks,
        "bind": asset_audit.bindings(arm), "tip_fits": result["report"].get("tip_fits", {}),
        "build_warnings": result["report"].get("warnings", []),
    }
    with TemporaryDirectory(dir=out) as stage:
        scratch = Path(stage)
        if not blocked:
            staged_glb = scratch / glb.name
            export.export(result, str(staged_glb), "glb")
            _verify_glb(staged_glb, clips=native_clips)
            report["export_checks"] = asset_audit.check_export(staged_glb, checks, options)
            report["glb_verification"] = "pass"
            report["files"].insert(0, str(glb))
        staged_report = scratch / report_path.name
        staged_report.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
        if not blocked:
            staged_glb.replace(glb)
        staged_report.replace(report_path)
    return report
