"""Check walk/run changes from both sides of single support at 60 Hz."""
from pathlib import Path
import sys

import bpy
import numpy as np
from mathutils import Vector

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from globberator import baker
from globberator.animator import Animator, write_pose
from globberator.cli import build, reset
from tests.phase_e_fit import evaluated_positions
from tests.phase_f_bipeds import MAX_DRIFT, owner_indices, recipe

DT = 1 / 60


def _probes(result):
    mesh = result["parts"]
    rest = evaluated_positions(mesh)
    probes = {}
    for leg in result["rig"]["limbs"]:
        if leg["role"] != "leg":
            continue
        indices = owner_indices(result, leg, -1)
        points = rest[indices] - leg["joints"][-1]
        probes[leg["side"]] = {k: indices[np.linalg.norm(points - v, axis=1).argmin()]
                               for k, v in leg["contacts"].items()}
    return rest, probes


def _trial(result, rest, probes, source, target, side, api):
    rig = result["rig"]
    anim = Animator(rig)
    anim.play(source)
    loaded = next(leg for leg in anim.legs if leg["side"] == side)
    opposite = next(leg for leg in anim.legs if leg["side"] != side)
    wrist = next(arm for arm in anim.arms if arm["side"] == side)
    hub = rig["spine"][rig["hub"]]

    def joints():
        return np.array([anim.world @ anim.G[b].o for b in (hub, wrist["bones"][-1])]) / anim.leg_len

    for _ in range(400):
        previous = joints()
        anim.step(DT)
        if (anim.gait_clock >= 3 and not loaded["swinging"] and opposite["swinging"]
                and .43 <= loaded["stance_t"] <= .55):
            break
    else:
        raise AssertionError(f"No single-support midstance for {source}, side {side}")

    anchors = {}
    drift = 0.

    def skin_contacts():
        nonlocal drift
        write_pose(result["armature"], anim)
        bpy.context.view_layer.update()
        mesh = result["parts"].evaluated_get(bpy.context.evaluated_depsgraph_get()).data
        points = []
        for leg in anim.legs:
            s = leg["side"]
            patch = "heel" if leg["stance_t"] < .15 else "toe" if leg["stance_t"] > .6 else "sole"
            index = probes[s][patch]
            x, y, z = mesh.vertices[int(index)].co
            world = np.array(anim.world @ Vector((x, z, -y)))
            points.append(world)
            if leg["swinging"]:
                anchors.pop(s, None)
            else:
                registered = world - (rest[index] - rest[probes[s]["sole"]])
                anchor = anchors.setdefault(s, registered.copy())
                drift = max(drift, np.linalg.norm(registered - anchor) / anim.leg_len)
        return np.array(points)

    start = anim.gait_clock
    history = [previous, joints()]
    skin_before = skin_contacts()
    if api == "drive":
        anim.drive(1., 0., target == "run")
    elif api == "play":
        anim.play(target)
    # Changing the command itself takes no time. It must not move the skeleton
    # or the material foot vertices, even if it changes the desired speed.
    assert np.allclose(joints(), history[-1], atol=1.e-6, rtol=0)
    assert np.allclose(skin_contacts(), skin_before, atol=1.e-6 * anim.leg_len, rtol=0)
    coordination = {s: [] for s in probes}
    phases = []
    while anim.gait_clock - start < 1:
        anim.step(DT)
        history.append(joints())
        phases.append(loaded["phase"])
        skin_contacts()
        for arm in anim.arms:
            leg = arm["gait_leg"]
            fwd = anim.G[hub].b.col[2]
            hand = anim.G[arm["bones"][-1]].o - anim.G[arm["bones"][0]].o
            foot = anim.G[leg["bones"][-1]].o - anim.G[leg["bones"][0]].o
            coordination[arm["side"]].append([hand.dot(fwd), foot.dot(fwd)])
    steps = np.diff(history, axis=0)
    travel = np.linalg.norm(steps[1:], axis=2)
    changes = np.linalg.norm(np.diff(steps, axis=0), axis=2) / DT
    return dict(phases=np.asarray(phases), steps=travel, velocity_changes=changes,
                first_step=travel[0], first_velocity_change=changes[0],
                peak_step=travel.max(axis=0), peak_velocity_change=changes.max(axis=0),
                drift=drift, correlation=min(np.corrcoef(np.array(row).T)[0, 1] for row in coordination.values()))


def _repeated_commands(t, rig):
    # A game can issue the same input each tick, change it again before the
    # first transfer completes, or select the same clip twice in one tick.
    for source, target in (("walk", "run"), ("run", "walk")):
        anim = Animator(rig)
        anim.play(source)
        for _ in range(120):
            anim.step(DT)
        for frame in range(75):
            requested = target if frame < 16 else source
            before = [p.o.copy() for p in anim.G]
            prints = [leg["plant"].copy() for leg in anim.legs]
            clock = anim.gait_clock
            anim.drive(1., 0., requested == "run")
            anim.play(requested)
            anim.play(requested)
            assert anim.gait_clock == clock
            assert all((a - b.o).length < 1.e-7 for a, b in zip(before, anim.G))
            assert all((a - l["plant"]).length < 1.e-7 for a, l in zip(prints, anim.legs))
            anim.step(DT)
            if frame == 15:
                assert 0 < anim.run_weight < 1
        t.check(anim.run_weight == float(source == "run"), f"repeated gait commands settle after reversal to {source}")


