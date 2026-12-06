"""Globberator test suite:  python3 pf.py test [--fast]  (source checkout only)"""
import argparse
import hashlib
import json
import math
import os
import struct
import tempfile
import time

import bpy
import bmesh
from mathutils import Vector

from globberator import builder, catalog, export, finish, ops, placement
from globberator import recipe as R
from tests import rigs as test_rigs
from globberator.animator import Animator

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


class T:
    def __init__(self):
        self.passed = 0
        self.failed = []

    def check(self, cond, what):
        if cond:
            self.passed += 1
        else:
            self.failed.append(what)
            print("FAIL:", what)


def reset():
    bpy.ops.wm.read_factory_settings(use_empty=True)


def rigs():
    """Name, recipe and expected leg count for each structural test rig."""
    return [(name, build(), legs) for name, (build, legs) in test_rigs.LEGGED.items()]


def test_parts(t, fast):
    t.check(len({p.id for p in catalog.PARTS}) == len(catalog.PARTS), "discoverable family IDs are unique")
    for p in catalog.PARTS:
        base = p.build(p.defaults())
        t.check(any(pc.cage()[0] for pc in base.pieces.values()), "%s has geometry" % p.id)
        for k, (lo, hi, d) in p.params.items():
            for v in (lo, hi):
                if abs(v - d) < 1e-9:
                    continue
                prm = p.defaults()
                prm[k] = v
                var = p.build(prm)
                same_topo = all(var.pieces[n].signature() == base.pieces[n].signature() for n in base.pieces)
                if k not in p.topology_changes:
                    t.check(same_topo, "%s %s=%.2f keeps cage topology" % (p.id, k, v))
                moved = max(((a - b).length for n in base.pieces for a, b in zip(base.pieces[n].cage()[0] + base.pieces[n].cage(None, True)[0],
                                                                                var.pieces[n].cage()[0] + var.pieces[n].cage(None, True)[0])), default=0)
                t.check(moved > 1e-4 or (k in p.topology_changes and not same_topo),
                        "%s param %s=%.2f changes the shape" % (p.id, k, v))
        if not fast:
            reset()
            ctx, regions = finish.part_regions(p, p.defaults())
            tris = sum(len(f) for regs in regions.values() for _, _, f in regs)
            t.check(tris > 0, "%s finishes into a sculpted mesh" % p.id)


def test_recipes(t):
    from globberator import review
    rig = test_rigs.quadruped()
    decision = {**review.record(rig, True), "checks": {"summary": {"status": "passed"}}}
    review.require(rig, decision)
    for stale in (review.record(rig, True), {**decision, "checks": {"summary": {"status": "failed"}}}):
        try:
            review.require(rig, stale)
        except ValueError:
            t.check(True, "a review without passing coded checks is refused")
        else:
            t.check(False, "a review without passing coded checks is refused")
    rig["limbs"][0]["u"] -= 0.1          # family limbs rebuild their chain, so move the attachment
    try:
        review.require(rig, decision)
    except ValueError:
        t.check(True, "changing a limb invalidates the assembly review")
    else:
        t.check(False, "changing a limb invalidates the assembly review")
    for name, recipe, _ in rigs():
        r1, w1 = R.normalize(recipe)
        r2, w2 = R.normalize(json.loads(R.to_json(r1)))
        t.check(R.to_json(r1) == R.to_json(r2), "round-trip stable: " + name)
        t.check(not w2, "normalized recipe re-normalizes cleanly: %s %s" % (name, w2))
    bad = R.default_recipe()
    bad["spine"][0]["w"] = 99
    bad["parts"] = [{"part": "horn_spike", "params": {"length": 50}}, {"part": "nope"}]
    r, w = R.normalize(bad)
    t.check(r["spine"][0]["w"] <= R.LIMITS["radius"][1] and len(r["parts"]) == 1 and len(w) >= 3, "clamps and removals are reported")


def test_placement(t):
    r = R.default_recipe()
    r["version"] = 1  # legacy placement migration
    r["parts"] = [
        {"uid": "a", "part": "spike", "u": 0.5, "theta": 84},           # near the midline -> centred
        {"uid": "b", "part": "spike", "u": 0.5, "theta": 60},           # lateral -> twin
        {"uid": "c", "part": "spike", "u": 0.5, "theta": 120},          # -X side -> canonical +X
        {"uid": "d", "part": "brow_ridge", "u": 0.94, "theta": 40},     # centre-only part
        {"uid": "e", "part": "eye_round", "u": 0.94, "theta": 90},      # paired-ish part at midline -> centred cyclops is fine
        {"uid": "f", "part": "ear_pointy", "u": 0.9, "theta": 90},      # pair-only part forced off the midline
    ]
    r["limbs"] = [{"uid": "l1", "u": 0.4, "theta": -84, "segments": [[0.1, -0.3, 0], [0.05, -0.3, 0]]},
                  {"uid": "l2", "u": 0.4, "theta": -130, "segments": [[-0.1, -0.3, 0], [0, -0.3, 0]]}]
    n, _ = R.normalize(r)
    P = {p["uid"]: p for p in n["parts"]}
    t.check(P["a"]["theta"] == 90.0, "part near the midline snaps to centre")
    t.check(P["b"]["theta"] == 60.0, "lateral part keeps its side")
    t.check(P["c"]["theta"] == 60.0, "-X side part is reflected to the +X side")
    t.check(P["d"]["theta"] == 90.0, "centre-only part is forced onto the midline")
    t.check(abs(abs(P["f"]["theta"]) - 90) > 0.5, "pair-only part is kept off the midline")
    L = {l["uid"]: l for l in n["limbs"]}
    t.check(L["l1"]["theta"] == -90.0 and all(s[0] == 0.0 for s in L["l1"]["segments"]), "limb near the midline is centred (x = 0)")
    t.check(L["l2"]["theta"] == -50.0 and L["l2"]["segments"][0][0] == 0.1, "-X side limb is reflected to +X")
    reset()
    res = builder.build(n, "preview")
    counts = {}
    for pr in res["rig"]["parts"]:
        counts[pr["uid"]] = counts.get(pr["uid"], 0) + 1
    t.check(counts["a"] == 1 and counts["d"] == 1, "centred parts are single")
    t.check(counts["b"] == 2 and counts["c"] == 2 and counts["f"] == 2, "lateral parts get a reflected twin automatically")
    t.check(res["report"]["legs"] + sum(1 for l in res["rig"]["limbs"] if l["role"] != "leg") == 3, "centred limb is single, lateral limb is paired")
    snapped, _ = ops.apply_all(R.default_recipe(), [{"op": "add_part", "part": "horn_bull", "u": 0.91, "theta": 50, "snap": True}])
    t.check((snapped["parts"][0]["u"], snapped["parts"][0]["theta"]) == placement.SOCKETS["horn"]["horns"], "add_part snaps to the nearest socket")


def test_ops(t):
    r, errs = ops.apply_all(R.default_recipe(), [
        {"op": "add_limb", "uid": "leg", "u": 0.4, "theta": -60, "segments": [[0.1, -0.3, 0], [0, -0.3, 0]], "tip": "foot_paw"},
        {"op": "add_part", "part": "eye_round"}, {"op": "set_part", "uid": "eye1", "params": {"size": 1.5}},
        {"op": "insert_vertebra", "index": -1}, {"op": "set_vertebra", "index": 0, "w": 0.2}, {"op": "scale_body", "w": 1.1},
        {"op": "add_part", "part": "spike", "on": "leg", "u": 0.5, "theta": 0},
        {"op": "set_limb", "uid": "leg", "tip_params": {"size": 1.3}}])
    t.check(not errs, "ops apply cleanly %s" % errs)
    t.check(len(r["spine"]) == 6 and r["parts"][0]["params"]["size"] == 1.5 and r["limbs"][0]["tip_params"]["size"] == 1.3, "ops edit the recipe")
    r2, _ = ops.apply_all(r, [{"op": "remove_limb", "uid": "leg"}])
    t.check(not r2["limbs"] and len(r2["parts"]) == 1, "remove_limb removes its parts")
    _, errs = ops.apply_all(r, [{"op": "bogus"}, {"op": "remove_part", "uid": "zzz"}])
    t.check(len(errs) == 2, "bad ops are reported")


def test_research_library(t):
    from globberator.shapes import extract, normalize_shape

    t.check(len(catalog.RESEARCH) == 54 and catalog.get("eye_slit_pupil") is None,
            "camera-eye variants share one research family")
    t.check(catalog.get("eye_round") not in catalog.PARTS, "old eye IDs load outside the active palette")
    active_ids = {part.id for part in catalog.PARTS}
    palette = catalog.by_category()
    palette_ids = {identifier for ids in palette.values() for identifier in ids}
    t.check(set(palette) == {"aesthetics", "feeding", "locomotion", "manipulation", "sensory"}
            and palette_ids == active_ids and sum(map(len, palette.values())) == len(active_ids),
            "five functional palette groups list every active family exactly once")
    for category, ids in palette.items():
        t.check(all(catalog.get(pid).category == category and
                    catalog.search(pid, category=category) == [catalog.get(pid)] for pid in ids),
                f"{category} filter, part description and palette agree")
    horn = catalog.get("horn_sweep")
    t.check(not catalog.search(horn.id, category="feeding")
            and catalog.search(horn.id, category="aesthetics", function="protect") == [horn]
            and placement.symmetry(horn) == "pair"
            and placement.snap_part(horn.placement_group, .926, 54)[0] == "horns",
            "recategorized horns retain protective function and paired brow sockets")
    t.check(len(catalog.PARTS) == len(active_ids) > 300, f"active library has over 300 families ({len(active_ids)})")
    for identifier, part in catalog.REGIONAL.items():
        t.check(catalog.get(identifier) is part and identifier in active_ids and identifier in palette_ids
                and bool(catalog.search(identifier)),
                f"{identifier} is active, in the palette and searchable")
        data = catalog.metadata(part)
        t.check(bool(data.get("differs")) and data.get("closest")
                and all(c in active_ids and c != identifier for c in data["closest"]),
                f"{identifier} names its closest active families and how it differs")
    t.check(set(catalog.COMPARISONS) == active_ids, "every active family has a comparison")
    t.check(all(entry["differs"].strip() and entry["closest"] and
                all(other in active_ids and other != pid for other in entry["closest"])
                for pid, entry in catalog.COMPARISONS.items()),
            "every comparison names a distinct active alternative and describes the difference")
    for query, expected in (("human hands", "hand_basic"), ("round pupil", "eye_camera"),
                            ("bird foot", "talons"), ("dorsal crest", "crest_dorsal")):
        t.check([part.id for part in catalog.search(query, limit=1)] == [expected],
                f"catalog search finds the current family for {query}")
    for query in ("spiked hair", "eye_round", "   "):
        t.check(not catalog.search(query), f"catalog search does not substitute a part for {query!r}")
    boots = catalog.search("boots", limit=1)
    t.check(bool(boots) and catalog.search_shape(boots[0], "boots") == {"part": "foot_hoof", "params": {"split": 0}},
            "boot search supplies the closed hoof settings")
    shape, warnings = normalize_shape({"family": "leg_arthropod", "params": {"segments": 5}})
    r, errors = ops.apply_all(R.default_recipe(), [
        {"op": "attach_shape", "shape": shape, "uid": "leg", "u": .55, "theta": -54},
        {"op": "add_part", "part": "suckers", "on": "leg"},
    ])
    normalized, changes = R.normalize(r)
    limb = normalized["limbs"][0]
    t.check(not (warnings or errors or changes) and extract(limb) == shape and len(limb["segments"]) > 5,
            "detailed limb shape round-trips its authored chain and hosts parts")
    _, errors = ops.apply_all(R.default_recipe(), [{"op": "add_part", "part": "suckers"}])
    t.check(bool(errors), "sucker rows require a limb host")
    r, errors = ops.apply_all(R.default_recipe(), [
        {"op": "add_part", "part": "bell_radial", "uid": "first"},
        {"op": "add_part", "part": "bell_radial", "uid": "second", "scale": 1.25},
    ])
    reset()
    result = builder.build(r, "preview")
    t.check(not errors and len(result["recipe"]["parts"]) == 1 and abs(result["report"]["clearance"]) < 1e-5,
            "selecting a second bell replaces the core and grounds the emitted canopy")
    r, errors = ops.apply_all(R.default_recipe(), [
        {"op": "add_part", "part": "nose_pad", "uid": "pad", "on": "snout"},
        {"op": "add_part", "part": "muzzle", "uid": "snout", "scale": 1.4},
    ])
    reset()
    result = builder.build(r, "preview")
    muzzle, nose = result["rig"]["parts"]
    t.check(not errors and not result["report"]["warnings"] and nose["parent"] == muzzle["bone"],
            "a nose pad follows a muzzle even when recipe order is reversed")
    moved, _ = ops.apply_all(r, [{"op": "set_part", "uid": "snout", "scale": 1.8}])
    result2 = builder.build(moved, "preview")
    m2, n2 = result2["rig"]["parts"]
    rest = result["rig"]["rest"]
    moved_rest = result2["rig"]["rest"]
    reach = (Vector(rest[nose["bone"]]) - Vector(rest[muzzle["bone"]])).length
    moved_reach = (Vector(moved_rest[n2["bone"]]) - Vector(moved_rest[m2["bone"]])).length
    t.check(abs(moved_reach / reach - 1.8 / 1.4) < 1e-5, "nose seat scales with its host")
    removed, _ = ops.apply_all(r, [{"op": "remove_part", "uid": "snout"}])
    t.check(not removed["parts"], "removing a muzzle also removes its mounted pad")


