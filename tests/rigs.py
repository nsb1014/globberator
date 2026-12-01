"""Structural test rigs built only from the part library and the rules below.

Each rig exercises one code path (a leg count, a foot type, a tail chain, ball
hips, wings, a legless body, a construction mode). Limbs are library families
with their own measured joint chains; bodies are plain tubes. No number here is
taken from any creature recipe. These rigs are not designs and must not be used
as templates for creatures.

Rules, with L the chosen leg family's chain length at size 1:
* A horizontal trunk is 1.6 L long with radius 0.28 L; ends taper to 75% so the
  tube closes.
* An upright trunk is 0.9 L tall with radius 0.24 L. Its bottom ring keeps full
  width (it is the pelvis) and only the top tapers.
* Legs on a horizontal trunk sit on the lower flank (theta -55): one pair at 20%
  and one at 80% of the trunk, extra pairs evenly between.
* Upright bodies put the legs at the sides of the bottom ring (u 0.2, the first
  full-width station) and the arms at the sides of the last full-width station
  (u 0.72).
* Parts sit where their anatomy says (eyes at the front end), at default controls.
"""
from globberator import catalog, ops
from globberator import recipe as R

FLANK = -55.0


def chain_length(family):
    """Length of a library limb family's default joint chain."""
    part = catalog.get(family)
    chain = part.preset(part.defaults())
    return sum((x * x + y * y + z * z) ** .5 for x, y, z in chain["segments"])


def _tube(count, length, radius, *, upright=False, base=0.0):
    rings = []
    for i in range(count):
        s = i / (count - 1)
        tapered = i == count - 1 or (i == 0 and not upright)
        r = radius * (.75 if tapered else 1.0)
        if upright:
            rings.append({"y": round(base + length * s, 4), "z": 0.0, "w": round(r, 4), "h": round(r, 4)})
        else:
            rings.append({"y": round(base, 4), "z": round(length * (s - .5), 4), "w": round(r, 4), "h": round(r, 4)})
    return rings


def _recipe(name, spine, construction="solid", **fields):
    r = R.default_recipe()
    r.update(name=name, spine=spine, limbs=[], parts=[], **fields)
    if construction is None:
        r.pop("construction", None)
    else:
        r["construction"] = construction
    return r


def _build(r, operations):
    out, errors = ops.apply_all(r, operations)
    if errors:
        raise ValueError(f"{r['name']} test rig: {errors}")
    return out


def _trunk(name, family, construction="solid", **fields):
    L = chain_length(family)
    return _recipe(name, _tube(8, 1.6 * L, .28 * L, base=1.2 * L), construction, **fields), L


def _leg_pairs(family, pairs, prefix="leg", **extra):
    stations = [.8, .2] if pairs == 2 else [.2 + .6 * i / max(pairs - 1, 1) for i in range(pairs)]
    names = ["fore", "hind"] if pairs == 2 else [f"{prefix}{i}" for i in range(pairs)]
    return [{"op": "add_limb", "uid": uid, "family": family, "u": round(u, 3), "theta": FLANK, **extra}
            for uid, u in zip(names, stations)]


def quadruped(construction="solid"):
    """Four hoofed digitigrade legs (`fore`, `hind`) and a flexible `tail`."""
    r, _ = _trunk("quadruped", "leg_digitigrade", construction)
    return _build(r, [
        *_leg_pairs("leg_digitigrade", 2, tip="foot_hoof"),
        {"op": "add_limb", "uid": "tail", "family": "tail_flexible", "u": .02, "theta": 90},
        {"op": "add_part", "uid": "eyes", "part": "eye_camera", "u": .95, "theta": 30},
        {"op": "add_part", "uid": "ears", "part": "ear_pinna", "u": .9, "theta": 55},
        {"op": "add_part", "uid": "horns", "part": "horn_sweep", "u": .93, "theta": 65},
    ])


def knuckle_walker():
    """A level trunk on plantigrade hind feet and fully folded, wrist-mounted hands."""
    r, _ = _trunk("knuckle_walker", "leg_plantigrade")
    return _build(r, [
        {"op": "add_limb", "uid": "hind", "family": "leg_plantigrade", "u": .2, "theta": -25},
        {"op": "add_limb", "uid": "fore", "family": "arm_grasping", "u": .8, "theta": -25,
         "scale": 1.15, "tip_params": {"knuckle_walk": 1}},
    ])


def pawed_quadruped():
    """Four digitigrade legs with their own paws."""
    r, _ = _trunk("pawed_quadruped", "leg_digitigrade")
    return _build(r, _leg_pairs("leg_digitigrade", 2))


def humanoid(construction="solid"):
    """Upright trunk with a plantigrade `leg` pair and an `arm` pair (arm_grasping)."""
    L = chain_length("leg_plantigrade")
    r = _recipe("humanoid", _tube(6, .9 * L, .24 * L, upright=True, base=1.05 * L), construction, gait="humanoid")
    return _build(r, [
        {"op": "add_limb", "uid": "leg", "family": "leg_plantigrade", "u": .2, "theta": 0},
        {"op": "add_limb", "uid": "arm", "family": "arm_grasping", "u": .72, "theta": 0},
        {"op": "add_part", "uid": "eyes", "part": "eye_camera", "u": .97, "theta": -70},
    ])


