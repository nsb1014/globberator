"""Plain structural rigs for the automated tests.

Each rig exists to exercise one code path: a leg count, a tip type, a tail
chain, ball hips, wings, a legless body or a construction mode. The geometry is
deliberately undesigned: uniform spine rings, straight limb segments and only
the parts a check needs. These are not creature designs and must not be used as
templates. Build real creatures from the part library and the animation library.
"""
from copy import deepcopy

from globberator import ops
from globberator import recipe as R


def _spine(count, length, y, radius, end=.75, rise=0.0):
    """Evenly spaced rings along +Z, slimmer at both ends."""
    rings = []
    for i in range(count):
        s = i / (count - 1)
        scale = end if i in (0, count - 1) else 1.0
        rings.append({"y": round(y + rise * s, 4), "z": round(-length / 2 + length * s, 4),
                      "w": round(radius * scale, 4), "h": round(radius * scale, 4)})
    return rings


def _leg(uid, u, theta, tip, length=.78, radius=.11, tip_params=None, **extra):
    """A straight three-segment leg that drops to the ground with a slight knee."""
    drop = length / 3
    limb = {"uid": uid, "u": u, "theta": theta,
            "segments": [[.06, -drop, .06], [0, -drop, -.08], [0, -drop, .04]],
            "radii": [radius, radius * .8, radius * .65, radius * .55],
            "tip": tip, "tip_params": tip_params or {"size": 1.0}}
    limb.update(extra)
    return limb


def _base(name, spine, construction="solid", **fields):
    r = R.default_recipe()
    r.update(name=name, spine=spine, limbs=[], parts=[], **fields)
    if construction is None:
        r.pop("construction", None)
    else:
        r["construction"] = construction
    return r


def _finish(r, operations=()):
    out, errors = ops.apply_all(r, list(operations))
    if errors:
        raise ValueError(f"{r['name']} test rig: {errors}")
    return out


def legged(pairs, tip="foot_spike", name=None, length=.78):
    """`pairs` reflected leg pairs spread along a level body."""
    r = _base(name or f"legs{2 * pairs}", _spine(8, 2.0, .95, .3))
    for i in range(pairs):
        u = .25 + .5 * i / max(pairs - 1, 1) if pairs > 1 else .45
        r["limbs"].append(_leg(f"leg{i}", round(u, 3), -40, tip, length=length))
    return _finish(r)


def quadruped(construction="solid"):
    """Four hoofed legs (`fore`, `hind`) and a flexible `tail` chain."""
    r = _base("quadruped", _spine(8, 2.2, 1.0, .32), construction)
    r["limbs"] = [
        _leg("hind", .2, -40, "foot_hoof", length=.86, radius=.13, tip_params={"size": 1.2}),
        _leg("fore", .72, -40, "foot_hoof", length=.86, radius=.13, tip_params={"size": 1.2}),
        {"uid": "tail", "u": .01, "theta": 90, "motion": "tail", "tip": "", "tip_params": {},
         "segments": [[0, -.06, -.2]] * 4, "radii": [.07, .06, .05, .04, .035]},
    ]
    r["parts"] = [
        {"uid": "eyes", "part": "eye_camera", "u": .95, "theta": 30, "params": {}},
        {"uid": "ears", "part": "ear_leaf", "u": .9, "theta": 50, "params": {}},
        {"uid": "horns", "part": "horn_sweep", "u": .93, "theta": 60, "params": {}},
    ]
    return _finish(r)


def humanoid(construction="solid"):
    """Upright body with ball-hip `leg` pair and `arm` pair ending in hands."""
    # Pelvis, torso and neck rings stacked on a vertical axis. The pelvis must be wide
    # enough to seat the ball hips.
    rings = [(1.05, .34, .22), (1.3, .36, .25), (1.55, .4, .27), (1.8, .42, .27), (2.0, .2, .2), (2.15, .22, .22)]
    spine = [{"y": y, "z": 0.0, "w": w, "h": h} for y, w, h in rings]
    r = _base("humanoid", spine, construction, gait="humanoid")
    r["limbs"] = [
        {"uid": "leg", "ball_hip": True, "ball_hip_inset": .25, "u": .1, "theta": -10,
         "segments": [[.06, -.36, .1], [0, -.3, -.2], [0, -.26, .08]],
         "radii": [.16, .12, .08, .07], "tip": "foot_hoof", "tip_params": {"size": 1.1, "split": 0}},
        {"uid": "arm", "root_blend": 1.0, "u": .62, "theta": 5,
         "segments": [[.2, -.3, 0], [.04, -.32, .1]], "radii": [.13, .1, .075],
         "tip": "hand_basic", "tip_params": {"size": 1.1}},
    ]
    r["parts"] = [{"uid": "eyes", "part": "eye_camera", "u": .95, "theta": -60, "params": {}}]
    return _finish(r)