def test_isolated_edits(t):
    from globberator.shapes import extract, isolated
    def landmarks(r):
        b = builder.Builder(r, "preview")
        sp = R.Spine(b.recipe["spine"])
        b.resolve_limbs(sp)
        ground = b.ground_level(sp)
        return {l["name"]: [v - Vector((0, ground, 0)) for v in (l["joints"][0], l["sole"])]
                for l in b.limbs if l["role"] == "leg"}

    quadruped = test_rigs.quadruped()
    # Reproduce the original v1 tail edit through the normal operation entry point.
    legacy = leg_recipe(4)
    legacy["version"] = 1
    legacy["spine"].insert(0, dict(legacy["spine"][0], z=-1.7))
    for src, op in [(legacy, {"op": "set_vertebra", "index": 0, "z": -2.7}),
                    (quadruped, {"op": "set_limb", "uid": "tail", "scale": 2})]:
        before = landmarks(src)
        moved, errors = ops.apply_all(src, [op])
        after = landmarks(moved)
        t.check(not errors and before.keys() == after.keys() and all(
            (a - b).length < 0.00002 for k in before for a, b in zip(before[k], after[k])),
            "lengthening tail leaves all planted limb landmarks fixed")
    base, _ = R.normalize(quadruped)
    old_bind = next(l["bind"] for l in base["limbs"] if l["uid"] == "fore")
    for edit in ({"op": "insert_vertebra", "index": 0}, {"op": "remove_vertebra", "index": 0}):
        edited, _ = ops.apply_all(base, [edit])
        placed, warnings = R.normalize(edited)
        target = next(l for l in placed["limbs"] if l["uid"] == "fore")
        t.check(target["bind"] == old_bind and not warnings, "ring insertion/deletion outside the strip preserves its binding")
    fore = next(l for l in base["limbs"] if l["uid"] == "fore")
    draft = extract(fore)
    for u, theta in [(0.31, 22), (0.48, 90), (0.76, -42)]:
        edited, _ = ops.apply_all(base, [{"op": "set_limb", "uid": "fore", "u": u, "theta": theta}])
        new, _ = R.normalize(edited)
        instance = next(l for l in new["limbs"] if l["uid"] == "fore")
        t.check(extract(instance) == draft and abs(instance["u"] - u) < 1e-6, "sliding preserves authored geometry")
        b = builder.Builder(new, "preview")
        b.resolve_limbs(R.Spine(new["spine"]))
        bends = any(abs(sg[0]) > 1e-6 for sg in instance["segments"])
        # Off the midline: a reflected pair. On it: single only if the shape is itself
        # symmetric; a sideways-bending shape is mirrored so the creature stays symmetric.
        t.check(sum(l["uid"] == "fore" for l in b.limbs) == (2 if abs(instance["theta"]) != 90 or bends else 1), "surface and shape determine copy count")
    expanded, _ = ops.apply_all(base, [{"op": "scale_body", "w": 1.15}])
    t.check(landmarks(expanded)["fore"][0].x > landmarks(base)["fore"][0].x, "chest width carries the root outward")
    reset()
    objects, warnings = isolated(draft)
    t.check(len(objects) == 2 and not warnings, "isolated foreleg has one skin mesh and its hoof")
    attached, errors = ops.apply_all(R.default_recipe(), [{"op": "attach_shape", "shape": draft, "u": .31, "theta": 15}])
    t.check(not errors and extract(R.normalize(attached)[0]["limbs"][0]) == draft, "reattached draft round-trips its shape")


def leg_recipe(n):
    r = R.default_recipe()
    r["name"] = "legs%d" % n
    r["spine"] = [{"y": 0.75, "z": -0.9 + 1.8 * i / 5, "w": 0.3 if i in (0, 5) else 0.4, "h": 0.3 if i in (0, 5) else 0.4} for i in range(6)]
    o = []
    pairs = n // 2
    for i in range(pairs):
        u = 0.3 + 0.4 * i / max(pairs - 1, 1) if pairs > 1 else 0.45
        o.append({"op": "add_limb", "uid": "p%d" % i, "u": u, "theta": -50, "segments": [[0.15, -0.3, 0], [0.03, -0.32, 0.04]], "radii": [0.1, 0.07, 0.05], "tip": "foot_paw", "tip_params": {"size": 0.8}})
    if n % 2:
        o.append({"op": "add_limb", "uid": "c", "u": 0.5 if pairs else 0.45, "theta": -90, "segments": [[0, -0.232, -0.05], [0, -0.242, 0.05]], "radii": [0.12, 0.08, 0.06], "tip": "foot_pad", "tip_params": {"size": 1.33}})
    return ops.apply_all(r, o)[0]


def finite(an):
    return all(all(math.isfinite(x) for x in list(g.o) + [c for row in g.b for c in row]) for g in an.G)


def test_animation(t):
    for n in range(9):
        reset()
        res = builder.build(leg_recipe(n), "preview")
        t.check(res["report"]["legs"] == n, "synthetic creature has %d legs (got %d)" % (n, res["report"]["legs"]))
        an = Animator(res["rig"])
        an.play("walk")
        start = an.world.o.copy()
        ok = True
        for _ in range(90):
            an.step(1 / 30)
            ok = ok and finite(an)
        t.check(ok, "%d-leg walk stays finite" % n)
        t.check((an.world.o - start).length > 0.1, "%d-leg creature travels" % n)
    for key, recipe, legs in rigs():
        reset()
        res = builder.build(recipe, "preview")
        rep = res["report"]
        t.check(not rep["warnings"], "%s builds without warnings %s" % (key, rep["warnings"]))
        t.check(rep["legs"] == legs, "%s has %d legs (got %d)" % (key, legs, rep["legs"]))
        if not rep["legs"]:
            continue
        for clip, turn in (("walk", 0.0), ("run", 0.0), ("walk", 0.6)):
            an = Animator(res["rig"])
            an.play(clip)
            if turn:
                an.drive(1.0, turn, False)
                an.speed = an.target_speed
            worst = 0.0
            torso = []
            for f in range(150):
                an.step(1 / 60)
                if f < 30:
                    continue
                body = an.G[an.rig["spine"][an.rig["hub"]]]
                torso.append((body.o.x, body.o.y, math.atan2(body.b[1][0], body.b[0][0])))
                for st in an.legs:
                    if not st["swinging"]:
                        worst = max(worst, (an.posed_sole(st) - st["plant"]).length / max(st["length"], 0.01))
            if len(an.legs) >= 3 and clip == "walk" and not turn:
                spans = [max(values) - min(values) for values in zip(*torso)]
                t.check(spans[0] < .04 * an.leg_len and spans[1] < .08 * an.leg_len and spans[2] < .05,
                        "%s steady walk torso excursion %s" % (key, spans))
            t.check(worst < 0.05, "%s %s%s planted-foot drift %.3f < 0.05" % (key, clip, " turning" if turn else "", worst))
        an = Animator(res["rig"])
        ok = True
        for a in ("roar", "wave", "hop"):
            an.play(a)
            for _ in range(60):
                an.step(1 / 30)
            ok = ok and finite(an)
        t.check(ok, "%s plays all actions" % key)


def test_single_leg_hop(t):
    """Find toe-off and touchdown on the baked sole before measuring the posed knee."""
    from globberator import baker
    from tests.phase_e_fit import evaluated_positions
    from tests.phase_f_bipeds import owner_indices

    reset()
    result = builder.build(test_rigs.hopper(), "preview")
    arm, rig = result["armature"], result["rig"]
    leg = rig["limbs"][0]
    hoof = owner_indices(result, leg, -1)
    bones = [arm.pose.bones[rig["names"][i]] for i in leg["bones"]]
    baker.bake_all(arm, ["hop"])
    track = arm.animation_data.nla_tracks["hop"]
    track.mute = False
    strip = track.strips[0]
    samples = []
    for k in range(2 * round(strip.frame_end - strip.frame_start) + 1):
        frame = strip.frame_start + .5 * k
        bpy.context.scene.frame_set(int(frame), subframe=frame % 1)
        hip, knee, ankle = [b.head.copy() for b in bones]
        low = evaluated_positions(result["parts"])[hoof, 1].min() / leg["length"]
        flex = math.degrees((knee - hip).angle(ankle - knee))
        samples.append((low, flex, (ankle - hip).length / leg["length"]))
    airborne = [i for i, (low, _, _) in enumerate(samples) if low > .01]
    t.check(bool(airborne), "hopper's baked sole lifts clear of the ground")
    if not airborne:
        return
    launch, landing = airborne[0] - 1, airborne[-1] + 1
    t.check(launch >= 0 and landing < len(samples), "hopper starts and ends on the ground")
    if launch < 0 or landing == len(samples):
        return
    apex = max(airborne, key=lambda i: samples[i][0])
    t.check(samples[launch][2] > .95 and samples[launch][1] < 35,
            "hopper extends its knee before the sole leaves the ground")
    t.check(samples[apex][1] > samples[launch][1] + 25 and samples[apex][0] > .25,
            "hopper folds the airborne knee clear of the ground at the apex")
    t.check(samples[landing][1] < 40 and max(s[1] for s in samples[landing:]) > samples[landing][1] + 25,
            "hopper reaches for contact and then absorbs the landing through the planted knee")
    t.check(max(s[1] for s in samples[:launch]) > samples[0][1] + 15,
            "hopper compresses its planted support leg before pushing off")
    t.check(min(s[0] for s in samples) > -.005 and abs(samples[-1][1] - samples[0][1]) < 1,
            "hopper stays above the floor and recovers its original standing posture")

    # Hop is also a live action over a walking cycle. Enter and exit at the
    # underlying gait pose, retaining travel and gait phase while the action plays.
    walking, overlay = Animator(rig), Animator(rig)
    for runner in (walking, overlay):
        runner.play("walk")
        runner.advance_to(.37)
    overlay.play("hop")
    overlay.pose()
    entry = max((a.o - b.o).length for a, b in zip(walking.G, overlay.G))
    for _ in range(90):
        walking.step(1 / 60)
        overlay.step(1 / 60)
    # The action can provoke an early step. Compare the terminal overlay to
    # the same adapted footprints with the action removed.
    last = [bone.o.copy() for bone in overlay.G]
    overlay.action = ""
    overlay.pose()
    exit_delta = max((position - bone.o).length for position, bone in zip(last, overlay.G))
    t.check(entry < 1e-5 and exit_delta < 1e-5 and abs(overlay.gait_clock - walking.gait_clock) < 1e-5
            and (overlay.world.o - walking.world.o).length < 1e-5,
            "hopper hop overlay enters and rejoins the walking pose without resetting travel")


def islands(ob):
    """Sizes of connected vertex islands, largest first."""
    return [len(vertices) for vertices in vertex_islands(ob)]


def vertex_islands(ob):
    bm = bmesh.new()
    bm.from_mesh(ob.data)
    seen, components = set(), []
    for v in bm.verts:
        if v.index in seen:
            continue
        component, stack = [], [v]
        seen.add(v.index)
        while stack:
            x = stack.pop()
            component.append(x.index)
            for e in x.link_edges:
                o = e.other_vert(x)
                if o.index not in seen:
                    seen.add(o.index)
                    stack.append(o)
        components.append(component)
    bm.free()
    return sorted(components, key=len, reverse=True)


def test_build_and_export(t):
    from globberator import baker
    reset()
    a = builder.build(test_rigs.winged_quadruped(), "preview")
    ha = hashlib.sha1(str([tuple(round(c, 5) for c in v.co) for v in a["skin"].data.vertices[:2000]]).encode()).hexdigest()
    reset()
    b = builder.build(test_rigs.winged_quadruped(), "preview")
    hb = hashlib.sha1(str([tuple(round(c, 5) for c in v.co) for v in b["skin"].data.vertices[:2000]]).encode()).hexdigest()
    t.check(ha == hb, "same recipe builds identical geometry")
    reset()
    source = test_rigs.quadruped()
    legacy = {**source, "paint": {"base": "#ff0000", "pattern": "stripes", "belly": True}}
    t.check(R.normalize(legacy) == R.normalize(source), "legacy paint data is ignored on load")
    res = builder.build(legacy, "final")
    for obj in (res["skin"], res["parts"]):
        t.check(list(obj.data.materials) == [finish.clay_material()] and not obj.data.color_attributes,
                "%s uses one shared clay material without vertex colors" % obj.name)
    isl = islands(res["skin"])
    t.check(len(isl) == 1, "quadruped has one connected torso shell")
    t.check(len(res["skin"].vertex_groups) == 1 and len(res["parts"].vertex_groups) > 10,
            "the quadruped torso and separately articulated parts are bound to the rig")
    contacts = []
    clips = baker.bake_all(res["armature"], contacts=contacts)
    from globberator.animator import available_clips
    offered = available_clips(res["rig"])
    t.check(sorted(clips) == sorted(offered) and "wave" not in clips,
            f"every clip the rig can play is baked, and no wave without arms {sorted(clips)}")
    d = tempfile.mkdtemp()
    for fmt in ("glb", "fbx", "obj"):
        path = export.export(res, os.path.join(d, "quadruped." + fmt), fmt)
        t.check(os.path.getsize(path) > 10000, "%s export written" % fmt)
    import runpy
    from pathlib import Path
    fixture = Path(d, "quadruped.glb")
    with fixture.open("rb") as f:
        f.seek(12)
        size, kind = struct.unpack("<I4s", f.read(8))
        manifest = json.loads(f.read(size))
    t.check(kind == b"JSON" and [m["name"] for m in manifest["materials"]] == [finish.CLAY_NAME]
            and not manifest.get("textures"), "GLB carries only the shared clay surface")
    t.check(not any(attr.startswith("COLOR_") for mesh in manifest["meshes"]
                    for primitive in mesh["primitives"] for attr in primitive["attributes"]),
            "GLB has no vertex color channels")
    rig = res["rig"]
    lengths = {rig["names"][l["bones"][-1]]: l["length"] for l in rig["limbs"] if l["role"] == "leg"}
    fixture.with_suffix(".report.json").write_text(json.dumps({"contact": {"frames": contacts, "legs": lengths}}))
    scripts = Path(ROOT, "tests", "blender")
    runpy.run_path(str(scripts / "export_contact.py"))["check"](fixture)
    t.check(True, "exported and reimported hoof surfaces plant, lift and hold")
    reset()
    bpy.ops.import_scene.gltf(filepath=os.path.join(d, "quadruped.glb"))
    arms = [o for o in bpy.data.objects if o.type == "ARMATURE"]
    t.check(len(arms) == 1 and len(arms[0].data.bones) == res["report"]["bones"], "re-imported GLB keeps the skeleton")
    names = {a.name for a in bpy.data.actions}
    t.check(all(any(c in n for n in names) for c in offered), "re-imported GLB carries all baked clips %s" % sorted(names))


