"""Landmarks for default locomotor and manipulation families, in recipe coordinates."""
import math

import numpy as np
from mathutils import Vector

from globberator import builder, catalog, finish, sockets
from globberator.spine import Spine
from tests import rigs
from globberator.parts import pilots
from tests.limb_anatomy import section_radius


def principal_extents(points):
    """Box along the finished vertex cloud's principal axes, independent of rest-plane tilt."""
    centered = points - np.mean(points, axis=0)
    axes = np.linalg.eigh(centered.T @ centered)[1]
    return np.sort(np.ptp(centered @ axes, axis=0))


def _joint_spans(part):
    return np.asarray(part.preset(part.defaults())["segments"])


def _section_points(regions, center, normal, reach):
    """Edge intersections in the local section, excluding distant turns of a coiled shaft."""
    hits = []
    for _, vertices, faces in regions:
        xyz = np.asarray(vertices)
        depths = (xyz - center) @ normal
        for face in faces:
            for a, b in zip(face, (*face[1:], face[0])):
                da, db = depths[a], depths[b]
                if (da < 0) != (db < 0):
                    hit = xyz[a] + (xyz[b] - xyz[a]) * (da / (da - db))
                    if np.linalg.norm(hit - center) < reach:
                        hits.append(hit)
    return np.asarray(hits)


def _hydrostatic_taper(part, spans):
    _, regions = finish.part_regions(part, part.defaults())
    lengths = np.linalg.norm(spans, axis=1)
    distances = np.r_[0., np.cumsum(lengths)]
    radii = []
    for fraction in (.25, .75):
        at = fraction * distances[-1]
        idx = np.searchsorted(distances, at) - 1
        axis = spans[idx] / lengths[idx]
        center = spans[:idx].sum(axis=0) + axis * (at - distances[idx])
        radii.append(section_radius(regions["self"], Vector(center), Vector(axis)))
    return math.degrees(2 * math.atan2(radii[0] - radii[1], .5 * distances[-1]))