def _directional_changes(t, rig):
    for course in ("left", "fwd_right", "turn_left"):
        for source, target in (("walk", "run"), ("run", "walk")):
            clip = f"{target}_{course}"
            once, held = Animator(rig), Animator(rig)
            for anim in (once, held):
                anim.play(f"{source}_{course}")
                anim.step(.1)
                clock, speed, turn = anim.gait_clock, anim.speed, anim.turn
                prints = [leg["plant"].copy() for leg in anim.legs]
                pose = [p.o.copy() for p in anim.G]
                anim.play(clip)
                assert (anim.gait_clock, anim.speed, anim.turn) == (clock, speed, turn)
                assert all((p - leg["plant"]).length < 1.e-7 for p, leg in zip(prints, anim.legs))
                assert all((p - bone.o).length < 1.e-7 for p, bone in zip(pose, anim.G))
            cold = Animator(rig)
            cold.play(clip)
            assert abs(once.target_speed - cold.speed) < 1.e-7
            assert abs(once.target_turn - cold.turn) < 1.e-7
            for _ in range(75):
                held.play(clip)
                held.step(DT)
                once.step(DT)
                assert abs(once.speed - held.speed) < 1.e-7
                assert all((p.o - q.o).length < 1.e-6 for p, q in zip(once.G, held.G))
            t.check(held.run_weight == float(target == "run"),
                    f"{source} to {clip} keeps its active stride under repeated clip selection")


def _cold_bake(t, result, clip):
    anim = Animator(result["rig"])
    anim.play(clip)
    weight = float(clip == "run")
    speed = anim.run_speed if weight else anim.walk_speed
    poses, seconds, loop, travel = baker._record(result["armature"], result["rig"], clip)
    assert loop and poses[0] == poses[-1]
    assert anim.run_weight == weight and abs(anim.speed - speed) < 1.e-7
    t.check(abs(seconds - 1 / anim._freq(clip)) < 1.e-7
            and abs(travel[-1][2] - speed * seconds) < 1.e-4 * anim.leg_len,
            f"fresh {clip} bake starts at its steady speed and exports one complete stride")


def check(t):
    reset()
    result = build(recipe("conventional"), "preview")
    rest, probes = _probes(result)
    _repeated_commands(t, result["rig"])
    _directional_changes(t, result["rig"])
    for clip in ("walk", "run"):
        _cold_bake(t, result, clip)
    for side in (-1, 1):
        steady = {g: _trial(result, rest, probes, g, g, side, "steady") for g in ("walk", "run")}
        peak_step = np.maximum(steady["walk"]["peak_step"], steady["run"]["peak_step"])
        peak_change = np.maximum(steady["walk"]["peak_velocity_change"], steady["run"]["peak_velocity_change"])
        phases = np.concatenate([r["phases"] for r in steady.values()])
        steps = np.concatenate([r["steps"] for r in steady.values()])
        changes = np.concatenate([r["velocity_changes"] for r in steady.values()])
        for source, target in (("walk", "run"), ("run", "walk")):
            for api in ("drive", "play"):
                row = _trial(result, rest, probes, source, target, side, api)
                label = f"{api} {source} to {target}, loaded side {side}"
                ref = steady[source]
                # Position is in leg lengths, velocity in leg lengths per second.
                # At the first tick allow 0.5% L of travel and 0.25 L/s velocity
                # change beyond continuing the source gait at the same phase.
                t.check(np.all(row["first_step"] <= ref["first_step"] + .005)
                        and np.all(row["first_velocity_change"] <= ref["first_velocity_change"] + .25),
                        f"{label} pelvis and wrist continue smoothly at the switch")
                t.check(np.all(row["peak_step"] <= 1.25 * peak_step + .002)
                        and np.all(row["peak_velocity_change"] <= 1.25 * peak_change + .25),
                        f"{label} pelvis and wrist stay within the steady-stride motion envelope")
                # Compare each individual tick with both steady gaits in the same
                # 6%-wide phase neighborhood on either side (2–4 samples at 60 Hz).
                # The absolute allowances accommodate acceleration between gaits.
                local_step, local_change = [], []
                for ph in row["phases"]:
                    nearby = np.abs((phases - ph + .5) % 1.0 - .5) <= .06
                    local_step.append(steps[nearby].max(axis=0))
                    local_change.append(changes[nearby].max(axis=0))
                t.check(np.all(row["steps"] <= 1.25 * np.asarray(local_step) + .01)
                        and np.all(row["velocity_changes"] <= 1.25 * np.asarray(local_change) + .35),
                        f"{label} tracks the steady pelvis and wrist velocity envelopes at matched phases")
                t.check(row["drift"] <= MAX_DRIFT and row["correlation"] < -.5,
                        f"{label} holds the loaded skin and keeps opposite arm swing "
                        f"(drift {row['drift']:.2%}, correlation {row['correlation']:.2f})")


if __name__ == "__main__":
    from tests.suite import T
    result = T()
    check(result)
    print(f"{result.passed} passed, {len(result.failed)} failed")
    raise SystemExit(bool(result.failed))