def test_review_fixes(t):
    """Regressions from the PR 21 review."""
    from globberator import baker
    # 1. Limb edits re-ground; spine edits keep the floor.
    r = leg_recipe(4)
    r, _ = ops.apply_all(r, [{"op": "insert_vertebra", "index": 0}])
    t.check("ground_y" in r, "spine edit freezes the floor height")
    r, _ = ops.apply_all(r, [{"op": "set_limb", "uid": "p0", "segments": [[0.15, -0.2, 0], [0.03, -0.22, 0.04]]}])
    t.check("ground_y" not in r, "limb edit re-grounds")
    r, _ = ops.apply_all(r, [{"op": "set_limb", "uid": "p1", "segments": [[0.15, -0.2, 0], [0.03, -0.22, 0.04]]}])
    reset()
    res = builder.build(r, "preview")
    t.check(res["report"]["legs"] == 4 and not res["report"]["warnings"], "shortened legs still reach the ground %s" % res["report"]["warnings"])
    kept, _ = ops.apply_all({**r, "ground_y": 0.5}, [{"op": "set_limb", "uid": "p0", "radii": [0.1, 0.07, 0.05], "keep_ground": True}])
    t.check(kept.get("ground_y") == 0.5 and "keep_ground" not in kept["limbs"][0], "keep_ground keeps the floor and is not stored")
    from importlib import import_module
    import sys as _sys
    _sys.path.insert(0, os.path.join(ROOT, "ai"))
    opt = import_module("optimize")
    t.check("ground_y" not in opt.apply_knobs({**r, "ground_y": 0.5}, [], []), "fitter drops a frozen floor")
    # 2. A version-2 limb that snaps to the midline stays symmetric: a sideways shape
    #    becomes a mirrored pair (authored geometry kept), a straight one stays single.
    v2 = R.normalize(R.default_recipe())[0]
    v2, _ = ops.apply_all(v2, [{"op": "add_limb", "uid": "mid", "u": 0.45, "theta": -82, "rot": [10, 20, 30],
                                "segments": [[0.12, -0.3, 0.05], [0.0, -0.3, 0.0]], "tip": "foot_pad"},
                               {"op": "add_limb", "uid": "straight", "u": 0.6, "theta": -88,
                                "segments": [[0.0, -0.3, 0.05], [0.0, -0.3, 0.0]], "tip": "foot_pad"}])
    n, _ = R.normalize(v2)
    t.check(n["limbs"][0]["theta"] == -90.0 and n["limbs"][0]["segments"][0][0] == 0.12, "midline snap keeps the authored limb shape")
    reset()
    res = builder.build(n, "preview")
    copies = {}
    for lm in res["rig"]["limbs"]:
        copies.setdefault(lm["uid"], []).append(lm)
    mid = copies["mid"]
    t.check(len(mid) == 2 and all(abs(a + b) < 1e-5 for a, b in zip([j[0] for j in mid[0]["joints"]], [j[0] for j in mid[1]["joints"]])),
            "sideways limb on the midline gets a mirror twin")
    t.check(len(copies["straight"]) == 1, "straight limb on the midline stays single")
    # 5/6. Rebuilds and rebakes do not leave orphan data.
    reset()
    res = builder.build(test_rigs.hopper(), "preview")
    baker.bake_all(res["armature"])
    n_actions = len(bpy.data.actions)
    baker.bake_all(res["armature"])
    t.check(len(bpy.data.actions) == n_actions, "rebaking replaces the previous actions (%d -> %d)" % (n_actions, len(bpy.data.actions)))
    builder.build(test_rigs.hopper(), "preview")
    t.check(sum(m.name.startswith(finish.CLAY_NAME) for m in bpy.data.materials) == 1,
            "rebuilds reuse the clay material")


def test_hoof_groove(t):
    from mathutils.bvhtree import BVHTree

    part = catalog.get("foot_hoof")
    gaps = []
    for split in (0.0, .0001, .05, .25, .6, 1.0):
        _, regions = finish.part_regions(part, {**part.defaults(), "split": split})
        _, verts, faces = next(region for region in regions["self"] if region[0] == "dark")
        tree = BVHTree.FromPolygons(verts, faces)
        hit = tree.ray_cast(Vector((0, -.116, .25)), Vector((0, 0, -1)))[0]
        t.check((hit is not None) == (split == 0), f"hoof split {split} has the expected center toe opening")
        gaps.append(0.0 if split == 0 else min(abs(v.x) for v in verts))
    t.check(all(a < b for a, b in zip(gaps, gaps[1:])), "hoof groove widens as split increases")


def test_character_compile(t):
    from globberator.character import compile_recipe

    brief = {"body_plan": "humanoid", "style": "standard", "head_fraction": .05,
             "face": "oval", "eyes": "small", "hair": "bald", "feet": "bare"}
    regular = compile_recipe(brief)
    chibi = compile_recipe({**brief, "style": "chibi", "head_fraction": .93,
                            "hair": "spiky", "feet": "boots"})
    t.check(len(regular["limbs"]) == len(chibi["limbs"]) == 2 and
            regular["limbs"][0]["family"] == chibi["limbs"][0]["family"] == "leg_plantigrade" and
            chibi["limbs"][0]["tip_params"]["split"] == 0,
            "character compiler fits valid rigs at proportion bounds and chooses footwear")
    t.check(all(a["segments"] == b["segments"] and a["radii"] == b["radii"] and a["scale"] > b["scale"]
                for a, b in zip(regular["limbs"], chibi["limbs"])),
            "proportion changes scale complete limb chains while preserving their local shapes")
    t.check(max(r["w"] for r in chibi["spine"]) > max(r["w"] for r in regular["spine"]) and
            any(part["part"] == "hair_crown" for part in chibi["parts"]),
            "chibi classification yields an oversized head and styled hair")
    booted = compile_recipe({**brief, "feet": "boots"})
    from globberator.spine import Spine
    model = builder.Builder(booted, "preview")
    model.resolve_limbs(Spine(booted["spine"]))
    leg = model.limbs[0]
    toe = catalog.get(leg["tip"]).build(leg["tip_params"]).pieces["self"].cage("dark")[0]
    t.check(leg["joints"][-1].x + leg["scale"] * min(point.x for point in toe) > .01,
            "full-size boots clear the midline on long-legged proportions")


def test_catalog_search(t):
    flukes = catalog.search(host="body", function="swimming", shape="horizontal fluke")
    hinged = catalog.search("toothed jaws", host="body", function="feeding")
    t.check([part.id for part in flukes] == ["flukes_cetacean"] and bool(hinged)
            and catalog.metadata(hinged[0])["regions"]["teeth"] == "rigid",
            "catalog searches by form, host and function and exposes hybrid clay regions")
    t.check(len(catalog.search(host="body", limit=50)) == 5
            and not catalog.search("wing_feathered", host="limb_end", function="fly"),
            "search caps results at five and applies filters to exact IDs")
    from globberator.character_brief import validate
    try:
        validate({"version": 2, "subject": "Dolphin"})
        t.check(False, "version 2 creature briefs are rejected")
    except ValueError as exc:
        t.check("no longer supported" in str(exc), "version 2 creature briefs are rejected")


def test_humanoid_gait(t):
    from globberator.character import compile_recipe

    source = compile_recipe({"body_plan": "humanoid", "style": "chibi", "head_fraction": .57,
                             "face": "round", "eyes": "angled", "hair": "bald", "feet": "boots"})
    reset()
    result = builder.build(source, "preview")
    scale = 1.25
    resized, errors = ops.apply_all(source, [
        {"op": "set_limb", "uid": limb["uid"], "scale": limb["scale"] * scale} for limb in source["limbs"]
    ])
    reset()
    resized_result = builder.build(resized, "preview")
    t.check(not errors and all(
        abs(a["length"] * scale - b["length"]) < .001 and
        (Vector(a["sole_local"]) * scale - Vector(b["sole_local"])).length < .001
        for a, b in zip(result["rig"]["limbs"], resized_result["rig"]["limbs"])
    ), "resizing rebuilds limb lengths and sole offsets at the same scale")
    for label, rig in (("humanoid", result["rig"]), ("resized humanoid", resized_result["rig"])):
        _check_humanoid_gait(t, label, rig)


def _check_humanoid_gait(t, label, rig):
    # play() can enter a gait partway through a swing, including on the first frame.
    # A stale foot target produces a visible jump on the very next pose.
    anim = Animator(rig)
    for clip in ("run", "walk", "run"):
        anim.play(clip)
        start = [anim.posed_tip(leg) for leg in anim.legs]
        anim.step(anim.cycle_length() / 600)
        jump = max((anim.posed_tip(leg) - before).length / leg["length"]
                   for leg, before in zip(anim.legs, start))
        t.check(jump < .015, f"{label} enters {clip} continuously ({jump:.4f} leg lengths)")
        for _ in range(65):
            anim.step(anim.cycle_length() / 120)
    # Readable cadence, in leg lengths: a human stride cycle lasts about 1.1 sqrt(L) s
    # walking and 0.77 sqrt(L) running; allow 8% quicker.
    for clip, minimum in (("walk", 1.0), ("run", .7)):
        anim = Animator(rig)
        anim.play(clip)
        dt = anim.cycle_length() / 60
        worst_plant, least_forward, lateral = 0.0, float("inf"), 0.0
        least_hock = float("inf")
        swing_samples = []
        elbow_bends = {arm["l"]["name"]: [] for arm in anim.arms}
        for frame in range(120):
            anim.step(dt)
            if frame < 60:
                continue
            for leg in anim.legs:
                hip, knee, next_joint, *end = (anim.G[bone].o for bone in leg["bones"])
                axis = (next_joint - hip).normalized()
                bend = knee - hip - axis * (knee - hip).dot(axis)
                least_forward = min(least_forward, bend.z)
                # Sideways knee bend is judged against the leg's own rest shape.
                r_hip, r_knee, r_next = (Vector(p) for p in leg["rest_j"][:3])
                r_axis = (r_next - r_hip).normalized()
                rest_bend = r_knee - r_hip - r_axis * (r_knee - r_hip).dot(r_axis)
                lateral = max(lateral, abs(bend.x - rest_bend.x))
                if not leg["swinging"]:
                    worst_plant = max(worst_plant, (anim.posed_sole(leg) - leg["plant"]).length)
                if len(leg["lengths"]) == 3:
                    # A three-span leg's hock folds rearward, never through straight.
                    ankle = end[0]
                    axis = (ankle - knee).normalized()
                    hock = next_joint - knee - axis * (next_joint - knee).dot(axis)
                    least_hock = min(least_hock, -hock.z)
            for arm in anim.arms:
                if clip == "run":
                    shoulder, elbow, wrist = (anim.G[bone].o for bone in arm["bones"])
                    elbow_bends[arm["l"]["name"]].append(math.degrees((elbow - shoulder).angle(wrist - elbow)))
                phase = arm["gait_leg"]["phase"]
                expected = -1 if phase < .07 or phase > .93 else 1 if abs(phase - anim.duty) < .07 else 0
                if expected:
                    offset = anim.G[arm["bones"][-1]].o - anim._rest_end(arm)
                    swing_samples.append(offset.z * expected)
        normalized = anim.cycle_length() / math.sqrt(anim.leg_len)
        t.check(normalized >= minimum, f"{label} {clip} has a readable cadence ({normalized:.2f} sqrt(L) s)")
        t.check(least_forward > 0 and lateral < .04 * anim.leg_len,
                f"{label} {clip} knees stay forward through the cycle")
        t.check(worst_plant < .004 * anim.leg_len, f"{label} {clip} keeps stance feet planted ({worst_plant:.5f})")
        t.check(len(swing_samples) >= 10 and min(swing_samples) > 0,
                f"{label} {clip} arms counter-swing with the stepping legs")
        if clip == "run":
            for arm_name, bends in elbow_bends.items():
                t.check(max(bends) > 45 and max(bends) - min(bends) > 12,
                        f"{label} {arm_name} flexes through the run ({min(bends):.1f}–{max(bends):.1f} degrees)")
        if least_hock != float("inf"):
            t.check(least_hock > .02 * anim.leg_len, f"{label} {clip} hocks fold rearward ({least_hock:.4f})")


def test_arm_motion(t):
    """Raised and waving arms move smoothly, keep hands out of the trunk and stay off the ground.

    Pops: no arm joint steps more than three times the mean of its neighbouring frames'
    steps (ignoring steps under 1% of the arm's length). Trunk: the forearm, hand or claw
    mesh of each raised arm (both in the roar, the first arm in the wave) sinks no deeper
    into the trunk's tubes than it rests. Ground: no arm vertex goes below the ground.
    """
    import numpy as np
    from globberator.animator import ACTIONS, IDLE_LOOP, write_pose

    for name in ("humanoid", "ball_hip_humanoid", "clawed_hexapod"):
        reset()
        result = builder.build(test_rigs.LEGGED[name][0](), "preview")
        rig, arm_ob = result["rig"], result["armature"]
        meshes = [ob for ob in (result["skin"], result["parts"]) if ob]
        probe = Animator(rig)
        arm_bones = [set(st["bones"]) | {jaw["bone"] for jaw in st["jaws"]} for st in probe.arms]
        rest_trunk = probe._trunk(False)
        # Per mesh: vertices led by an arm bone; per arm, sampled forearm and hand vertices with their rest depth.
        owned = []
        for ob in meshes:
            index = {g.index: rig["names"].index(g.name) for g in ob.vertex_groups if g.name in rig["names"]}
            lead = [index.get(max(v.groups, key=lambda g: g.weight).group) if v.groups else None
                    for v in ob.data.vertices]
            hands = []
            for bones, st in zip(arm_bones, probe.arms):
                hand = [i for i, b in enumerate(lead) if b in bones and b != st["bones"][0]][::3]
                hands.append((np.array(hand, dtype=int),
                              [max(0.0, -probe._trunk_gap(rest_trunk, Vector((x, z, -y)))[0])
                               for x, y, z in (ob.data.vertices[i].co for i in hand)]))
            owned.append((np.array([i for i, b in enumerate(lead) if any(b in s for s in arm_bones)], dtype=int),
                          hands))
        L = min(st["length"] for st in probe.arms)
        for clip in ("roar", "wave", "run", "hop"):
            anim = Animator(rig)
            if clip == "run":
                anim.play(clip)
                frames = max(8, round(anim.cycle_length() * 30))
                dt = anim.cycle_length() / frames
                for _ in range(2 * frames):
                    anim.step(dt)
            else:
                anim.play("idle")
                anim.advance_to(IDLE_LOOP)
                if not anim.play(clip):
                    continue
                frames = round(ACTIONS[clip]["length"] * 30)
                dt = ACTIONS[clip]["length"] / frames
            joints, lowest, inside = [], float("inf"), 0.0
            for frame in range(frames + 1):
                joints.append([[anim.world @ anim.G[b].o for b in st["bones"]] + [anim.posed_tip(st)]
                               for st in anim.arms])
                if frame % 2 == 0:
                    write_pose(arm_ob, anim)
                    depsgraph = bpy.context.evaluated_depsgraph_get()
                    depsgraph.update()
                    trunk = anim._trunk()
                    to_local = anim.world.inv()
                    for ob, (arm_v, hands) in zip(meshes, owned):
                        mesh = ob.evaluated_get(depsgraph).data
                        co = np.empty(3 * len(mesh.vertices), dtype=np.float32)
                        mesh.vertices.foreach_get("co", co)
                        co = co.reshape(-1, 3)
                        if len(arm_v):
                            lowest = min(lowest, float(co[arm_v, 2].min()))
                        for hand_v, depth in (hands[:1] if clip == "wave" else hands):
                            for (x, y, z), rest_depth in zip(co[hand_v], depth):
                                gap, _ = anim._trunk_gap(trunk, to_local @ Vector((x, z, -y)))
                                inside = max(inside, -gap - rest_depth)
                anim.step(dt)
            if clip in ("roar", "wave"):
                worst = 0.0
                for a in range(len(anim.arms)):
                    for k in range(len(joints[0][a])):
                        steps = [(joints[f + 1][a][k] - joints[f][a][k]).length for f in range(frames)]
                        for i in range(1, frames - 1):
                            if steps[i] > .01 * L:
                                worst = max(worst, steps[i] / max(.5 * (steps[i - 1] + steps[i + 1]), 1e-6))
                t.check(worst < 3.0, f"{name} {clip} arms move without frame-to-frame pops ({worst:.2f}x)")
                t.check(inside < .01 * L, f"{name} {clip} raised hands stay out of the trunk ({inside / L:.3f} L deeper than at rest)")
            t.check(lowest > 0.0, f"{name} {clip} arms stay above the ground (lowest {lowest:.3f})")