def ball_hip_humanoid(construction="solid"):
    """The humanoid with custom-chain legs, to exercise rotating ball hips.

    Ball hips, root blending and glute shaping apply to limbs with their own
    segments, so the legs copy the plantigrade family's default chain and radii
    and end in a padded foot.
    """
    L = chain_length("leg_plantigrade")
    part = catalog.get("leg_plantigrade")
    chain = part.preset(part.defaults())
    r = _recipe("ball_hip_humanoid", _tube(6, .9 * L, .24 * L, upright=True, base=1.05 * L), construction,
                gait="humanoid")
    return _build(r, [
        {"op": "add_limb", "uid": "leg", "u": .2, "theta": 0, "ball_hip": True,
         "segments": chain["segments"], "radii": chain["radii"], "tip": "paw_padded"},
        {"op": "add_limb", "uid": "arm", "family": "arm_grasping", "u": .72, "theta": 0},
    ])


def legged(pairs, name=None):
    """`pairs` reflected arthropod leg pairs spread along the trunk."""
    r, _ = _trunk(name or f"legs{2 * pairs}", "leg_arthropod")
    return _build(r, _leg_pairs("leg_arthropod", pairs))


def clawed_hexapod():
    """Six arthropod legs plus a grasping arm pair ending in pincers (not legs)."""
    r, _ = _trunk("clawed_hexapod", "leg_arthropod")
    return _build(r, [*_leg_pairs("leg_arthropod", 3),
                      {"op": "add_limb", "uid": "claw", "family": "arm_grasping", "u": .92, "theta": -20,
                       "tip": "hand_pincer"}])


def hopper():
    """A single leg on the midline: a straight two-segment chain under the trunk centre."""
    L = chain_length("leg_digitigrade")
    r = _recipe("hopper", _tube(7, 1.4 * L, .3 * L, base=1.0 * L))
    leg = {"op": "add_limb", "uid": "leg", "u": .5, "theta": -90,
           "segments": [[0, -.5 * L, .08 * L], [0, -.5 * L, -.08 * L]],   # knee slightly forward
           "radii": [.12 * L, .09 * L, .07 * L], "tip": "foot_hoof", "tip_params": {"split": 0}}
    return _build(r, [leg])


def winged_biped():
    """Two bird legs plus a feathered wing pair; the wing may report fit warnings."""
    r, _ = _trunk("winged_biped", "leg_bird")
    return _build(r, [
        {"op": "add_limb", "uid": "leg", "family": "leg_bird", "u": .35, "theta": FLANK},
        {"op": "add_limb", "uid": "wing", "family": "wing_feathered", "u": .65, "theta": 10},
    ])


def winged_quadruped():
    """Four digitigrade legs plus bat wing and spike surface parts."""
    r, _ = _trunk("winged_quadruped", "leg_digitigrade")
    return _build(r, [*_leg_pairs("leg_digitigrade", 2),
                      {"op": "add_part", "uid": "wings", "part": "wing_bat", "u": .65, "theta": 60},
                      {"op": "add_part", "uid": "spikes", "part": "spike", "u": .5, "theta": 90}])


def legless():
    """A long legless body on the original skin construction."""
    r = _recipe("legless", _tube(10, 4.0, .16), construction=None)
    return _build(r, [{"op": "add_part", "uid": "eyes", "part": "eye_camera", "u": .96, "theta": 30}])


def metaball_swimmer():
    """Soft-skin trunk with flukes and paired fins for the vertical swim profile."""
    r = _recipe("metaball_swimmer", _tube(10, 2.4, .22, base=.6), "metaball", locomotion="axial_vertical", ground_y=0)
    return _build(r, [{"op": "add_part", "uid": "flukes", "part": "flukes_cetacean", "u": .02, "theta": 90},
                      {"op": "add_part", "uid": "fins", "part": "fin_paired", "u": .7, "theta": -45}])


def metaball_flyer():
    """Soft-skin trunk with bat flight wings and short legs ending in bat feet."""
    r = _recipe("metaball_flyer", _tube(8, .9, .12, base=.55), "metaball", locomotion="flight", ground_y=0)
    return _build(r, [
        {"op": "add_limb", "uid": "wing", "family": "bat_flight_wing", "u": .55, "theta": 8},
        {"op": "add_limb", "uid": "hind_leg", "u": .15, "theta": FLANK,
         "segments": [[0, -.1, -.05], [0, -.08, -.05]], "radii": [.04, .03, .02], "root_blend": 1,
         "tip": "bat_hindfoot"},
    ])


# Rigs built, normalized and animated by the suite, with their expected leg counts.
LEGGED = {
    "quadruped": (quadruped, 4),
    "pawed_quadruped": (pawed_quadruped, 4),
    "humanoid": (humanoid, 2),
    "ball_hip_humanoid": (lambda: ball_hip_humanoid(None), 2),
    "hexapod": (lambda: legged(3), 6),
    "octopod": (lambda: legged(4), 8),
    "clawed_hexapod": (clawed_hexapod, 6),
    "hopper": (hopper, 1),
    "winged_biped": (winged_biped, 2),
    "winged_quadruped": (winged_quadruped, 4),
    "legless": (legless, 0),
}