def _armor(part):
    # Each circumferential control polygon belongs to one cross section. Locate
    # the middle crest there before measuring its corresponding finished skin.
    cage, faces = part.build(part.defaults()).pieces["self"].cage("skin")
    sides = len(next(face for face in faces if len(face) > 4))
    rings = np.asarray(cage).reshape(-1, sides, 3)
    widths = np.ptp(rings[:, :, 0], axis=1)
    crests = np.flatnonzero((widths[1:-1] > widths[:-2]) & (widths[1:-1] > widths[2:])) + 1
    station = crests[len(crests) // 2]
    centers = rings.mean(axis=1)
    tangent = centers[station + 1] - centers[station - 1]
    tangent /= np.linalg.norm(tangent)
    radial = np.cross((1., 0., 0.), tangent)
    center = centers[station]
    radius = np.linalg.norm(rings[station] - center, axis=1).max()
    _, regions = finish.part_regions(part, part.defaults())
    cuts = _section_points(regions["self"], center, tangent, 1.25 * radius)
    return {"armor crest count": len(crests),
            "midtail depth/breadth": np.ptp(cuts @ radial) / np.ptp(cuts[:, 0])}


def _mounted_human_foot(leg, spans):
    tip = catalog.get(leg.socket["default_tip"])
    scale = leg.preset(leg.defaults())["radii"][-1] / tip.mount["radius"]
    frame = sockets.basis(leg.socket["normal"], leg.socket["forward"])
    foot = np.asarray([frame @ v * scale for v in builder.part_points(tip, tip.defaults(), seated=True)])
    foot_length = np.ptp(foot[:, 2])
    fraction = (foot[:, 2] - foot[:, 2].min()) / foot_length
    metatarsals = foot[(fraction >= .57) & (fraction <= .80)]
    return {"mounted foot length/leg length": foot_length / np.linalg.norm(spans, axis=1).sum(),
            "forefoot breadth/foot length": np.ptp(metatarsals[:, 0]) / foot_length}


def _human_leg(part, spans):
    total = np.linalg.norm(spans, axis=1).sum()
    thigh, shank = map(Vector, spans)
    _, regions = finish.part_regions(part, part.defaults())
    values = _mounted_human_foot(part, spans)
    for name, center, axis in (("thigh", thigh * .20, thigh),
                               ("calf", thigh + shank * .32, shank),
                               ("ankle", thigh + shank * .94, shank)):
        radius = section_radius(regions["self"], center, axis.normalized())
        values[f"{name} equivalent radius/leg length"] = radius / total
    return values


def _human_hand():
    hand = catalog.get("hand_basic")
    pts = np.asarray(builder.part_points(hand, {**hand.defaults(), "curl": 0.}))
    at_knuckles = pts[(pts[:, 2] > .058) & (pts[:, 2] < .073) & (pts[:, 1] > -.012)]
    length = pts[:, 2].max()
    upper_arm = np.linalg.norm(_joint_spans(catalog.get("arm_grasping"))[0])
    return {"extended palm breadth/hand length": np.ptp(at_knuckles[:, 0]) / length,
            "extended hand length/upper arm": length / upper_arm}


def _cat_tail(part):
    # Use one fixed cat-sized host and one recorded recipe scale. The denominator
    # is independent of the resulting tail, so a changed tail can fail the band.
    recipe = rigs._recipe("cat tail reference", rigs._tube(6, .46, .045, base=.15))
    recipe = rigs._build(recipe, [{"op": "add_limb", "uid": "tail", "family": part.id,
                                   "u": 0., "theta": 90., "scale": .35}])
    host = builder.Builder(recipe, "preview")
    host.resolve_limbs(Spine(host.recipe["spine"]))
    joints = np.asarray(next(limb["joints"] for limb in host.limbs if limb["uid"] == "tail"))
    arc = np.linalg.norm(np.diff(joints, axis=0), axis=1).sum()
    return arc / (recipe["spine"][-1]["z"] - recipe["spine"][0]["z"])


def _island_points(part, *, slot_name=None):
    """Separate the connected surfaces of a direct-method limb into point clouds."""
    from scipy.sparse import coo_matrix
    from scipy.sparse.csgraph import connected_components
    _, regions = finish.part_regions(part, part.defaults())
    clouds = []
    for slots in regions.values():
        for slot, vs, fs in slots:
            if (slot_name and slot != slot_name) or not len(vs):
                continue
            edges = [(a, b) for face in fs for a, b in zip(face, (*face[1:], face[0]))]
            first, second = np.array(edges).T
            graph = coo_matrix((np.ones(len(edges)), (first, second)), shape=(len(vs), len(vs)))
            count, labels = connected_components(graph, directed=False)
            points = np.asarray(vs)
            clouds.extend(points[labels == i] for i in range(count))
    return clouds


def _axial_blade(part, points):
    # Section the distal blade, excluding the rounded peduncle and pointed tip.
    _, regions = finish.part_regions(part, part.defaults())
    z = points[:, 2].max() - .75 * np.ptp(points[:, 2])
    cuts = _section_points(regions["self"], (0., 0., z), (0., 0., 1.), np.inf)
    return np.ptp(cuts[:, 0]) / np.ptp(cuts[:, 1])


# Regions encode anatomy independently of polygon layout and tessellation.
_TERMINAL_REGIONS = {
    "burrowing_forefoot": "keratin", "splayed_two_toe_sole": "keratin",
    "syndactyl_grooming_toes": "keratin", "suspensory_hook_manus": "keratin",
    "totipalmate_hallux_swim_web": "keratin", "partially_fused_perching_foot": "keratin",
    "split_axis_bark_grip_foot": "keratin", "free_climbing_wing_digits": "keratin",
    "talons": "claw", "claws": "claw", "opposed_toe_bundles": "claws",
    "nail_rim_cushion_foot": "keratin",
}


def _appendage_landmarks(part, points):
    pid = part.id
    if pid in _TERMINAL_REGIONS:
        nails = _island_points(part, slot_name=_TERMINAL_REGIONS[pid])
        heights = [v[:, 2].max() for v in nails]
        return {"separate terminal nails": len(nails),
                "terminal fore-aft spread/foot length": np.ptp(heights) / np.ptp(points[:, 2])}
    if pid in {"segmented_spinelet_dorsal", "serial_caudal_finlets"}:
        _, regions = finish.part_regions(part, part.defaults())
        blades = [np.vstack([v for _, v, _ in slots])
                  for slots in regions.values() if any(len(v) for _, v, _ in slots)]
        heights = [np.ptp(v[:, 1]) for v in blades]
        return {"separate fin elements": len(heights),
                "shortest/tallest fin element": min(heights) / max(heights)}
    if pid == "byssal_tether_fan":
        threads = _island_points(part, slot_name="threads")
        plaques = _island_points(part, slot_name="plaques")
        return {"plaques per tether": len(plaques) / len(threads),
                "largest plaque breadth/longest tether":
                    max(principal_extents(p)[1] for p in plaques) /
                    max(principal_extents(t)[-1] for t in threads)}
    if pid == "subumbrella_velarial_shelf":
        xz = points[:, (0, 2)]
        center = (xz.min(axis=0) + xz.max(axis=0)) * .5
        opening = 2. * np.linalg.norm(xz - center, axis=1).min()
        return {"clear aperture/bell width": opening / np.ptp(xz[:, 0])}
    if pid == "goby_pelvic_disc":
        xz = points[:, (0, 2)]
        radial_distance = np.linalg.norm(xz - np.mean([xz.min(axis=0), xz.max(axis=0)],axis=0), axis=1)
        center = points[radial_distance < .2 * radial_distance.max()]
        depth = center[:, 1].min() - points[:, 1].min()
        return {"recess depth/disc diameter": depth / np.ptp(xz[:, 0])}
    return {}


def measure(part, card, points):
    """Only returned values named by this family's targets are asserted by the runner."""
    if part.category not in {"locomotion", "manipulation"}:
        return {}
    low, middle, high = principal_extents(points)
    values = {"least/greatest span": low / high, "middle/greatest span": middle / high}
    values.update(_appendage_landmarks(part, points))
    pid = part.id
    if part.preset:
        spans = _joint_spans(part)
        lengths = np.linalg.norm(spans, axis=1)
        for i, a in enumerate(lengths[:3]):
            for j, b in enumerate(lengths[:3]):
                if i != j:
                    values[f"span {i+1}/span {j+1}"] = a / b
        if pid == "tail_segmented":
            values["first article/chain"] = lengths[0] / lengths.sum()
            values["last article/chain"] = lengths[-1] / lengths.sum()
        elif pid == "arm_hydrostatic":
            values["shaft taper degrees"] = _hydrostatic_taper(part, spans)
        elif pid == "seahorse_grasping_tail":
            values.update(_armor(part))
        elif pid == "leg_plantigrade":
            values.update(_human_leg(part, spans))
        elif pid == "arm_grasping":
            values.update(_human_hand())
        elif pid == "tail_flexible":
            values["mounted tail/head-body length"] = _cat_tail(part)
        elif pid == "bat_flight_wing":
            # These are articulated spar polylines in the default, open wing.
            paths = pilots.bat_finger_paths()
            for digit, index in (("III", 0), ("V", -1)):
                points_on_spar = np.asarray(paths[index][0])
                arc = np.linalg.norm(np.diff(points_on_spar, axis=0), axis=1).sum()
                values[f"digit {digit}/forearm"] = arc / lengths[1]
        elif pid == "avian_swim_flipper":
            _, regions = finish.part_regions(part, part.defaults())
            x = points[:, 0].min() + .35 * np.ptp(points[:, 0])
            cuts = _section_points(regions["self"], (x, 0, 0), (1, 0, 0), np.inf)
            values["blade thickness/chord"] = np.ptp(cuts[:, 1]) / np.ptp(cuts[:, 2])
        elif pid == "pincer_limb":
            ctx, regions = finish.part_regions(part, part.defaults())
            pivot = np.asarray(ctx.pivots["jaw"])
            jaw = np.vstack([vertices for _, vertices, _ in regions["jaw"]])
            carpus = spans[:3].sum(axis=0)
            values["dactylus/palm"] = np.linalg.norm(jaw-pivot, axis=1).max() / np.linalg.norm(pivot-carpus)

    if pid == "foot_plantigrade":
        length = np.ptp(points[:, 2])
        toe_fraction = (points[:, 2] - points[:, 2].min()) / length
        front = points[(toe_fraction >= .57) & (toe_fraction <= .80)]
        values["forefoot breadth/foot length"] = np.ptp(front[:, 0]) / length
    elif pid == "hand_basic":
        values.update(_human_hand())
    elif pid in {"joined_terminal_median_fin_rim", "solid_axial_swim_paddle"}:
        values["distal blade thickness/depth"] = _axial_blade(part, points)
    elif pid == "detached_pectoral_walking_rays":
        _, regions = finish.part_regions(part, part.defaults())
        rays = [np.vstack([v for _, v, _ in slots]) for name, slots in regions.items() if name != "self"]
        values["walking ray count"] = len(rays)
        values["thickest walking ray/reach"] = max(principal_extents(ray)[0] /
                                                   principal_extents(ray)[-1] for ray in rays)
    elif pid == "petalled_pusher_foot":
        islands = _island_points(part)
        # A petal flares to a flat blade; the axial pretarsus and hook have a
        # substantially rounder cross section. Inspect the four broadest faces.
        dimensions = [principal_extents(island) for island in islands]
        blades = sorted(dimensions, key=lambda d: d[1] / d[0], reverse=True)[:4]
        values["least pusher petal breadth/thickness"] = min(d[1] / d[0] for d in blades)
    elif pid == "hooked_soft_abdominal_proleg":
        islands = sorted(_island_points(part), key=lambda s: principal_extents(s)[-1])
        foot = islands.pop()
        values["longest crochet/proleg width"] = max(principal_extents(i)[-1] for i in islands) / np.ptp(foot[:, 0])
    elif pid in {"paw_padded", "paw_digitigrade"}:
        x, y, z = points.T
        heights = [min(y[(z > -.02) & (z < .072)])]
        for side in (-1, 1):
            heights.append(min(y[(z > .10) & (side * x > 0) & (side * x < .047)]))
        values["pad height spread/paw length"] = np.ptp(heights) / np.ptp(z)
    return values