def test_gait_scale(t):
    """The same creature at another size walks the same way in leg lengths (Froude
    similarity): the cycle scales with sqrt(L) and speed with sqrt(L) too."""
    for label, make in (("humanoid", test_rigs.humanoid), ("quadruped", test_rigs.quadruped)):
        figures = []
        for scale in (.5, 1.0, 2.0):
            reset()
            recipe = make()
            recipe, _ = ops.apply_all(recipe, [{"op": "scale_body", "w": scale, "h": scale, "length": scale}] +
                                      [{"op": "set_limb", "uid": limb["uid"], "scale": limb.get("scale", 1) * scale}
                                       for limb in recipe["limbs"]])
            anim = Animator(builder.build(recipe, "preview")["rig"])
            anim.play("walk")
            L = anim.leg_len
            figures.append((anim.cycle_length() / math.sqrt(L), anim.walk_speed ** 2 / (9.81 * L)))
        cycles, froude = zip(*figures)
        t.check(max(cycles) - min(cycles) < .02 * cycles[1] and max(froude) - min(froude) < .02 * froude[1],
                f"{label} walk cadence and Froude number hold across sizes {[tuple(round(v, 3) for v in f) for f in figures]}")


def test_humanoid_joins(t):
    import numpy as np
    from mathutils.bvhtree import BVHTree
    from globberator import kit
    from globberator.animator import write_pose

    source = test_rigs.ball_hip_humanoid(construction=None)
    reset()
    fitted = builder.build(source, "final")
    skin = fitted["skin"]
    largest = vertex_islands(skin)[0]
    weights = {weight.group for i in largest for weight in skin.data.vertices[i].groups if weight.weight >= .35}
    rig = fitted["rig"]
    balls = [limb for limb in rig["limbs"] if "ball_radius" in limb]
    bones = [rig["spine"][rig["hub"]]] + [limb["bones"][0] for limb in rig["limbs"] if "ball_radius" not in limb]
    t.check(all(skin.vertex_groups.find(rig["names"][bone]) in weights for bone in bones),
            "fused humanoid arms and torso share one connected surface")
    details = fitted["parts"]
    t.check(len(balls) == 2, "humanoid has a rotating ball at each hip")
    for limb in balls:
        name = rig["names"][limb["bones"][0]]
        group = details.vertex_groups.find(name)
        center, knee = map(kit.to_blender, map(Vector, limb["joints"][:2]))
        axis = (knee - center).normalized()
        radius = limb["ball_radius"]
        sphere = [v for v in details.data.vertices
                  if any(w.group == group for w in v.groups)
                  and -.72 < (v.co - center).dot(axis) / radius < .36]
        t.check(skin.vertex_groups.find(name) < 0 and len(sphere) > 100
                and all(len(v.groups) == 1 and v.groups[0].weight == 1
                        and abs((v.co - center).length / radius - 1) < .035 for v in sphere),
                f"{name} is spherical and rotates rigidly on the thigh bone")
    t.check(skin.vertex_groups.get("Limb root smoothing") is None, "join smoothing leaves only rig weights")
    _check_humanoid_gait(t, "humanoid", fitted["rig"])
    part = catalog.get("hand_basic")
    _, regions = finish.part_regions(part, part.defaults(), assembly=True)
    palm = [v for _, vertices, _ in regions["self"] for v in vertices if .058 < v.z < .070 and v.x > -.04]
    width = max(v.x for v in palm) - min(v.x for v in palm)
    central = [v for v in palm if abs(v.x) < .02]  # exclude the opposed thumb
    thickness = max(v.y for v in central) - min(v.y for v in central)
    t.check(width > 1.45 * thickness, "hand palm is broad across the knuckles and thin through its depth")

    def positions(mesh):
        coords = np.empty(3 * len(mesh.vertices), dtype=np.float32)
        mesh.vertices.foreach_get("co", coords)
        return coords.reshape(-1, 3)

    indices = np.empty(2 * len(skin.data.edges), dtype=np.int32)
    skin.data.edges.foreach_get("vertices", indices)
    a, b = indices.reshape(-1, 2).T
    rest = positions(skin.data)
    lengths = np.linalg.norm(rest[a] - rest[b], axis=1)
    # Tiny remeshing edges can have large ratios for negligible displacement.
    valid = lengths >= .003 * rig["leg_len"] if "leg_len" in rig else lengths >= .002
    for gait in ("walk", "run"):
        anim = Animator(rig)
        anim.play(gait)
        peak = 0.0
        seated = True
        for frame in range(20):
            anim.step(anim.cycle_length() / 10)
            if frame < 10:
                continue
            write_pose(fitted["armature"], anim)
            depsgraph = bpy.context.evaluated_depsgraph_get()
            depsgraph.update()
            posed = positions(skin.evaluated_get(depsgraph).data)
            surface = BVHTree.FromObject(skin, depsgraph)
            for limb in balls:
                center = kit.to_blender(anim.G[limb["bones"][0]].o)
                direction = Vector((limb["side"], 0, 0))
                _, normal, _, distance = surface.ray_cast(center, direction, limb["ball_radius"] * .92)
                seated &= normal is not None and normal.dot(direction) > 0 and distance > .08 * limb["ball_radius"]
            ratio = np.linalg.norm(posed[a[valid]] - posed[b[valid]], axis=1) / lengths[valid]
            peak = max(peak, float(ratio.max()))
        t.check(peak < 3.5, f"humanoid {gait} avoids extreme surface stretch ({peak:.2f}×)")
        t.check(seated, f"humanoid {gait} keeps each rotating hip center inside the pelvis")

    wave = Animator(rig)
    wave.play("idle")
    wave.advance_to(6.0)
    wave.play("wave")
    wave.advance_to(7.35)
    hand = skin.vertex_groups.find(rig["names"][wave.arms[0]["bones"][-1]])
    palm = [v.index for v in skin.data.vertices
            if any(weight.group == hand and weight.weight >= .98 for weight in v.groups)]
    write_pose(fitted["armature"], wave)
    depsgraph = bpy.context.evaluated_depsgraph_get()
    depsgraph.update()
    posed = positions(skin.evaluated_get(depsgraph).data)
    rise = float((posed[palm, 2] - rest[palm, 2]).mean()) if palm else 0.0
    t.check(len(palm) > 20 and rise > .6 * wave.arms[0]["length"],
            f"the hand mesh follows the wrist above the shoulder during the wave ({rise:.3f})")
    inset = {limb["uid"]: limb.get("ball_hip_inset", 0.0) for limb in source["limbs"]}
    for limb in source["limbs"]:
        limb.pop("root_blend", None)
        limb.pop("ball_hip", None)
    unfitted = builder.Builder(source, "preview")
    unfitted.resolve_limbs(R.Spine(unfitted.recipe["spine"]))
    shift = Vector((0, fitted["rig"]["shift_y"], 0))
    for limb, old in zip(rig["limbs"], unfitted.limbs):
        previous = old["joints"][0]
        expected = previous.copy()
        expected.x *= 1 - inset[limb["uid"]]
        t.check((Vector(limb["joints"][0]) - expected - shift).length < 1e-5,
                f"{limb['name']} seats its pivot by the authored inset")
        t.check(all((Vector(joint) - previous - shift).length < 1e-5
                    for joint, previous in zip(limb["joints"][1:], old["joints"][1:])),
                f"{limb['name']} preserves downstream rest joint positions")


def test_solid_assembly(t):
    import numpy as np
    from globberator.animator import write_pose
    from globberator.solid import segment

    verts, faces = segment(Vector((0, 0, 0)), Vector((.15, -.42, .04)), .14, .086)
    mesh = bmesh.new()
    nodes = [mesh.verts.new(point) for point in verts]
    for face in faces:
        mesh.faces.new([nodes[i] for i in face])
    t.check(all(edge.is_manifold for edge in mesh.edges) and mesh.calc_volume(signed=True) > 0,
            "solid limb segment is closed and outward-wound")
    mesh.free()

    for name, rig in (("humanoid", test_rigs.humanoid), ("quadruped", test_rigs.quadruped)):
        reset()
        result = builder.build(rig(), "preview")
        meshes = (result["skin"], result["parts"])
        names = result["rig"]["names"]
        limb_bones = [{names[b] for b in limb["bones"]} | {names[j["bone"]] for j in limb["jaws"]}
                      for limb in result["rig"]["limbs"] if limb.get("family")]

        def blended_in_one_limb(obj, v):
            groups = {obj.vertex_groups[g.group].name for g in v.groups if g.weight > 0}
            return any(groups <= bones for bones in limb_bones)
        single = [[len(v.groups) == 1 and abs(v.groups[0].weight - 1) < 1e-6 for v in obj.data.vertices]
                  for obj in meshes]
        t.check(all(single[0]) and all(flag or blended_in_one_limb(meshes[1], v)
                                       for flag, v in zip(single[1], meshes[1].data.vertices)),
                f"{name} solid build: body and parts follow one bone; library limbs blend only within themselves")
        t.check(sum(not flag for flag in single[1]) < .4 * len(single[1]),
                f"{name} solid build: library limbs blend only near their joints")
        anim = Animator(result["rig"])
        anim.play("walk")
        edges = [np.asarray([tuple(edge.vertices) for edge in obj.data.edges]) for obj in meshes]
        rest = [np.asarray([tuple(v.co) for v in obj.data.vertices]) for obj in meshes]
        lengths = [np.linalg.norm(points[a[:, 0]] - points[a[:, 1]], axis=1)
                   for points, a in zip(rest, edges)]
        error = 0.0
        for _ in range(12):
            anim.step(anim.cycle_length() / 12)
            write_pose(result["armature"], anim)
            dg = bpy.context.evaluated_depsgraph_get()
            dg.update()
            for obj, a, base, rigid in zip(meshes, edges, lengths, single):
                points = np.asarray([tuple(v.co) for v in obj.evaluated_get(dg).data.vertices])
                measured = np.linalg.norm(points[a[:, 0]] - points[a[:, 1]], axis=1)
                keep = np.asarray(rigid)[a[:, 0]] & np.asarray(rigid)[a[:, 1]]
                if keep.any():
                    error = max(error, float(np.max(np.abs(measured - base)[keep])))
        t.check(error < 1e-5, f"{name} solid edges away from limb joints keep their length through walk ({error:.6f})")


def test_library_catalog_original(t):
    from globberator import animation_catalog

    entries = animation_catalog.load_catalog()
    t.check(len(entries) == 348 and not any("source" in entry for entry in entries),
            "animation catalog loads 348 original entries with no external media sources")
    with tempfile.TemporaryDirectory() as root:
        os.mkdir(os.path.join(root, "decks"))
        entry = {"archetype": "bird", "action": "fly", "title": "Fly", "notes": "Flap.",
                 "category": "locomotion", "pattern": "fly", "seconds": 1.0, "loop": True,
                 "source": {"url": "https://example.com/clip", "title": "Clip", "observation": "Flaps."}}
        with open(os.path.join(root, "decks", "air.json"), "w", encoding="utf-8") as f:
            json.dump([entry], f)
        try:
            animation_catalog.load_catalog(root)
            rejected = False
        except ValueError as error:
            rejected = "external media" in str(error)
        t.check(rejected, "animation catalog rejects entries that cite external media")


def _terrain_mesh(slope, bumps=0.0, *, vertical=False):
    """A ground grid in Blender space: rises by `slope` along recipe +Z (Blender -Y)."""
    mesh = bpy.data.meshes.new("test_terrain")
    bm = bmesh.new()
    n, grid = 40, {}
    for i in range(n + 1):
        for j in range(n + 1):
            x, z = -3 + 6 * i / n, -3 + 15 * j / n
            h = slope * max(z, 0.0) + bumps * math.sin(2.1 * x) * math.sin(1.7 * z)
            grid[i, j] = bm.verts.new((x, h, z) if vertical else (x, -z, h))
    for i in range(n):
        for j in range(n):
            bm.faces.new((grid[i, j], grid[i + 1, j], grid[i + 1, j + 1], grid[i, j + 1]))
    bm.to_mesh(mesh)
    bm.free()
    obj = bpy.data.objects.new("test_terrain", mesh)
    bpy.context.scene.collection.objects.link(obj)
    return obj


def _leg_pose_over(rig, clip, seconds=2.0):
    """Worst leg pose of a clip after its gait has settled (as baked loops are recorded)."""
    from globberator import leg_pose
    from globberator.animator import TURNS
    an = Animator(rig)
    an.play(clip)
    if clip not in TURNS:
        an.advance_to(3 * an.cycle_length())
    tracker = leg_pose.Tracker()
    elapsed = 0.0
    while elapsed < seconds and not (clip in TURNS and an.motion_done()):
        an.step(1 / 30)
        elapsed += 1 / 30
        tracker.add(an)
    return tracker.report()


def test_leg_pose(t):
    """Feet planted is not enough: legs must not splay, cross under the body or cross each other."""
    from globberator import animator, baker, leg_pose
    from globberator.animator import STRAFE_8, TURNS

    clips = ["walk", "run", *[f"{b}_{d}" for b in ("walk", "run") for d in STRAFE_8],
             "walk_turn_left", "run_turn_right", *TURNS]
    for label, make in (("quadruped", test_rigs.quadruped), ("humanoid", test_rigs.humanoid),
                        ("hexapod", lambda: test_rigs.legged(3)), ("winged_quadruped", test_rigs.winged_quadruped)):
        reset()
        result = builder.build(make(), "preview")
        rig = result["rig"]
        for clip in clips:
            if not Animator(rig).can_play(clip):
                continue
            report = _leg_pose_over(rig, clip)
            found = leg_pose.problems(report, f"{label} {clip}")
            if clip in ("walk", "run"):
                found += leg_pose.forward_problems(report, f"{label} {clip}")
            t.check(not found, f"{label} {clip} keeps legs under the body {found or ''}")
        if label == "quadruped":
            L = Animator(rig).leg_len
            for item in (baker.bake_path(result["armature"], [(0, 2 * L), (2 * L, 4 * L), (4 * L, 4 * L)]),
                         baker.bake_terrain(result["armature"], "walk", _slope_ground(), 3.0)):
                found = leg_pose.problems(item["leg_pose"], item["clip"])
                t.check(not found, f"{label} {item['clip']} keeps legs under the body {found or ''}")

    # Control: with full-length sideways strides (the old behavior) the check must fail.
    reset()
    rig = builder.build(test_rigs.humanoid(), "preview")["rig"]
    saved = animator.SIDESTEP, animator.STANCE_SHARE
    animator.SIDESTEP, animator.STANCE_SHARE = 1.0, 1e9
    try:
        caught = leg_pose.problems(_leg_pose_over(rig, "walk_left"), "control")
    finally:
        animator.SIDESTEP, animator.STANCE_SHARE = saved
    t.check(bool(caught), f"leg pose check catches long sideways strides {caught}")

    # Control: knees that follow the authored bend direction (the old behavior) wander sideways.
    reset()
    rig = builder.build(test_rigs.humanoid(), "preview")["rig"]
    saved = animator.Animator._leg_joint
    # The knee swings about the leg line through +-30 degrees over the cycle (knees that
    # wander sideways out of the leg, as the old authored-pole solve let them).
    animator.Animator._leg_joint = (lambda self, st, gp, root, previous, chord, along, radius, pole, rest_offset, lean:
                                    previous + chord * along
                                    + animator.rot(chord, .5 * math.sin(TAU_ * self.gait_clock)) @ pole * radius)
    try:
        caught = leg_pose.forward_problems(_leg_pose_over(rig, "run"), "control")
    finally:
        animator.Animator._leg_joint = saved
    t.check(bool(caught), f"leg pose check catches knees wandering sideways {caught}")
    _sprawl_control(t)


