"""Fit the stock gliding sheet between two pairs of legs, the neck and tail."""
import numpy as np
from mathutils import Vector


def anchors(builder, instance):
    # A centered dorsal sheet on a flying quadruped uses the host's actual seats.
    # Preserve explicit placement or sizing and the free-standing stock part.
    if (builder.recipe.get("locomotion") != "flight" or instance["on"] != "body"
            or instance["u"] != .5 or instance["theta"] != 90 or instance["offset"]
            or any(instance["rot"]) or instance["scale"] != 1 or instance["params"]["size"] != 1):
        return None
    legs = [l for l in builder.limbs if l["role"] == "leg"]
    if len(legs) != 4:
        return None
    paired = {}
    for side in (-1, 1):
        pair = sorted((l for l in legs if l["side"] == side), key=lambda l: l["u"])
        if len(pair) != 2 or pair[0]["u"] >= pair[1]["u"]:
            return None
        paired[side] = pair
    tail = next((l for l in builder.limbs if l["role"] == "tail" and not l["side"]), None)
    # Seat the leading edge at the base of the neck just ahead of the
    # shoulders. A cranial endpoint sweeps the sheet across the moving face.
    shoulder_u = max(pair[-1]["u"] for pair in paired.values())
    neck = builder.spine.at(shoulder_u + .2 * (1. - shoulder_u))
    neck_bone = builder.spine_bone_at(neck["v"])
    rear = builder.spine.at(0.)
    tail_seat = (rear["p"], builder.spine_bones[0])
    if tail:
        # Use the first mobile tail joint. The rest of the tail extends freely.
        tail_seat = tail["joints"][1], tail["bones"][1]

    guides = []
    seats, centers = {}, {}
    for side, pair in paired.items():
        seats[side] = [tail_seat]
        centers[side] = [tail_seat]
        for limb in pair:
            k = max(1, len(limb["joints"]) - 2)
            point = limb["joints"][k]
            guide = builder.add_bone(f'{instance["uid"]}_{limb["name"]}_seat',
                                     limb["parent_bone"], point, point + Vector((0, .025, 0)))
            guides.append((guide, limb["bones"][k]))
            seats[side].append((point, guide))
            centers[side].append((builder.spine.at(limb["u"])["p"], limb["parent_bone"]))
        seats[side].append((neck["p"], neck_bone))
        centers[side].append(seats[side][-1])
    return seats, centers, guides


def fit(vertices, attachment):
    seats, centers, _ = attachment
    # Longitudinal stations of the authored margin: tail, ankle, wrist, neck.
    stations = (-.427, -.180, .071, .228)
    widths = (.011, .318, .339, .061)
    points, bindings = [], []
    for vertex in vertices:
        side = 1 if vertex.x >= 0 else -1
        span = np.interp(vertex.z, stations, range(4))
        k = min(2, int(span))
        t = span - k
        a, b = seats[side][k:k + 2]
        edge = a[0].lerp(b[0], t)
        inside, outside = centers[side][k:k + 2]
        center = inside[0].lerp(outside[0], t)
        q = min(1., abs(vertex.x) / np.interp(vertex.z, stations, widths))
        point = center.lerp(edge, q)
        # Keep both stock surfaces, camber and gathered flank relief.
        point.y += vertex.y * (1 - q * .9)
        point.x += .015 * vertex.x
        points.append(point)
        row = {}
        for bone, weight in ((inside[1], (1 - t) * (1 - q)),
                             (outside[1], t * (1 - q)),
                             (a[1], (1 - t) * q), (b[1], t * q)):
            if weight > 0:
                row[bone] = row.get(bone, 0.) + weight
        bindings.append(tuple(row.items()))
    return points, bindings