def hopper():
    """A single central leg."""
    r = _base("hopper", _spine(7, 1.8, 1.0, .3))
    leg = _leg("leg", .45, -90, "foot_hoof", length=.8, radius=.14, tip_params={"size": 1.4, "split": 0})
    leg["segments"] = [[0, y, z] for _, y, z in leg["segments"]]  # straight on the midline: one leg
    r["limbs"] = [leg]
    return _finish(r)


def winged_biped():
    """Two legs plus a feathered wing limb; the wing may report fit warnings."""
    r = _base("winged_biped", _spine(8, 1.6, 1.1, .26))
    r["limbs"] = [
        _leg("leg", .3, -25, "foot_claw", length=.9),
        {"uid": "wing", "family": "wing_feathered", "u": .6, "theta": -8, "params": {}},
    ]
    return _finish(r)


def winged_quadruped():
    """Four padded legs plus surface wing and spike parts."""
    r = _base("winged_quadruped", _spine(10, 3.0, 1.0, .3))
    r["limbs"] = [_leg("hind", .3, -35, "paw_padded"), _leg("fore", .65, -40, "paw_padded")]
    r["parts"] = [
        {"uid": "wings", "part": "wing_bat", "u": .62, "theta": 60, "params": {}},
        {"uid": "spikes", "part": "spike", "u": .5, "theta": 90, "params": {}},
    ]
    return _finish(r)


def clawed_hexapod():
    """Six spiked legs plus a pincer arm pair that is not counted as legs."""
    r = deepcopy(legged(3, "foot_spike", "clawed_hexapod"))
    r["limbs"].append({"uid": "claw", "u": .85, "theta": -20, "segments": [[.3, .1, .2], [.2, -.05, .2]],
                       "radii": [.12, .1, .09], "tip": "hand_pincer", "tip_params": {"size": 1.5}})
    return _finish(r)


def legless():
    """A long legless body on the original skin construction."""
    r = _base("legless", _spine(8, 3.2, .25, .14, end=.4), construction=None)
    r["parts"] = [{"uid": "eyes", "part": "eye_slit", "u": .95, "theta": 30, "params": {}}]
    return _finish(r)


def metaball_swimmer():
    """Soft-skin body with a fluke for the vertical swim profile."""
    r = _base("metaball_swimmer", _spine(10, 2.4, .6, .22, end=.3), "metaball",
              locomotion="axial_vertical", ground_y=0)
    r["parts"] = [{"uid": "flukes", "part": "flukes_cetacean", "u": .02, "theta": 90, "params": {}},
                  {"uid": "fins", "part": "fin_paired", "u": .7, "theta": -45, "params": {}}]
    return _finish(r)


def metaball_flyer():
    """Soft-skin body with bat wing limbs for the flight profile."""
    r = _base("metaball_flyer", _spine(8, .9, .55, .12, end=.6), "metaball", locomotion="flight", ground_y=0)
    r["limbs"] = [
        {"uid": "wing", "family": "bat_flight_wing", "u": .55, "theta": 8, "params": {}},
        {"uid": "hind_leg", "u": .17, "theta": -21, "segments": [[.08, -.03, -.09], [.04, -.01, -.09]],
         "radii": [.05, .035, .023], "root_blend": 1, "tip": "bat_hindfoot"},
    ]
    return _finish(r)


# Rigs built, normalized and animated by the suite, with their expected leg counts.
LEGGED = {
    "quadruped": (quadruped, 4),
    "humanoid": (humanoid, 2),
    "hexapod": (lambda: legged(3), 6),
    "octopod": (lambda: legged(4), 8),
    "clawed_hexapod": (clawed_hexapod, 6),
    "hopper": (hopper, 1),
    "winged_biped": (winged_biped, 2),
    "winged_quadruped": (winged_quadruped, 4),
    "legless": (legless, 0),
}