TAU_ = 2 * math.pi


def _sprawl_control(t):
    """Control: the generic chain solve (no sprawl solve) folds a sprawling leg's joints."""
    from globberator import animator, leg_pose
    reset()
    rig = builder.build(test_rigs.legged(3), "preview")["rig"]

    def generic(self, st, gp, root, target):
        pb, rj, lens = st["l"]["parent_bone"], st["rest_j"], st["lengths"]
        j = [gp @ (p - self.rest[pb]) for p in rj]
        for _ in range(12):
            j[-1] = target.copy()
            for k in range(len(j) - 2, -1, -1):
                j[k] = j[k + 1] + (j[k] - j[k + 1]).normalized() * lens[k]
            j[0] = root.copy()
            for k in range(1, len(j)):
                j[k] = j[k - 1] + (j[k] - j[k - 1]).normalized() * lens[k - 1]
        self._settle_joints(st, gp, root, j, True)
        return j
    saved = animator.Animator._sprawl_chain
    animator.Animator._sprawl_chain = generic
    try:
        caught = leg_pose.problems(_leg_pose_over(rig, "walk"), "control")
    finally:
        animator.Animator._sprawl_chain = saved
    t.check(bool(caught), f"leg pose check catches folded sprawling legs {caught}")


def _slope_ground():
    from globberator.terrain import Terrain
    return Terrain([_terrain_mesh(.15, .05)]).height


def test_directional_motion(t):
    from globberator import baker
    from globberator.animator import DIRECTIONS, STRAFE_8, TURNS

    for label, make in (("quadruped", test_rigs.quadruped), ("humanoid", test_rigs.humanoid)):
        reset()
        result = builder.build(make(), "preview")
        rig = result["rig"]
        for base in ("walk", "run"):
            for direction in STRAFE_8:
                name = f"{base}_{direction}"
                an = Animator(rig)
                an.play(name)
                cycle = an.cycle_length()
                an.advance_to(3 * cycle)            # baked loops start after the same warm-up
                start, worst = an.world.o.copy(), 0.0
                an.advance_to(5 * cycle)
                travel = an.world.o - start
                x, z = DIRECTIONS[direction]
                for _ in range(20):
                    an.step(cycle / 20)
                    for leg in an.legs:
                        if not leg["swinging"]:
                            worst = max(worst, (an.posed_sole(leg) - leg["plant"]).length / leg["length"])
                heading = (travel.x * x + travel.z * z) / max(travel.length, 1e-9)
                t.check(heading > .99 and worst < .05, f"{label} {name} travels its direction with planted feet "
                        f"(alignment {heading:.3f}, drift {worst:.3f})")
        loops = baker.bake_variants(result["armature"], ["walk_left", "walk_turn_left", "run_turn_right"])
        t.check(loops["walk_left"]["root_travel"]["samples"][-1][0] > 0,
                f"{label} walk_left bakes travel toward the creature's left (+X)")
        t.check(loops["walk_turn_left"]["root_travel"]["samples"][-1][3] > 0
                and loops["run_turn_right"]["root_travel"]["samples"][-1][3] < 0,
                f"{label} curving loops turn the right way")
        for name in ("turn_left_90", "turn_right_180"):
            turn = baker.bake_turn(result["armature"], name)
            t.check(turn["finished"] and abs(turn["heading_error_degrees"]) < .5
                    and math.hypot(turn["travel"][0], turn["travel"][2]) < .02 * Animator(result["rig"]).leg_len
                    and turn["max_stance_drift_leg_lengths"] < .05,
                    f"{label} {name} turns {TURNS[name]:+.0f} degrees in place {turn}")
        L = Animator(result["rig"]).leg_len
        path = baker.bake_path(result["armature"], [(0, 2 * L), (2 * L, 4 * L), (4 * L, 4 * L)])
        t.check(path["finished"] and path["end_distance"] < .25 * L and path["max_stance_drift_leg_lengths"] < .05,
                f"{label} path walk reaches the end with planted feet {path}")
    reset()
    legless = builder.build(test_rigs.legless(), "preview")
    an = Animator(legless["rig"])
    t.check(not an.can_play("walk_left") and not an.can_play("turn_left_90"),
            "legless rigs do not offer directional or turning clips")
    try:
        baker.bake_turn(legless["armature"], "turn_left_90")
        t.check(False, "turning a legless rig reports why")
    except ValueError:
        t.check(True, "turning a legless rig reports why")


def test_path_walk_pacing(t):
    """Path walks change step rate gradually, keep the tail calm and keep planted feet planted."""
    from globberator import baker
    from globberator.animator import SIDESTEP_CAP

    for label, make in (("quadruped", test_rigs.quadruped), ("humanoid", test_rigs.humanoid),
                        ("hexapod", lambda: test_rigs.legged(3)), ("hopper", test_rigs.hopper)):
        reset()
        result = builder.build(make(), "preview")
        rig = result["rig"]
        body = max(rig["body_len"], .5)
        L = Animator(rig).leg_len
        # The suite's path, and a straight run-up into a sharp turn.
        for name, points in (("path", [(0, 2 * L), (2 * L, 4 * L), (4 * L, 4 * L)]),
                             ("sharp-turn path", [(0, 1.5 * body), (1.5 * body, 3 * body)])):
            an = Animator(rig)
            an.follow_path(points)
            natural = an._freq("walk")
            tail = next((st for st in an.apps if st["l"]["role"] == "tail"), None)
            tip = (lambda: an.world.inv() @ an.posed_tip(tail)) if tail else None
            rate_jump = tip_step = drift = 0.0
            prev_rate, prev_tip = an.gait_freq, tip() if tip else None
            for _ in range(int(30 * 30)):
                an.step(1 / 30)
                rate_jump = max(rate_jump, abs(math.log(an.gait_freq / prev_rate)))
                prev_rate = an.gait_freq
                if tip:
                    here = tip()
                    tip_step = max(tip_step, (here - prev_tip).length)
                    prev_tip = here
                for leg in an.legs:
                    if not leg["swinging"]:
                        drift = max(drift, (an.posed_sole(leg) - leg["plant"]).length / leg["length"])
                if an.motion_done():
                    break
            # Over one natural step cycle the step rate changes at most by SIDESTEP_CAP.
            allowed = math.log(SIDESTEP_CAP) * natural / 30 * 1.01
            t.check(an.motion_done() and rate_jump <= allowed,
                    f"{label} {name} eases its step rate (largest change per frame "
                    f"{rate_jump:.3f} <= {allowed:.3f} in log rate)")
            if tail:
                t.check(tip_step < .1 * rig["body_len"],
                        f"{label} {name} tail tip moves {tip_step:.3f} < {.1 * rig['body_len']:.3f} per frame "
                        "(a tenth of the body length)")
            t.check(drift < .05, f"{label} {name} planted-foot drift {drift:.4f} < 0.05 leg lengths")
        if label in ("hexapod", "hopper"):
            report = baker.bake_path(result["armature"], [(0, 2 * L), (2 * L, 4 * L), (4 * L, 4 * L)])
            t.check(report["finished"] and report["end_distance"] < .25 * L
                    and report["max_stance_drift_leg_lengths"] < .05,
                    f"{label} baked path walk reaches the end with planted feet {report}")


def test_terrain_and_reach(t):
    from globberator import baker
    from globberator.terrain import Terrain

    reset()
    result = builder.build(test_rigs.quadruped(), "preview")
    rig = result["rig"]
    plain, flat = Animator(rig), Animator(rig, ground=lambda x, z: 0.0)
    plain.play("walk")
    flat.play("walk")
    for _ in range(45):
        plain.step(1 / 30)
        flat.step(1 / 30)
    t.check(all((a.o - b.o).length < 1e-9 for a, b in zip(plain.G, flat.G)),
            "flat terrain reproduces the default walk exactly")

    ground = Terrain([_terrain_mesh(.15, .05)])
    ground.require_start()
    report = baker.bake_terrain(result["armature"], "walk", ground.height, 3.0)
    climbed, travelled = report["travel"][1], report["travel"][2]
    t.check(travelled > 1.0 and abs(climbed - .15 * travelled) < .25 * .15 * travelled + .05,
            f"terrain walk climbs with the slope ({climbed:.3f} over {travelled:.3f})")
    t.check(report["max_stance_drift_leg_lengths"] < .05 and report["max_sink_leg_lengths"] < .01
            and report["min_swing_lift"] > 0 and not ground.misses,
            f"terrain walk keeps planted feet on the ground {report}")
    action = next(track.strips[0].action for track in result["armature"].animation_data.nla_tracks
                  if track.name == "walk_terrain")
    root = rig["names"][0]
    spans = [max(k.co.y for k in c.keyframe_points) - min(k.co.y for k in c.keyframe_points)
             for c in (action.layers[0].strips[0].channelbags[0].fcurves if getattr(action, "layers", None) else action.fcurves)
             if c.data_path == f'pose.bones["{root}"].location']
    t.check(spans and max(spans) > .5 * travelled, "terrain clip carries root motion on the root bone")
    vertical = Terrain([_terrain_mesh(.15, vertical=True)])
    try:
        vertical.require_start()
        t.check(False, "a terrain mesh on its side is rejected")
    except ValueError:
        t.check(True, "a terrain mesh on its side is rejected")

    try:
        baker.bake_reach(result["armature"], (0, 1, 1))
        t.check(False, "reach without arms reports the missing arm")
    except ValueError as error:
        t.check("no arms" in str(error), "reach without arms reports the missing arm")

    reset()
    result = builder.build(test_rigs.humanoid(), "preview")
    # Targets in the right arm's own reach: one well inside it, one far beyond.
    arm = next(limb for limb in result["rig"]["limbs"] if limb["role"] == "arm" and limb["side"] < 0)
    shoulder, reach = Vector(arm["joints"][0]), arm["length"]
    near = baker.bake_reach(result["armature"], tuple(shoulder + Vector((-.35, .2, .45)) * reach))
    t.check(near["within_reach"] and near["closest_distance"] < 1e-3 and near["side"] < 0,
            f"reach target is met by the nearer arm {near}")
    far = baker.bake_reach(result["armature"], tuple(shoulder + Vector((0, 0, 3)) * reach), name="reach_far")
    t.check(not far["within_reach"] and far["closest_distance"] > reach, f"out-of-reach target is reported {far}")


def test_library_motion(t):
    from unittest.mock import patch

    from globberator import animation_catalog, library_motion

    reset()
    result = builder.build(test_rigs.quadruped(), "preview")
    walk = {"id": "hoofed_quadruped.walk", "archetype": "hoofed_quadruped",
              "action": "walk", "native_clip": "walk"}
    feeding = {"id": "hoofed_quadruped.graze", "archetype": "hoofed_quadruped", "action": "graze"}
    fly = {"id": "bird.fly", "archetype": "bird", "action": "fly", "native_clip": "fly"}
    catalog = [walk, feeding, fly]
    deck = library_motion.list_entries(result, catalog)
    t.check(deck["archetypes"] == ["hoofed_quadruped"] and
            [entry["status"] for entry in deck["entries"]] == ["ready", "reference_only"],
            "motion deck offers matched native clips and labels storyboard-only entries")
    bird = library_motion.list_entries(result, catalog, "bird")
    t.check(bird["entries"][0]["status"] == "incompatible",
            "motion deck reports physical incompatibility when inspecting another deck")
    actual = library_motion.list_entries(result, animation_catalog.load_catalog(), "hoofed_quadruped")
    gallop = next(entry for entry in actual["entries"] if entry["action"] == "gallop")
    t.check(gallop["status"] == "unavailable" and "runtime" in gallop["reason"],
            "missing gallop implementation is reported separately from rig incompatibility")
    with tempfile.TemporaryDirectory() as out:
        invalid = [feeding["id"], fly["id"], "unknown.motion"]
        try:
            library_motion.apply(result, catalog, invalid, out, "fixture")
            rejected = False
        except ValueError as error:
            rejected = all(entry_id in str(error) for entry_id in invalid)
        t.check(rejected and not os.listdir(out),
                "invalid selections are reported together with no artifacts")
        with patch.object(library_motion.deformation, "inspect_clips", return_value={}):
            held = library_motion.apply(result, catalog, [walk["id"]], out, "fixture")
        t.check(held["export_status"] == "blocked" and not held["review_accepted"]
                and "deformation" in held["review_checks"]["walk"]
                and len(os.listdir(out)) == 1 and os.listdir(out)[0].endswith(".animation-report.json"),
                "unavailable data requires approval and only writes a diagnostic report")
        report = library_motion.apply(result, catalog, [walk["id"]], out, "fixture",
                                      accept_review=True)
        t.check(report["glb_verification"] == "pass" and set(report["clips"]) == {"walk"}
                and report["entries"][0]["id"] == walk["id"]
                and report["checks"]["walk"]["contacts"]["stance_samples"] > 0
                and report["export_checks"]["clips"]["walk"]["source_comparison"]["status"] == "measured"
                and report["export_checks"]["clips"]["walk"]["stance_contacts"]["status"] == "measured"
                and report["checks"]["walk"]["deformation"]["sample_frames"]
                and "rig_fit" not in report["checks"]["walk"],
                "post-build motion export contains only selected bindings and includes contact and deformation samples")

def test_review_checks(t):
    """Planted defects: each check catches its flaw, answers clear warnings, gaming is blocked."""
    import tempfile
    from globberator import cli, review, review_checks as rc

    def refused(label, call):
        try:
            call()
        except ValueError:
            t.check(True, label)
        else:
            t.check(False, label)

    with tempfile.TemporaryDirectory() as tmp:
        spec_path = os.path.join(tmp, "spec.json")

        def spec(data):
            R.save(data, spec_path)
            return lambda: rc.load_spec(spec_path)
        refused("an answer with a short reason is rejected", spec({"answers": [{"id": "x", "reason": "ok"}]}))
        refused("the old allow key is rejected", spec({"allow": [{"warning": "x", "reason": "long enough reason"}]}))
        ref = {"view": "side", "points": {"a": [0, 0], "b": [100, 0], "c": [0, 50], "d": [40, 0]},
               "anchors": {"a": "A", "b": "B", "c": "C", "d": "D"}, "base": "body",
               "spans": [{"name": "body", "from": "a", "to": "b"}, {"name": "height", "from": "a", "to": "c"},
                         {"name": "neck", "from": "a", "to": "d"}]}
        refused("a tolerance above its cap is rejected", spec({"reference": ref, "tolerances": {"proportion": {
            "spans": ["height"], "value": .3, "reason": "the photo is distorted"}}}))
        refused("a proportion tolerance that names no spans is rejected", spec({"reference": ref, "tolerances": {
            "proportion": {"value": .15, "reason": "head turned toward the camera"}}}))
        loose = {"reference": ref, "tolerances": {"proportion": {"spans": ["height"], "value": .15,
                                                                 "reason": "head turned toward the camera"}}}
        spec(loose)()
        off = {"A": [10, 10], "B": [210, 10], "C": [10, 98], "D": [90, 10]}      # height 12% short
        t.check(rc.proportions(loose, off)["status"] == "passed", "a named span uses its loosened tolerance")
        drift = {**off, "D": [102, 10]}                                          # neck 15% long as well
        t.check(rc.proportions(loose, drift)["status"] == "failed",
                "a span the override does not name keeps the default 5%")
        t.check(rc.proportions(loose, {**off, "C": [10, 108]})["status"] == "failed",
                "an override a span no longer needs blocks until removed")
        noted = rc.summarize({}, loose)
        t.check(noted["loosened"][0]["spans"] == ["height"] and "tell the user" in noted.get("notice", ""),
                "loosened tolerances are listed with the review and flagged for the user")

        found = rc.warning_findings({"warnings": ["limb fore cannot reach the ground (short by 0.10)"],
                                     "tip_fits": {"fore": {"warnings": ["width/length 3 outside [0.5, 2]"]}}})
        same = rc.warning_findings({"warnings": ["limb fore cannot reach the ground (short by 0.12)"]})
        t.check([f["id"] for f in found] == ["warning:limb-fore-cannot-reach-the-ground-short-by",
                                             "tip_fit:fore:width-length"] and same[0]["id"] == found[0]["id"],
                f"warning IDs are stable across small numeric changes: {[f['id'] for f in found]}")

        def summary(findings, answers=()):
            return rc.summarize({"x": {"failures": [], "findings": [dict(f) for f in findings]}},
                                {"answers": list(answers)})
        t.check(summary(found)["status"] == "failed" and len(summary(found)["open"]) == 2,
                "unanswered warnings block acceptance")
        answers = [{"id": f["id"], "reason": f"wading pose, checked {i}"} for i, f in enumerate(found)]
        done = summary(found, answers)
        t.check(done["status"] == "passed" and len(done["answered"]) == 2, "answered warnings pass and are listed")
        t.check(summary(found[:1], answers)["status"] == "failed", "a stale answer blocks acceptance")
        pair = [{"id": "hidden:P_x", "message": "m"}, {"id": "hidden:P_x_m", "message": "m"}]
        t.check(summary(pair, [{"ids": ["hidden:P_x", "hidden:P_x_m"], "reason": "roots of both mirrored pins"}])
                ["status"] == "passed", "one answer can name several warnings explicitly")
        t.check(summary(pair, [{"ids": ["hidden:P_x"], "reason": "roots of the left pin only"}])["status"] == "failed",
                "a warning the answer does not name stays open")
        t.check([f["id"] for f in rc.warning_findings({"tip_fits": {"fore": {"warnings": [
            "width/socket diameter 0.41 outside [0.5, 2]"]}}})] == ["tip_fit:fore:width-socket-diameter"],
                "tip-fit IDs keep the whole metric name")
        t.check(rc.duplicates({"parts": [{"uid": "a", "part": "p", "u": .5, "theta": -179},
                                         {"uid": "b", "part": "p", "u": .5, "theta": 179}]})["findings"],
                "duplicate placement wraps theta at 180 degrees")

        class Parts:
            name = "parts"
        sealed = [{"object": "parts", "bone": "P_x", "enclosed": 1.0, "vertices": [0] * 50},
                  {"object": "parts", "bone": "P_y", "enclosed": 1.0, "vertices": [0] * 50},
                  {"object": "parts", "bone": "P_y", "enclosed": .9, "vertices": [0] * 50}]
        t.check([f["id"] for f in rc.buried(sealed, Parts)["findings"]] == ["buried:P_y"],
                "a fully hidden part is reported as hidden only, not also buried")

        reset()
        res = builder.build(test_rigs.quadruped(), "final")
        seat, islands = rc.seating(cli.objs(res), res["report"]["length"], {})
        clean = rc.buried(islands, res["parts"])
        t.check(not seat["findings"] and not clean["findings"], f"stock quadruped is seated: {seat['findings']}")
        bpy.ops.mesh.primitive_cube_add(size=.05, location=(0, 0, 5))
        seat, _ = rc.seating([*cli.objs(res), bpy.context.active_object], res["report"]["length"], {})
        t.check([f["id"].split(":")[0] for f in seat["findings"]] == ["detached"], "a floating piece is detached")
        bpy.ops.mesh.primitive_uv_sphere_add(radius=.02, location=tuple(res["armature"].matrix_world @
                                                                         res["armature"].pose.bones["spine_4"].head))
        seat, _ = rc.seating([*cli.objs(res), bpy.context.active_object], res["report"]["length"], {})
        t.check(any(f["id"].startswith("hidden:") for f in seat["findings"]), "a piece sealed inside is hidden")
        center = res["armature"].matrix_world @ res["armature"].pose.bones["spine_4"].head
        pin = []
        for add in (lambda: bpy.ops.mesh.primitive_uv_sphere_add(radius=.03, location=tuple(center)),
                    lambda: bpy.ops.mesh.primitive_cylinder_add(radius=.01, depth=1.2, location=tuple(center))):
            add()
            ob = bpy.context.active_object
            ob.vertex_groups.new(name="P_pin").add(list(range(len(ob.data.vertices))), 1.0, "REPLACE")
            pin.append(ob)
        seat, _ = rc.seating([*cli.objs(res), pin[0]], res["report"]["length"], {})
        t.check("hidden:P_pin" in [f["id"] for f in seat["findings"]], "a sealed piece of a part alone is hidden")
        seat, _ = rc.seating([*cli.objs(res), *pin], res["report"]["length"], {})
        t.check("hidden:P_pin" not in [f["id"] for f in seat["findings"]],
                f"a sealed root joined to a visible piece of its part is not hidden: {seat['findings']}")

        sunk, _ = ops.apply_all(test_rigs.quadruped(), [{"op": "set_part", "uid": "horns", "offset": -.3}])
        reset()
        res = builder.build(sunk, "final")
        _, islands = rc.seating(cli.objs(res), res["report"]["length"], {})
        t.check({f["id"] for f in rc.buried(islands, res["parts"])["findings"]} == {"buried:P_horns",
                                                                                   "buried:P_horns_m"},
                "horns sunk into the body are buried")
        t.check(not rc.below_ground(islands, res["report"]["length"], {})["findings"],
                "a quadruped standing on its feet has nothing below the ground")
        down, _ = ops.apply_all(test_rigs.quadruped(), [{"op": "add_part", "uid": "tk", "part": "horn_tusk", "u": .96,
                                                         "theta": -60, "params": {"length": 3.0, "curve": -1.0}}])
        reset()
        res = builder.build(down, "final")
        cli.pose_at(res, None)
        _, islands = rc.seating(cli.objs(res), res["report"]["length"], {}, rc.subjects(res["rig"], limbs=True))
        t.check({f["id"] for f in rc.below_ground(islands, res["report"]["length"], {})["findings"]}
                == {"below_ground:P_tk", "below_ground:P_tk_m"}, "long tusks driven into the floor are below ground")
        twice, _ = ops.apply_all(test_rigs.quadruped(), [{"op": "add_part", "uid": "horns2", "part": "horn_sweep",
                                                          "u": .93, "theta": 65}])
        t.check([f["id"] for f in rc.duplicates(R.normalize(twice)[0])["findings"]] == ["duplicate:horns+horns2"],
                "a repeated attach is a duplicate")

        recipe_path = os.path.join(tmp, "quad.json")
        R.save(test_rigs.quadruped(), recipe_path)
        out = os.path.join(tmp, "review")
        t.check(cli.main(["review", recipe_path, "--out", out]) == 4, "a review with no reference is open")
        t.check(cli.main(["review", recipe_path, "--out", out, "--accept"]) == 1, "a review with no reference is not accepted")
        unreferenced = os.path.join(tmp, "unreferenced.json")
        no_reference = {"id": "no_reference", "reason": "synthetic test rig with no reference image"}
        R.save({"answers": [no_reference]}, unreferenced)
        t.check(cli.main(["review", recipe_path, "--out", out, "--checks", unreferenced]) == 0,
                "stock review passes its checks once the missing reference is answered")
        t.check(cli.main(["review", recipe_path, "--out", out, "--checks", unreferenced, "--accept"]) == 0,
                "a passing review is accepted")
        review.require(R.load(recipe_path), R.load(os.path.join(out, "review.json")))

        anchors = R.load(os.path.join(out, "anchors.json"))["side"]
        silhouette = [anchors["silhouette." + side] for side in ("left", "right", "top", "bottom")]
        t.check(all(0 < x < 639 and 0 < y < 639 for x, y in silhouette),
                f"silhouette anchors lie on the creature, inside the 640 px frame: {silhouette}")
        bones = sorted(k for k in anchors if k.startswith("spine"))
        names = {"rear": bones[0], "front": bones[-1], "foot": "silhouette.bottom", "top": "silhouette.top"}
        copied = {n: anchors[a] for n, a in names.items()}
        reference = {"view": "side", "anchors": names, "points": copied, "base": "body",
                     "spans": [{"name": "body", "from": "rear", "to": "front"},
                               {"name": "height", "from": "top", "to": "foot", "axis": "y"}]}
        checks = os.path.join(tmp, "checks.json")
        R.save({"reference": reference}, checks)
        t.check(cli.main(["review", recipe_path, "--out", out, "--checks", checks]) == 4,
                "reference points copied from the model's anchors block the review")
        # Measured points: offsets of a few pixels, ratios still within 5%.
        reference["points"] = {n: [x + 4 * (i % 2) - 2, y + 3] for i, (n, (x, y)) in enumerate(copied.items())}
        R.save({"reference": reference}, checks)
        t.check(cli.main(["review", recipe_path, "--out", out, "--checks", checks]) == 0,
                "measured reference proportions within 5% pass")
        reference["points"]["top"] = [reference["points"]["top"][0], reference["points"]["top"][1] - 60]
        R.save({"reference": reference}, checks)
        t.check(cli.main(["review", recipe_path, "--out", out, "--checks", checks]) == 4,
                "a proportion outside 5% fails the review")
        t.check(cli.main(["review", recipe_path, "--out", out, "--checks", checks, "--accept"]) == 1,
                "a failing review cannot be accepted")

        R.save(twice, recipe_path)
        t.check(cli.main(["review", recipe_path, "--out", out, "--checks", unreferenced]) == 4,
                "an open warning fails the review")
        t.check(cli.main(["review", recipe_path, "--out", out, "--checks", unreferenced, "--accept"]) == 1,
                "an open warning blocks --accept")
        R.save({"answers": [no_reference, {"id": "duplicate:horns+horns2", "reason": "second horn pair, stacked by design"}]}, checks)
        t.check(cli.main(["review", recipe_path, "--out", out, "--checks", checks]) == 0
                and cli.main(["review", recipe_path, "--out", out, "--checks", checks, "--accept"]) == 0,
                "an answered warning can be accepted")
        record = R.load(os.path.join(out, "review.json"))
        t.check({i["id"]: i["reason"] for i in record["checks"]["summary"]["answered"]}.get("duplicate:horns+horns2")
                == "second horn pair, stacked by design", "the answer is recorded with the review")
        gate = argparse.Namespace(review=os.path.join(out, "review.json"), recipe=recipe_path)
        cli.require_review(gate)
        R.save({"answers": [no_reference, {"id": "duplicate:horns+horns2", "reason": "a second pair, stacked on purpose"}]}, checks)
        refused("a changed checks file makes the accepted review stale for builds", lambda: cli.require_review(gate))
        legacy = {key: value for key, value in record.items() if key != "checks"}
        R.save(legacy, os.path.join(out, "review.json"))
        refused("a review accepted before the coded checks is refused", lambda: cli.require_review(gate))


def test_local_parts(t):
    """pf part --edit-geometry copies a part beside a recipe; the copy builds, ships, and its edits stale reviews."""
    from globberator import cli, local_parts, review
    with tempfile.TemporaryDirectory() as tmp:
        t.check(cli.main(["part", "foot_webbed_long", "--edit-geometry", "t_local_foot", "--out", tmp,
                          "--views", "side", "--size", "64"]) == 0, "pf part --edit-geometry writes a local part")
        t.check(R.load(os.path.join(tmp, "t_local_foot.shape.json"))["part"] == "t_local_foot",
                "the written shape names the local part")
        path = os.path.join(tmp, "local_parts", "t_local_foot.py")
        part, stock = catalog.get("t_local_foot"), catalog.get("foot_webbed_long")
        t.check(part is not None and part.mount == stock.mount and catalog.source(part.id) == stock.id,
                "local copy keeps the stock mount and data")
        t.check(not os.path.exists(os.path.join(os.path.dirname(catalog.__file__), "parts", "t_local_foot.py")),
                "--edit-geometry leaves the library unchanged")
        try:
            cli.main(["part", "foot_webbed_long", "--edit-geometry", "foot_paw", "--out", tmp])
            t.check(False, "--edit-geometry refuses a library id")
        except ValueError:
            t.check(True, "--edit-geometry refuses a library id")
        t.check(cli.main(["part", "horn_tusk", "--edit-geometry", "t_blank_horn", "--blank", "--out", tmp,
                          "--views", "side", "--size", "64"]) == 0 and catalog.get("t_blank_horn").mount
                == catalog.get("horn_tusk").mount, "--blank starts a placeholder that mounts like its source")
        local_parts.forget("t_blank_horn")
        # A field region fuses the tip into a metaball body instead of placing it as a mesh.
        t.check(cli.main(["part", "foot_webbed_long", "--edit-geometry", "t_field_foot", "--blank", "--out", tmp,
                          "--views", "side", "--size", "64"]) == 0, "a blank tip to fuse")
        field_path = os.path.join(tmp, "local_parts", "t_field_foot.py")
        text = open(field_path).read().replace('    "params":', '    "regions": {"skin": "field"},\n    "params":', 1)
        local_parts.forget("t_field_foot")
        open(field_path, "w").write(text)
        local_parts.load_file(field_path)
        fused = R.default_recipe()
        fused["construction"] = "metaball"
        fused["limbs"] = [{"uid": "fl", "u": .7, "theta": -60, "segments": [.25, .2], "radii": [.07, .05],
                           "tip": "t_field_foot", "role": "leg"}]
        from globberator.metaball import MetaballBuilder
        counts = {}
        for tip in ("foot_webbed_long", "t_field_foot"):
            fused["limbs"][0]["tip"] = tip
            reset()
            b = MetaballBuilder(R.normalize(fused)[0], "preview")
            b.build()
            counts[tip] = len(b.fields)
        t.check(counts["t_field_foot"] > counts["foot_webbed_long"],
                f"a field tip adds its shapes to the metaball field: {counts}")
        local_parts.forget("t_field_foot")
        r = R.default_recipe()
        r["limbs"] = [{"uid": "fl", "u": .7, "theta": -60, "segments": [.25, .2], "radii": [.07, .05],
                       "tip": "t_local_foot", "role": "leg"}]
        recipe_path = os.path.join(tmp, "r.json")
        R.save(r, recipe_path)
        normalized, _ = R.normalize(r)
        res = builder.build(normalized, "preview")
        t.check(normalized["limbs"][0]["tip"] == "t_local_foot" and any(
            "t_local_foot" in json.dumps(limb) for limb in res["rig"]["limbs"]), "recipe with a local tip builds")
        before = review.signature(r)
        with open(path, "a") as file:
            file.write("\n# edited\n")
        t.check(review.signature(r) != before, "editing a local part stales the review signature")
        out = os.path.join(tmp, "out")
        t.check(local_parts.ship(R.normalize(r)[0], out) == [os.path.join(os.path.realpath(out), "local_parts", "t_local_foot.py")],
                "build outputs ship the local parts they use")
        local_parts.forget("t_local_foot")
        t.check(catalog.get("t_local_foot") is None, "forget unregisters the local part")


def test_save_clip(t):
    """Public custom-clip helper: poses or an action, loop and length, replacement, checks."""
    from globberator import baker, file_format, library_motion

    reset()
    result = builder.build(test_rigs.quadruped(), "preview")
    arm = result["armature"]
    durations = baker.bake_all(arm, ("idle",))
    bone = arm.pose.bones[0]
    poses = []
    for frame in range(31):
        bone.rotation_quaternion = (1, 0, .02 * math.sin(2 * math.pi * frame / 30), 0)
        poses.append(baker.snapshot(arm))
    seconds = baker.save_clip(arm, "nod", poses, loop=True)
    ad = arm.animation_data
    action = ad.nla_tracks["nod"].strips[0].action
    curves = list(baker.action_curves(action))
    t.check(abs(seconds - 1.0) < 1e-6 and action[file_format.ACTION_LOOP]
            and abs(action[file_format.ACTION_LENGTH] - 1.0) < 1e-6
            and ad.action is None and ad.nla_tracks["nod"].mute and "idle" in ad.nla_tracks
            and curves and all(k.interpolation == "LINEAR" for c in curves for k in c.keyframe_points),
            "save_clip stores recorded poses as a linear, looping track beside the baked clips")
    first_name = action.name
    seconds = baker.save_clip(arm, "nod", poses[:16], loop=False, root_travel=[[0, 0, 0, 0]] * 16)
    tracks = [track.name for track in ad.nla_tracks]
    replaced = ad.nla_tracks["nod"].strips[0].action
    t.check(tracks.count("nod") == 1 and abs(seconds - .5) < 1e-6 and not replaced[file_format.ACTION_LOOP]
            and json.loads(replaced[file_format.ACTION_ROOT_TRAVEL])["fps"] == baker.FPS,
            "save_clip replaces a track of the same name and records root travel")
    t.check(first_name not in bpy.data.actions, "save_clip removes the replaced clip's unused action")
    keyed = bpy.data.actions.new("wag")
    ad.action = keyed
    for frame in (1, 16):
        bone.rotation_quaternion = (1, 0, 0, .05 * (frame > 1))
        bone.keyframe_insert("rotation_quaternion", frame=frame)
    seconds = baker.save_clip(arm, "wag", action=keyed, loop=False, interpolation="KEEP")
    t.check(abs(seconds - .5) < 1e-6 and ad.nla_tracks["wag"].strips[0].action == keyed,
            "save_clip takes a hand-keyed action and measures its length")
    swing = bpy.data.actions.new("swing")
    ad.action = swing
    for frame, angle in ((1, 0), (8, .05), (16, 0)):
        bone.rotation_quaternion = (1, 0, 0, angle)
        bone.keyframe_insert("rotation_quaternion", frame=frame)
    ad.action = None
    baker.save_clip(arm, "swing", action=swing, loop=True, interpolation="SMOOTH")
    smooth = list(baker.action_curves(swing, arm))
    t.check(smooth and all(k.interpolation == "BEZIER" and c.modifiers for c in smooth if len(c.keyframe_points) > 2
                           for k in c.keyframe_points),
            "save_clip smooths a hand-keyed action through its slot")
    durations.update(nod=.5, wag=seconds)
    checks = library_motion.check_baked(arm, durations)
    t.check(set(checks) == {"idle", "nod", "wag"} and all("deformation" in row for row in checks.values()),
            "custom clips saved with save_clip run through the shared checks")
    for bad in ({}, {"poses": poses, "action": keyed}):
        try:
            baker.save_clip(arm, "bad", loop=False, **bad)
            rejected = False
        except ValueError:
            rejected = True
        t.check(rejected, "save_clip rejects missing or conflicting sources")


def test_leg_outline(t):
    """What the legs look like, not just where the joints are: slices of the skinned leg
    surface, by height along each leg, must stay inside their rest outline."""
    from globberator import baker, leg_pose
    from globberator.animator import TURNS, write_pose
    for label, make in (("quadruped", test_rigs.quadruped), ("humanoid", test_rigs.humanoid),
                        ("winged_biped", test_rigs.winged_biped)):
        reset()
        result = builder.build(make(), "preview")
        arm, rig = result["armature"], result["rig"]
        meshes = baker.skinned_meshes(arm)
        owners = baker.skin_owners(meshes, rig["names"])
        for bone in arm.pose.bones:
            bone.matrix_basis.identity()
        bpy.context.view_layer.update()
        rest = baker.skin_points(meshes)
        for clip in ("walk", "run", "walk_left", "turn_left_90"):
            anim = Animator(rig)
            outline = leg_pose.Outline(anim, rest, owners)
            anim.play(clip)
            if clip not in TURNS:
                anim.advance_to(3 * anim.cycle_length())
            for _ in range(24):
                anim.step(1 / 12)
                write_pose(arm, anim)
                bpy.context.view_layer.update()
                outline.add(anim, baker.skin_points(meshes),
                            [anim.G[o] @ (p - anim.rest[o]) if o is not None else p for p, o in zip(rest, owners)])
            found = leg_pose.outline_problems(outline.report(), f"{label} {clip}")
            t.check(not found, f"{label} {clip} leg surface follows its bones and keeps its rest shape {found or ''}")

        # Controls on the last clip's final pose. Every vertex carried rigidly by its own
        # bone has no surface defect, so it must pass; a knee pushed outward must not.
        rigid = leg_pose.Outline(anim, rest, owners)
        carried = [anim.G[o] @ (p - anim.rest[o]) if o is not None else p for p, o in zip(rest, owners)]
        rigid.add(anim, carried, carried)
        t.check(rigid.report()["max_skin_poke_leg_lengths"] < .005
                and not leg_pose.outline_problems(rigid.report(), "rigid"),
                f"{label} outline reads rigidly carried legs as clean ({rigid.report()})")
        leg = next(st for st in anim.legs if st["side"])
        knee = leg["bones"][1]
        out = Vector((leg["side"] * .05 * leg["length"], 0, 0))
        bulged = [c + anim.G[knee].b @ out if o == knee and (p - anim.rest[knee]).length < .25 * leg["length"] else c
                  for c, p, o in zip(carried, rest, owners)]
        bulge = leg_pose.Outline(anim, rest, owners)
        bulge.add(anim, bulged, carried)
        t.check(bulge.report()["max_skin_poke_leg_lengths"] > leg_pose.MAX_OUTLINE_POKE,
                f"{label} outline catches a knee bulging outward ({bulge.report()})")


def test_tip_sockets(t):
    from mathutils import Matrix
    from globberator import sockets

    for part in catalog.BY_ID.values():
        if part.attach == "tip":
            t.check(part.orient == "socket" and part.mount["radius"] > 0
                    and set(part.mount["kinds"]) <= {"foot", "hand"},
                    f"{part.id} declares a socket seat")
        if part.socket:
            host = part.socket
            frame = sockets.basis(host["normal"], host["forward"])
            default = catalog.get(host["default_tip"])
            t.check(abs(frame.determinant() - 1) < 1e-6 and
                    (not host["default_tip"] or host["kind"] in default.mount["kinds"]),
                    f"{part.id} declares a right-handed socket and compatible default")
    try:
        sockets.basis((0, -1, 0), (0, 2, 0))
    except ValueError:
        t.check(True, "parallel socket vectors are rejected")
    else:
        t.check(False, "parallel socket vectors are rejected")

    source = R.default_recipe()
    source.update(version=2, limbs=[
        {"family": "leg_digitigrade", "params": {"dewclaw": 1}, "tip": ""},
        {"family": "arm_grasping", "params": {"fingers": 4, "knuckle_walk": 1}},
        {"family": "leg_plantigrade", "params": {"bare_foot": 0}},
        {"family": "leg_sprawling", "params": {"digits": 3}, "tip": "foot_hoof"},
    ])
    migrated, warnings = R.normalize(source)
    paw, hand, bare, override = migrated["limbs"]
    t.check(not warnings and paw["tip_params"]["dewclaw"] == 1
            and hand["tip_params"]["digits"] == 4 and hand["tip_params"]["knuckle_walk"] == 1
            and not bare["tip"] and override["tip"] == "foot_hoof"
            and R.normalize(migrated) == (migrated, []), "legacy effectors migrate once and explicit tips win")
    source.update(version=R.VERSION, limbs=[{"family": "leg_sprawling", "tip": "hand_pincer"}])
    rejected, warnings = R.normalize(source)
    t.check(not rejected["limbs"][0]["tip"] and any("incompatible" in w for w in warnings),
            "hand-only tips cannot replace feet")
    source["limbs"] = [{"family": "arm_grasping", "tip": "hand_pincer",
                        "scale": 1.6, "rot": [20, 35, 15], "theta": 0}]
    reset()
    rig = builder.build(source, "preview")["rig"]
    left, right = rig["limbs"]
    mirror = Matrix.Diagonal((-1., 1., 1.))
    for limb in (left, right):
        socket = limb["socket"]
        t.check(socket["bone"] == limb["bones"][-1]
                and (Vector(rig["rest"][socket["bone"]]) - Vector(limb["joints"][-1])).length < 1e-5
                and abs(limb["tip_scale"] * catalog.get("hand_pincer").mount["radius"] - socket["radius"]) < 1e-6,
                f"{limb['name']} seats the scaled pincer on its terminal bone")
    a, b = (Matrix(l["tip_frame"]) for l in (left, right))
    t.check(all((mirror @ a.col[i] - b.col[i]).length < 1e-6 for i in range(3)),
            "the rotated socket and its mounted geometry reflect once")
    ja, jb = left["jaws"][0], right["jaws"][0]
    hinge = Matrix.Rotation(math.radians(ja["angle"]), 3, Vector(ja["axis"]))
    pivot = Vector(rig["rest"][ja["bone"]])
    point = Vector((0, 0, .09))
    t.check((mirror @ (pivot + a @ hinge @ point)
             - (Vector(rig["rest"][jb["bone"]]) + b @ hinge @ point)).length < 1e-5,
            "left and right jaws carry the same partly opened point about mirrored pivots")

    hand = catalog.get("hand_basic")
    palm = builder.part_points(hand, {**hand.defaults(), "curl": 0})
    length = max(p.z for p in palm)
    metacarpals = [p.x for p in palm if .058 < p.z < .073 and p.y > -.012]
    upper_arm = Vector(catalog.get("arm_grasping").preset({"size": 1})["segments"][0]).length
    t.check(.54 <= length / upper_arm <= .62 and .40 <= (max(metacarpals) - min(metacarpals)) / length <= .48,
            "extended hand length and metacarpal breadth fit the grasping-arm spec")
    # Compare the actually emitted cage at both size limits. The wrist seat
    # stays fixed while the free digit moves farther from or closer to it.
    reference = hand.build(hand.defaults()).pieces["self"].cage()[0]
    seat = [i for i, v in enumerate(reference) if v.length < hand.mount["radius"] * .95]
    distal = max(range(len(reference)), key=lambda i: reference[i].z)
    for size in hand.params["size"][:2]:
        vertices = hand.build({**hand.defaults(), "size": size}, seated=True).pieces["self"].cage()[0]
        t.check(bool(seat) and max((vertices[i] - reference[i]).length for i in seat) < 1e-5
                and (size - 1) * (vertices[distal].length - reference[distal].length) > 0,
                f"size {size} changes the distal reach while keeping the wrist seat")

    folded = builder.part_points(hand, {**hand.defaults(), "knuckle_walk": 1})
    ground = max(v.z for v in folded)
    for low, high in [(-.041, -.021), (-.020, 0), (0, .019)]:
        digit = [v for v in folded if low < v.x < high]
        t.check(ground - max(v.z for v in digit if -.044 < v.y < -.013) < .002,
                "supporting middle phalanx meets the knuckle plane")
    t.check(max(v.z for v in folded if v.x < -.046) < ground - .01
            and max(v.z for v in folded if v.y < -.048) < ground - .002,
            "opposed thumb and tucked fingertips clear the knuckle plane")
    for pid in ("paw_padded", "paw_digitigrade"):
        paw = catalog.get(pid)
        pts = builder.part_points(paw, paw.defaults())
        center = min(v.y for v in pts if -.02 < v.z < .072)
        for side in (-1, 1):
            middle = min(v.y for v in pts if .10 < v.z and 0 < side * v.x < .047)
            t.check(abs(middle - center) < .02 * (max(v.z for v in pts) - min(v.z for v in pts)),
                    f"{pid} central and middle digital pads share support on side {side}")


def test_part_files(t):
    from globberator import part_info
    problems = part_info.check()
    t.check(not problems, f"every part has a current, fully written file in globberator/data/parts "
                          f"({len(problems)} problems: {problems[:5]})")
    aliased = sorted(p.id for p in catalog.PARTS if catalog.metadata(p)["function"] in catalog.FUNCTION_ALIASES)
    t.check(not aliased, f"part functions use the canonical names that search filters match {aliased}")
    limbs = [p for p in catalog.PARTS if p.attach == "limb"]
    unmoved = [p.id for p in limbs if not (part_info.load(p.id) or {}).get("motion", {}).get("states")]
    t.check(limbs and not unmoved, f"every limb part has motion data: role, joint ranges, rest states {unmoved}")
    info = catalog.describe_part(catalog.get("leg_plantigrade"))
    t.check(info.get("motion", {}).get("joints", [{}])[0].get("bend_deg"), "pf.py describe shows a limb's motion data")
    t.check(info.get("purpose") and info["params"]["knee_bend_deg"].get("changes"),
            "pf.py describe shows a part's purpose and what each control changes")


def test_slither(t):
    """A legless body slithers in a travelling S that bends at every joint, and stays on the ground."""
    from globberator.animator import write_pose, ACTIONS
    reset()
    res = builder.build(test_rigs.legless(), "final")
    rig, arm = res["rig"], res["armature"]
    spine, hub = rig["spine"], rig["hub"]
    meshes = [ob for ob in (res["skin"], res["parts"]) if ob]

    def lowest():
        bpy.context.view_layer.update()
        depsgraph, low = bpy.context.evaluated_depsgraph_get(), float("inf")
        for ob in meshes:
            ev = ob.evaluated_get(depsgraph)
            mesh = ev.to_mesh()
            low = min([low] + [(ev.matrix_world @ v.co).z for v in mesh.vertices])
            ev.to_mesh_clear()
        return low

    def bends(an):      # heading change at each interior spine node, tail to head
        spans = [an.G[b].o - an.G[a].o for a, b in zip(spine, spine[1:])]
        heads = [math.atan2(d.x, d.z) for d in spans]
        return [h1 - h0 for h0, h1 in zip(heads, heads[1:])]

    for clip in ("walk", "run", "crawl"):
        an = Animator(dict(rig, locomotion="crawl") if clip == "crawl" else rig)
        an.play(clip)
        cycle = an.cycle_length()
        an.advance_to(2 * cycle)
        tailward = headward = 0
        crest, hub_bend, peak, opposite, s_shape = None, 0.0, 0.0, False, True
        for k in range(25):
            an.advance_to((2 + k / 24) * cycle)
            bend = bends(an)
            peak = max(peak, max(map(abs, bend)))
            hub_bend = max(hub_bend, abs(bend[hub - 1]))
            top = max(range(len(bend)), key=lambda j: bend[j])
            if crest is not None and 0 < abs(top - crest) <= 2:
                tailward, headward = tailward + (top < crest), headward + (top > crest)
            crest = top
            # An S bends both ways along the body; a C bends one way only.
            s_shape = s_shape and min(bend) < -.25 * max(map(abs, bend)) < .25 * max(map(abs, bend)) < max(bend)
            x = [an.G[b].o.x for b in spine]
            reach = max(map(abs, x))
            opposite = opposite or (x[0] * x[-1] < 0 and min(abs(x[0]), abs(x[-1])) > .1 * reach)
        t.check(tailward >= 4 and tailward > 3 * headward,
                f"legless {clip}: the wave crest travels toward the tail ({tailward} steps tail-ward, {headward} head-ward)")
        t.check(peak > 0 and hub_bend > .5 * peak, f"legless {clip}: the hub joint bends with the wave "
                                                   f"({hub_bend:.3f} of peak {peak:.3f})")
        t.check(s_shape and opposite, f"legless {clip}: the body forms an S (bends both ways at every phase: {s_shape}; "
                                      f"head and tail on opposite sides at some phase: {opposite})")

    for pb in arm.pose.bones:
        pb.matrix_basis.identity()
    floor = min(lowest(), 0.0) - .01 * rig["body_h"]
    for clip in ("walk", "roar"):
        an = Animator(rig)
        if clip in ACTIONS:
            an.play("idle")
            an.advance_to(1.0)
            an.play(clip)
            start, length = an.time, ACTIONS[clip]["length"]
        else:
            an.play(clip)
            start, length = 2 * an.cycle_length(), an.cycle_length()
        low = float("inf")
        for k in range(13):
            an.advance_to(start + length * k / 12)
            write_pose(arm, an)
            low = min(low, lowest())
        t.check(low >= floor, f"legless {clip}: the body stays on the ground (lowest point {low:+.4f}, floor {floor:+.4f})")


def test_wings(t):
    """Wings rest folded on the ground, nothing passes below the ground in any ground clip,
    and the air clips are raised clear of the ground."""
    from globberator import baker
    from globberator.animator import write_pose
    for label, make in (("metaball_flyer", test_rigs.metaball_flyer), ("winged_biped", test_rigs.winged_biped),
                        ("winged_quadruped", test_rigs.winged_quadruped)):
        reset()
        result = builder.build(make(), "preview")
        arm, rig = result["armature"], result["rig"]
        meshes = baker.skinned_meshes(arm)
        # Feet may settle a hair into the ground; wings and bodies may not pass through it.
        sink = .005 * max(rig["leg_len"], 2 * rig["body_h"])
        clips = [c for c in ("idle", "walk", "run", "hop", "roar", "fly", "glide", "fly_to_glide", "glide_to_fly")
                 if c in Animator(rig).clips]

        class Track:
            def __init__(self, stride):
                self.stride, self.frame, self.lowest, self.reach, self.side = stride, 0, math.inf, 0.0, 0.0

            def add(self, anim):
                if self.frame % self.stride == 0:
                    write_pose(arm, anim)
                    bpy.context.view_layer.update()
                    self.lowest = min(self.lowest, min(p.y for p in baker.skin_points(meshes)))
                    for st in anim.apps:
                        if st["l"]["role"] != "wing":
                            continue
                        hub = anim.G[rig["spine"][rig["hub"]]]
                        tip = hub.inv() @ (anim.G[st["bones"][-1]] @ (st["rest_j"][-1] - anim.rest[st["bones"][-1]]))
                        shoulder = hub.inv() @ (anim.G[st["bones"][0]].o)
                        self.reach = max(self.reach, (tip - shoulder).length / st["length"])
                        self.side = max(self.side, (abs(tip.x) - rig["body_w"]) / st["length"])
                self.frame += 1

        for clip in clips:
            track = Track(4 if clip in ("idle", "glide") else 1)
            baker._record(arm, rig, clip, tracker=track)
            t.check(track.lowest >= -sink, f"{label} {clip} stays above the ground (lowest {track.lowest:+.4f})")
            if clip in ("idle", "walk") and any(st["l"]["role"] == "wing" for st in Animator(rig).apps):
                # Spread, the tip is about a wing length from the shoulder and the body side.
                t.check(track.reach < .6 and track.side < .4,
                        f"{label} {clip} holds its wings folded against the body (wingtip "
                        f"{track.reach:.2f} wing lengths from the shoulder, {track.side:.2f} beyond the body side)")


def test_motion_data(t):
    """The animator follows each part's motion data: joints stay within their ranges in
    every clip, rigid wings stow on the ground and spread to flap, feet roll through a
    step, and hinged pieces move by their role."""
    import globberator.animator as A
    for key, recipe, _ in rigs():
        reset()
        rig = builder.build(recipe, "preview")["rig"]
        worst = (0.0, "")
        for clip in Animator(rig).clips:
            an = Animator(rig)
            an.play(clip)
            for _ in range(90):
                an.step(1 / 30)
                for st in (*an.legs, *an.arms, *an.apps):
                    limits = st["l"].get("joint_limits") or ()
                    J = [an.G[b].o for b in st["bones"]]
                    gp = an.G[st["l"]["parent_bone"]]
                    for k in range(1, min(len(J) - 1, len(limits) + 1)):
                        found = an._joint_limits(st, k, J[k] - J[k - 1], gp)
                        if found is None:
                            continue
                        low, high, reference = found
                        a, b = J[k] - J[k - 1], J[k + 1] - J[k]
                        if a.length_squared < 1e-12 or b.length_squared < 1e-12:
                            continue
                        bend = a.angle(b)
                        if reference is not None and a.cross(b).dot(reference) < 0:
                            bend = -bend
                        over = max(low - bend, bend - high, 0.0)
                        if over > worst[0]:
                            worst = (over, f"{clip} {st['l']['name']} joint {k}")
        t.check(math.degrees(worst[0]) < 3, f"{key} joints stay within their parts' bend ranges "
                                             f"(worst {math.degrees(worst[0]):.1f} degrees over, {worst[1]})")
    reset()
    rig = builder.build(test_rigs.winged_quadruped(), "preview")["rig"]
    wings = [p for p in rig["parts"] if "span" in p]
    t.check(wings, "a rigid wing part records its span for stowing")
    an = Animator(rig)
    an.play("idle")
    an.step(1 / 30)
    for p in wings:
        mount = an.G[p["bone"]]
        tip = mount.b @ Vector(p["span"])
        t.check(tip.z < -.7 * tip.length, f"{p['uid']} lies back along the body when standing (tip direction {tip.normalized()})")
    an.play("roar")
    for _ in range(36):
        an.step(1 / 30)
    tip = an.G[wings[0]["bone"]].b @ Vector(wings[0]["span"])
    t.check(tip.z > -.7 * tip.length, "a stowed rigid wing spreads to flap")
    reset()
    rig = builder.build(test_rigs.humanoid(), "preview")["rig"]
    an = Animator(rig)
    an.play("walk")
    pitches = []
    for _ in range(120):
        an.step(1 / 60)
        st = an.legs[0]
        if not st["swinging"]:
            pitches.append(an._foot_roll(st)[0])
    hub = rig["spine"][rig["hub"]]
    an = Animator(rig)
    an.play("walk")
    heights = []
    for _ in range(240):
        an.step(1 / 60)
        heights.append(an.G[hub].o.y)
    t.check(an.rest[hub].y - sum(heights[60:]) / len(heights[60:]) < .06 * an.leg_len,
            "a walk carries the body near its standing height, the stride centred under the hips")
    an = Animator(rig)
    an.play("run")
    flight, stance = [], []
    for _ in range(240):
        an.step(1 / 60)
        (flight if all(st["swinging"] for st in an.legs) else stance).append(an.G[hub].o.y)
    t.check(flight and max(flight) > max(stance), "a run has a flight phase with no foot down, the body rising through it")
    an = Animator(rig)
    an.play("walk")
    pitches = []
    for _ in range(120):
        an.step(1 / 60)
        st = an.legs[0]
        if not st["swinging"]:
            pitches.append(an._foot_roll(st)[0])
    t.check(an.legs[0]["l"].get("stance") == "plantigrade" and min(pitches) < -.05 and max(pitches) > .1,
            f"a plantigrade foot lands on its heel and leaves from its toe (pitch {min(pitches):.2f}..{max(pitches):.2f})")
    reset()
    recipe, errors = ops.apply_all(test_rigs.quadruped(), [
        {"op": "add_part", "uid": "gill", "part": "hinged_gill_cover", "u": .85, "theta": 0}])
    t.check(not errors, f"a gill cover attaches {errors}")
    rig = builder.build(recipe, "preview")["rig"]
    gills = [jw for p in rig["parts"] for jw in p["jaws"] if jw.get("role") == "gill"]
    t.check(gills, "a hinged piece carries its role into the rig")
    if gills:
        an = Animator(rig)
        an.play("idle")
        seen = set()
        for _ in range(90):
            an.step(1 / 30)
            seen.add(round(an._hinge_open("gill", 0.0, 1.0, 0.0), 2))
        t.check(max(seen) - min(seen) > .5, "a gill cover breathes while idle")


def test_all_clips(t):
    """Every clip every test rig offers: no single-frame joint pops, nothing below the
    ground, and the clip visibly moves the creature."""
    from globberator import baker
    from globberator.animator import write_pose, available_clips
    makers = {**{name: make for name, (make, _) in test_rigs.LEGGED.items()},
              "legless": test_rigs.legless, "metaball_swimmer": test_rigs.metaball_swimmer,
              "metaball_flyer": test_rigs.metaball_flyer}
    for label, make in makers.items():
        reset()
        result = builder.build(make(), "preview")
        arm, rig = result["armature"], result["rig"]
        meshes = baker.skinned_meshes(arm)
        size = max(rig["leg_len"], rig.get("body_len", 0.0), 2 * rig["body_h"], 1e-3)
        for clip in available_clips(rig):
            if clip in ("swim", "swim_turn"):
                continue       # in water, below the ground plane by design

            class Track:
                def __init__(self):
                    self.frames, self.lowest = [], math.inf

                def add(self, anim):
                    self.frames.append([anim.G[b].o.copy() for b in range(len(anim.rest))])
                    if len(self.frames) % 3 == 1:
                        write_pose(arm, anim)
                        bpy.context.view_layer.update()
                        self.lowest = min(self.lowest, min(p.y for p in baker.skin_points(meshes)))
            track = Track()
            baker._record(arm, rig, clip, tracker=track)
            frames = track.frames
            steps = [max((a - b).length for a, b in zip(f1, f0)) for f0, f1 in zip(frames, frames[1:])]
            worst = 0.0
            for k in range(1, len(steps) - 1):
                neighbours = (steps[k - 1] + steps[k + 1]) * .5
                if steps[k] > .01 * size:
                    worst = max(worst, steps[k] / max(neighbours, 1e-6))
            moved = max((max((a - b).length for a, b in zip(f, frames[0])) for f in frames), default=0.0)
            t.check(worst <= 3.0, f"{label} {clip} has no single-frame pops (worst step {worst:.2f}x its neighbours)")
            t.check(track.lowest >= -.005 * size, f"{label} {clip} stays above the ground ({track.lowest:+.4f})")
            if clip != "idle":
                t.check(moved > .02 * size, f"{label} {clip} visibly moves ({moved / size:.3f} of body size)")


def run(fast=False):
    t = T()
    t0 = time.time()
    from tests import docs_check
    docs_check.check(t)
    import unittest
    from tests.blender.workspace_safety import WorkspaceSafety
    suite = unittest.defaultTestLoader.loadTestsFromTestCase(WorkspaceSafety)
    t.check(unittest.TextTestRunner().run(suite).wasSuccessful(), "workspace saves and status")
    test_recipes(t)
    test_placement(t)
    test_ops(t)
    test_research_library(t)
    test_isolated_edits(t)
    test_review_fixes(t)
    test_hoof_groove(t)
    test_character_compile(t)
    test_catalog_search(t)
    test_humanoid_gait(t)
    test_arm_motion(t)
    test_gait_scale(t)
    test_humanoid_joins(t)
    test_solid_assembly(t)
    test_parts(t, fast)
    test_animation(t)
    test_single_leg_hop(t)
    test_build_and_export(t)
    test_library_catalog_original(t)
    test_library_motion(t)
    test_save_clip(t)
    test_review_checks(t)
    test_local_parts(t)
    test_terrain_and_reach(t)
    test_directional_motion(t)
    test_path_walk_pacing(t)
    test_leg_pose(t)
    test_leg_outline(t)
    test_wings(t)
    test_all_clips(t)
    test_motion_data(t)
    test_part_files(t)
    test_tip_sockets(t)
    from tests import phase_e_pose, phase_e_proportions, phase_e_surface
    phase_e_surface.check(t)
    phase_e_proportions.check_all(t.check, catalog.PARTS)
    phase_e_pose.check(t)
    from tests import bat_membrane, limb_anatomy
    limb_anatomy.check(t)
    bat_membrane.check(t)
    from tests import phase_f_bipeds, phase_f_knuckle, phase_f_many_legs, phase_f_parts
    from tests import phase_f_paw_contact, phase_f_transitions, phase_f_walk
    phase_f_parts.check(t)
    phase_f_bipeds.check(t)
    phase_f_many_legs.check(t)
    phase_f_walk.check(t)
    phase_f_transitions.check(t)
    phase_f_knuckle.check(t)
    phase_f_paw_contact.check(t)
    test_slither(t)
    print("tests: %d passed, %d failed (%.0fs)" % (t.passed, len(t.failed), time.time() - t0))
    for f in t.failed:
        print("  -", f)
    return 1 if t.failed else 0
