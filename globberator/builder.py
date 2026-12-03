"""Recipe -> Blender creature.

Produces, in a collection:
  <name>_rig    armature (rest pose = neutral stance), recipe + rig data as custom props
  <name>_skin   ONE fused sculpted surface: body sweep, limbs and every skin-slot part
                region (bulges, brows, cheeks, lids, paws, hands...) voxel-remeshed together,
                smoothed and decimated, with a neutral clay surface
  <name>_parts  finished detail regions (eyes, horns, hooves, teeth, fins...), rigid-skinned

All internal math uses recipe coordinates (+Y up, +Z forward). kit.to_blender
converts at object creation; the armature lives in Blender coordinates.
"""
import json
import math

import bpy
import numpy as np
from mathutils import Vector, Matrix, Euler
from mathutils.bvhtree import BVHTree
from scipy.spatial import cKDTree
from scipy.sparse import csr_matrix
from scipy.sparse.csgraph import dijkstra

from . import catalog, file_format, finish, glide_membrane, kit, part_info, sockets, wing_fold, wrist
from . import recipe as R
from .spine import Spine, up_of, RIGHT, BACK

UP = Vector((0, 1, 0))
MIRROR = Matrix.Diagonal((-1.0, 1.0, 1.0, 1.0))
C3 = Matrix(((1, 0, 0), (0, 0, -1), (0, 1, 0)))   # recipe -> Blender rotation
C4 = C3.to_4x4()


def frame(y_dir, z_hint):
    """Orthonormal basis (columns x, y, z) with y along y_dir, z close to z_hint."""
    y = y_dir.normalized()
    z = z_hint - y * z_hint.dot(y)
    if z.length < 0.2:
        z = UP - y * UP.dot(y)
        if z.length < 0.2:
            z = RIGHT - y * RIGHT.dot(y)
    z.normalize()
    x = y.cross(z).normalized()
    return Matrix((x, y, z)).transposed()


def xform(basis3, origin):
    m = basis3.to_4x4()
    m.translation = origin
    return m


def part_points(part, params, *, seated=False):
    """Surface points of a built part in its own frame (sculpted regions where it has them)."""
    ctx = part.build(params, seated=seated)
    if any(pc.finish_for(slot) in finish.SCULPT_LEVELS
           for pc in ctx.pieces.values() for slot in pc.slots()):
        _, regions = finish.part_regions(part, params, assembly=True, seated=seated)
        return [v for piece in regions.values() for _, verts, _ in piece for v in verts]
    return [p for pc in ctx.pieces.values() for p in pc.cage()[0]]


def underside_contacts(pts):
    """Heel, sole and toe of the points within 15% of their height of the lowest one (+Z forward)."""
    low, high = min(p.y for p in pts), max(p.y for p in pts)
    band = [p for p in pts if p.y <= low + .15 * (high - low)]
    sole = sum(band, Vector()) / len(band)
    heel, toe = min(band, key=lambda p: p.z), max(band, key=lambda p: p.z)
    return {"heel": heel.copy(), "sole": Vector((sole.x, low, sole.z)), "toe": toe.copy()}


def measure_tip(part, points, frame, scale, radius, length, targets):
    """Measure installed extents in the socket frame and the load band in recipe space."""
    fitted = np.asarray(points, dtype=float) * scale
    width, height, depth = np.ptp(fitted, axis=0)
    oriented = fitted @ np.asarray(frame).T
    band = oriented[oriented[:, 1] <= oriented[:, 1].min() + .002 * length]
    values = {"width": width, "height": height, "length": depth,
              "width/socket diameter": width / (2 * radius), "length/limb length": depth / length,
              "width/length": width / depth, "height/length": height / depth, "width/height": width / height}
    card = (part_info.load(part.id) or {}).get("spec_card", {})
    ranges = {row["metric"]: [row["min"], row["max"]] for row in card.get("default_proportions", [])}
    ranges.update(targets)
    return {"part": part.id, "socket_radius": radius, "auto_scale": scale,
            "dimensions": values, "contact_extent": np.ptp(band[:, [0, 2]], axis=0).tolist(),
            "ranges": ranges, "unmeasured": sorted(ranges.keys() - values.keys()),
            "warnings": [f"{key} {values[key]:.4g} outside [{lo}, {hi}]"
                         for key, (lo, hi) in ranges.items() if key in values and not lo <= values[key] <= hi]}


def walking_sole_z(points, frame, scale, leg_length):
    """Fore-aft center of the fitted foot material within 0.2% of leg length of the floor."""
    fitted = np.asarray(points) @ np.asarray(frame).T * scale
    band = fitted[fitted[:, 1] <= fitted[:, 1].min() + .002 * leg_length]
    return float(band[:, 2].mean())


def pad_roll_surface(points, frame, scale):
    """Fitted surface vertices supporting a toe pad as its pitch changes.

    Store only vertices that can meet the floor over the digitigrade strike,
    roll and recovery range. Reflection keeps the same support heights.
    """
    xyz = np.asarray(points)
    support = set()
    for angle in range(-24, 25, 2):
        posed = frame @ Matrix.Rotation(math.radians(angle), 3, 'X')
        support.add(int(np.argmin(xyz @ np.asarray(posed[1]))))
    return [list(frame @ points[i] * scale) for i in sorted(support)]


def part_ground_contacts(part, params, basis=None, *, seated=False):
    pts = part_points(part, params, seated=seated)
    if basis is not None:
        pts = [basis @ p for p in pts]
    if not pts:
        return Vector((0, -0.1, 0)), Vector((0, -0.1, 0))
    lo = min(p.y for p in pts)
    low = [p for p in pts if p.y < lo + 0.012]
    c = sum(low, Vector((0, 0, 0))) / len(low)
    toe = max(p.z for p in pts if p.y <= lo + 1e-6)
    return Vector((c.x, lo, c.z)), Vector((c.x, lo, toe))


def hinge_role(part, name):
    """The action that drives a part's hinged piece (part_info.HINGE_ROLES)."""
    return part_info.motion(part.id).get("hinges", {}).get(name, "jaw")


def _per_joint(values, count):
    """A per-inner-joint list resampled to `count` joints (a part's controls can change its joint count)."""
    if len(values) == count or not values:
        return list(values)
    return [values[round(k * (len(values) - 1) / max(count - 1, 1))] for k in range(count)]


def limb_motion(family, tip, inner, scale, recipe_limits=None, foot=None):
    """The rig fields a limb takes from its parts' motion data (globberator/data/parts).

    `foot` is the heel, sole and toe of the foot as built, relative to the chain's end.

    joint_limits: signed [min, max] bend in degrees per inner joint, positive toward the
    joint's rest bend side; the recipe's bend_limits replace the family's where given.
    states: the bend of each inner joint in each state (None keeps the rest bend).
    limb_role, stance, and for a foot tip its contacts (heel, sole, toe in the tip's frame).
    """
    out = {}
    motion = part_info.motion(family.id) if family else {}
    root_range = motion.get("root", {}).get("range_deg")
    if root_range:
        out["root_range"] = root_range
    limits = _per_joint([j["bend_deg"] for j in motion.get("joints", [])], inner)
    if recipe_limits:
        limits = [given if given is not None else (limits[k] if k < len(limits) else None)
                  for k, given in enumerate(recipe_limits)]
    if limits:
        out["joint_limits"] = limits
        kinds = _per_joint([j["type"] in ("ball", "hydrostatic") for j in motion.get("joints", [])], inner)
        out["joint_any"] = [bool(kinds[k]) if k < len(kinds) and (not recipe_limits or k >= len(recipe_limits)
                                                                     or recipe_limits[k] is None) else False
                            for k in range(len(limits))]
    explicit_axes = [joint.get("axis") for joint in motion.get("joints", ())]
    if any(explicit_axes):
        out["joint_axes"] = _per_joint(explicit_axes, inner)
    states = motion.get("states")
    if states:
        resolved = {}
        for name in states:
            state, seen = states[name], {name}
            while isinstance(state, str) and state != "rest" and state not in seen:
                seen.add(state)
                state = states.get(state, "rest")
            resolved[name] = (_per_joint(state["bend"], inner) if isinstance(state, dict) else [None] * inner)
        out["states"] = resolved
    if motion.get("role"):
        out["limb_role"] = motion["role"]
    tip_motion = part_info.motion(tip.id) if tip else {}
    stance = tip_motion.get("stance") or motion.get("stance")
    if stance:
        out["stance"] = stance
    if foot is not None:
        out["contacts"] = {k: list(v) for k, v in foot.items()}
    return out


def part_sole(part, params, basis=None):
    return part_ground_contacts(part, params, basis)[0]


def limb_weights(vertices, joints, bones):
    """Blend a detailed region over the adjacent joints of its own chain."""
    vertices = np.asarray(vertices, dtype=float)
    a = np.asarray(joints[:-1], dtype=float)
    directions = np.asarray(joints[1:], dtype=float) - a
    offset = vertices[:, None] - a
    progress = np.clip(np.einsum("nsc,sc->ns", offset, directions)
                       / np.einsum("sc,sc->s", directions, directions), 0, 1)
    delta = offset - progress[..., None] * directions
    segment = np.einsum("nsc,nsc->ns", delta, delta).argmin(axis=1)
    t = progress[np.arange(len(vertices)), segment]
    return blend_chain_positions(t + segment, bones)


def ring_weights(vertices, faces, joints, bones):
    """Follow successive armor rings even where the coiled tip approaches the base."""
    neighbors = [set() for _ in vertices]
    for face in faces:
        for a, b in zip(face, (*face[1:], face[0])):
            neighbors[a].add(b)
            neighbors[b].add(a)
    # The cage ends in two n-gons. Subdivision turns each cap into a fan.
    caps = [face for face in faces if len(face) > 4]
    if not caps:
        caps = [(i,) for i, adjacent in enumerate(neighbors) if len(adjacent) > 4]
    root = min(caps, key=lambda cap: (sum((vertices[i] for i in cap), Vector()) / len(cap) - joints[0]).length)
    depth = np.full(len(vertices), -1)
    frontier = set(root)
    level = 0
    while frontier:
        depth[list(frontier)] = level
        frontier = {j for i in frontier for j in neighbors[i] if depth[j] < 0}
        level += 1
    # Each link carries the rings around its center. Adjacent links share the bend.
    positions = np.maximum(0, depth / depth.max() * (len(joints) - 1) - .5)
    return blend_chain_positions(positions, bones)


def blend_chain_positions(positions, bones):
    result = []
    for k in positions:
        left = int(k)
        right = min(left + 1, len(bones) - 1)
        f = k - left
        right_weight = f * f * (3 - 2 * f)
        row = ((bones[left], 1 - right_weight), (bones[right], right_weight))
        result.append(tuple((bone, weight) for bone, weight in row if weight > 1e-6))
    return result


def shell_weights(vertices, faces, joints, bones, ground=False, rooted=False, radii=None):
    """Each hard tail segment follows one hinge instead of bending across it.

    A separate piece (a shell plate) follows the one segment nearest its centre. A
    single continuous piece that runs along several segments, such as a lofted arm,
    is not a plate: binding it to one bone would carry the whole limb with that bone,
    so it blends over its chain's joints instead (see limb_weights).
    """
    neighbors = [set() for _ in vertices]
    for face in faces:
        for a, b in zip(face, (*face[1:], face[0])):
            neighbors[a].add(b)
            neighbors[b].add(a)
    centers = [a.lerp(b, .5) for a, b in zip(joints, joints[1:])]
    weights = [None] * len(vertices)
    for seed in range(len(vertices)):
        if weights[seed] is not None:
            continue
        component, queue = {seed}, [seed]
        while queue:
            added = neighbors[queue.pop()] - component
            component.update(added)
            queue.extend(added)
        members = sorted(component)
        distances = _segment_distances_squared([vertices[i] for i in members], joints)
        if rooted:
            # A flight feather rotates as a unit at its follicle on the wing.
            anchor = members[distances.min(axis=1).argmin()]
            row = limb_weights([vertices[anchor]], joints, bones)[0]
            for i in members:
                weights[i] = row
            continue
        nearest = distances.argmin(axis=1)
        counts = np.bincount(nearest, minlength=len(centers))
        if len(centers) > 1 and np.sort(counts)[-2] > .15 * len(members):
            for i, row in zip(members, joint_weights([vertices[i] for i in members], joints, bones, ground=ground, radii=radii)):
                weights[i] = row
            continue
        center = sum((vertices[i] for i in component), Vector((0, 0, 0))) / len(component)
        joint = min(range(len(centers)), key=lambda i: (centers[i] - center).length_squared)
        bone = bones[joint]
        if len(bones) > len(centers) and joint == len(centers) - 1:
            # A piece past the final joint (a toe, claw or finger) follows the end bone,
            # which the animator keeps planted or aims, not the last segment.
            a, b = joints[-2], joints[-1]
            if (center.y < b.y) if ground else (center - a).dot(b - a) > (b - a).length_squared:
                bone = bones[-1]
        for i in component:
            weights[i] = ((bone, 1.0),)
    return weights


def joint_weights(vertices, joints, bones, zone=.12, ground=False, radii=None, supports=()):
    """Each segment follows its own bone, blending only near the joints.

    Blend across the bisector of consecutive segments. The base half-width is
    `zone` times the shorter segment. Measured radii widen transitions on thick
    lofts while leaving the center of each shaft rigid.

    With `ground` (legs), the end bone takes what lies below the final joint at rest:
    the foot, toes or claw, whichever way the toes point.
    """
    points = np.asarray(vertices, dtype=float)
    joints = np.asarray(joints, dtype=float)
    spans = np.diff(joints, axis=0)
    lengths = np.linalg.norm(spans, axis=1)
    directions = spans / np.maximum(lengths, 1e-9)[:, None]
    remaining = np.ones(len(points))
    columns = []
    for i in range(len(spans) - 1):
        axis = directions[i] + directions[i + 1]
        axis = axis / np.linalg.norm(axis) if np.linalg.norm(axis) > 1e-6 else directions[i]
        span = min(lengths[i], lengths[i + 1])
        half = (.46 if i < len(supports) else zone) * span
        if radii is not None:
            # A thick continuous loft needs room on both sides of the pivot.
            # Keep the centers of the two shafts under their own bone.
            half = max(half, min(2 * radii[i + 1], .48 * span))
        t = np.clip(.5 + (points - joints[i + 1]) @ axis / (2 * half), 0, 1)
        fraction = t * t * (3 - 2 * t)
        if i < len(supports):
            # The helper follows the bisector at full flexion; the elbow keeps
            # thickness while the two surrounding shafts turn independently.
            follow = 2 * fraction * (1 - fraction)
            columns.append(remaining * ((1 - fraction) ** 2))
            columns.append(remaining * follow)
            remaining = remaining * fraction ** 2
        else:
            columns.append(remaining * (1 - fraction))
            remaining = remaining * fraction
    if len(bones) > len(spans):
        # Bones are one per joint: the last one (a foot, hand or claw) carries everything
        # past the final joint, blended across a plane through it like the inner joints.
        # The tip is everything whose nearest point on the chain is the final joint itself
        # (toes run out sideways from it, not on down the last segment). The blend plane
        # bisects the last segment and the direction the tip extends.
        half = zone * lengths[-1]
        if radii is not None:
            half = max(half, min(2 * radii[-1], .48 * lengths[-1]))
        offset = points[:, None] - joints[:-1]
        progress = np.einsum("nsc,sc->ns", offset, spans) / np.maximum(lengths ** 2, 1e-12)
        clipped = np.clip(progress, 0, 1)
        gap = offset - clipped[..., None] * spans
        nearest = np.einsum("nsc,nsc->ns", gap, gap).argmin(axis=1)
        tip = points[(nearest == len(spans) - 1) & (progress[:, -1] >= 1)]
        axis = directions[-1]
        if ground:
            axis = np.array([0.0, -1.0, 0.0])
        elif len(tip):
            reach = tip.mean(axis=0) - joints[-1]
            if np.linalg.norm(reach) > 1e-9:
                bisector = axis + reach / np.linalg.norm(reach)
                if np.linalg.norm(bisector) > 1e-6:
                    axis = bisector / np.linalg.norm(bisector)
        t = np.clip(.5 + (points - joints[-1]) @ axis / (2 * half), 0, 1)
        fraction = t * t * (3 - 2 * t)
        columns.append(remaining * (1 - fraction))
        remaining = remaining * fraction
    columns.append(remaining)
    owners = list(bones)
    for index, support in reversed(list(enumerate(supports))):
        owners.insert(index + 1, support)
    return [tuple((owners[k], round(float(c[i]), 3)) for k, c in enumerate(columns) if c[i] > 1e-3)
            for i in range(len(points))]


def toe_ownership(vertices, foot_points, limb):
    """Keep the distal toe rays on the foot as the ankle flexes.

    The authored foot envelope separates a long or backward-facing ray from a
    nearby shaft. Inside that envelope the shank fades into the ankle pad.
    """
    radius = limb["radii"][-1]
    ankle = limb["joints"][-1]
    axis = (ankle - limb["joints"][-2]).normalized()
    offset = np.asarray(vertices) - ankle
    along = offset @ axis
    across = np.linalg.norm(offset - along[:, None] * axis, axis=1)
    distance, _ = cKDTree(np.asarray(foot_points)).query(vertices)
    near = np.clip(1.5 - distance / radius, 0., 1.)
    reach = np.clip(.5 + (along + across) / (2 * radius), 0., 1.)
    return near * near * (3 - 2 * near) * reach * reach * (3 - 2 * reach)


def _segment_distances_squared(vertices, joints):
    """Squared distance from each vertex to each finite chain segment."""
    vertices = np.asarray(vertices, dtype=float)
    a = np.asarray(joints[:-1], dtype=float)
    directions = np.asarray(joints[1:], dtype=float) - a
    offset = vertices[:, None] - a
    progress = np.clip(np.einsum("nsc,sc->ns", offset, directions)
                       / np.einsum("sc,sc->s", directions, directions), 0, 1)
    delta = offset - progress[..., None] * directions
    return np.einsum("nsc,nsc->ns", delta, delta)


class Builder:
    rigid_surfaces = False
    deform_surface_chains = False

    def __init__(self, src, quality="final"):
        self.recipe, self.warnings = R.normalize(src)
        self.quality = quality
        self.names, self.parents, self.rest, self.tails = [], [], [], []
        self.limbs, self.parts_rig = [], []
        self.skin_prims = []        # [(verts, faces)] recipe coords
        self.wing_guides = []
        self.details = []           # [(verts, faces, bone)]
        self.core = next((p for p in self.recipe["parts"] if catalog.get(p["part"]).attach == "core"), None)
        self.rim_bone = None
        self.core_geometry = None
        if self.core:
            part = catalog.get(self.core["part"])
            _, regions = finish.part_regions(part, self.core["params"])
            self.core_geometry = next((v, f) for slot, v, f in regions["self"] if slot == "skin")
            self.core_bvh = BVHTree.FromPolygons(*self.core_geometry)
            if self.core["part"] == "bell_radial":
                points = np.asarray(self.core_geometry[0])
                self.bell_midpoint = Vector((points.max(axis=0) + points.min(axis=0)) * .5)
                self.bell_extents = Vector(np.ptp(points, axis=0) * .5)

    def core_origin(self, sp):
        return sp.at(0.5)["p"] + Vector((0, self.core["offset"], 0))

    def body_surface(self, sp, u, theta, offset=0.0):
        surface = sp.surface(u, theta, offset if not self.core else 0.0)
        if self.core:
            origin, scale = self.core_origin(sp), self.core["scale"]
            query = (surface["p"] - origin) / scale
            if self.core["part"] == "bell_radial":
                # Interpret the longitudinal station and cross-section angle
                # on the bell itself. A long proxy spine projects both front
                # flanks onto the same scallop when used as a nearest query.
                forward = 2 * u - 1
                section = math.sqrt(max(0., 1 - forward * forward))
                angle = math.radians(theta)
                direction = Vector((section * math.cos(angle), section * math.sin(angle), forward))
                query = self.bell_midpoint + Vector([a * b for a, b in zip(direction, self.bell_extents)])
            point, normal, _, _ = self.core_bvh.find_nearest(query)
            surface.update(p=origin + point * scale + normal * offset, n=normal)
        return surface

    def body_bottom(self, sp):
        if not self.core:
            return sp.bottom_y()
        return self.core_origin(sp).y + min(v.y for v in self.core_geometry[0]) * self.core["scale"]

    def fringe_mount(self, instance, rim_radius):

        radius = max(math.hypot(v.x, v.z) for v in self.core_geometry[0])
        steps = 120
        rim = []
        for i in range(steps):
            angle = math.tau * i / steps
            query = Vector((radius * math.cos(angle), 0, radius * math.sin(angle)))
            point, _, _, _ = self.core_bvh.find_nearest(query)
            rim.append((math.hypot(point.x, point.z), point.y))
        radius_model = rim_radius * instance["params"]["size"]
        origin, core_scale = self.core_origin(self.spine), self.core["scale"]

        def mount(vertex):
            angle = math.atan2(vertex.z, vertex.x)
            step = angle * steps / math.tau
            i = math.floor(step)
            a, b = rim[i % steps], rim[(i + 1) % steps]
            t = step - i
            r = core_scale * kit.lerp(a[0], b[0], t)
            r += (math.hypot(vertex.x, vertex.z) - radius_model) * instance["scale"]
            y = core_scale * kit.lerp(a[1], b[1], t) + vertex.y * instance["scale"] + instance["offset"]
            return origin + Vector((r * math.cos(angle), y, r * math.sin(angle)))
        return origin, mount

    # ---------------------------------------------------------- resolve
    def resolve_limbs(self, sp):
        for l in self.recipe["limbs"]:
            s = self.body_surface(sp, l["u"], l["theta"])
            scale = l["scale"]
            rotation = Euler([math.radians(a) for a in l["rot"]], "ZXY").to_matrix()
            radii = [radius * scale for radius in l["radii"]]
            family = catalog.get(l.get("family"))
            inset = family.root_inset if family else .5
            hip = s["p"] - s["n"] * radii[0] * inset
            joints = [hip]
            for sg in l["segments"]:
                joints.append(joints[-1] + (rotation @ Vector(sg)) * scale)
            part = catalog.get(l["tip"]) if l["tip"] else None
            host = family.socket if family else l.get("socket")
            kind = host["kind"] if host else (part.mount["kinds"][0] if part else "hand")
            socket_frame = rotation @ sockets.rest_frame(host, kind, l.get("socket_forward", l["segments"][-1]))
            tip_scale = radii[-1] / part.mount["radius"] if part else scale
            role, sole = "appendage", Vector((0, -radii[-1], 0))
            if family and family.cap == "foot":
                role = "leg"
                if part is None:
                    sole = part_sole(family, l["params"], rotation) * scale - (joints[-1] - hip)
            elif family and family.cap in ("hand", "grasp"):
                role = "arm"
            elif family and family.cap == "flap":
                role = "wing"
            elif family and family.cap == "paddle":
                role = "fin"
            # At full fold the hand presents a row of middle phalanges normal
            # to its distal axis. Intermediate folds remain manipulation poses.
            knuckles = (kind == "hand" and l["motion"] == "auto" and l["tip_params"].get("knuckle_walk") == 1.)
            if part is not None:
                if knuckles:
                    level = socket_frame.col[2].rotation_difference(-UP).to_matrix()
                    sole, _ = part_ground_contacts(part, l["tip_params"], level @ socket_frame, seated=True)
                    sole *= tip_scale
                    role = "arm"
                elif kind == "foot":
                    sole, _ = part_ground_contacts(part, l["tip_params"], socket_frame, seated=True)
                    role, sole = "leg", sole * tip_scale
                elif part.cap in ("hand", "grasp", "foot"):
                    role = "arm"
            if l["motion"] in ("tail", "fin", "wing"):
                role = l["motion"]
            # Off the midline, or on it with a shape that bends sideways: build a
            # reflected twin so the creature stays symmetric (a sideways leg on the
            # midline would otherwise be a single lopsided limb). Authored geometry is kept.
            bends = any(abs(j.x - hip.x) > 1e-4 for j in joints[1:])
            lateral = abs(abs(l["theta"]) - 90.0) > 1e-4 or (bends and not family)
            paired_hip = role == "leg" and lateral and self.recipe.get("gait") == "humanoid"
            ball_hip = paired_hip and l.get("ball_hip")
            if ball_hip:
                # Seat the ball and its pivot together without moving the
                # authored downstream joints in the rest pose.
                joints[0] = Vector((hip.x * (1 - l.get("ball_hip_inset", 0.0)), hip.y, hip.z))
            length = sum((joints[k] - joints[k - 1]).length for k in range(1, len(joints)))
            base = {"uid": l["uid"], "name": l["uid"], "u": l["u"], "v": s["v"], "joints": joints, "radii": radii,
                    "tip": l["tip"], "tip_params": l["tip_params"], "role": role, "has_foot": role == "leg" or knuckles,
                    "scale": scale, "sole_local": sole, "length": length, "mirrored": False,
                    "side": 1.0 if lateral else 0.0}
            if host or not family:
                base["socket"] = {"kind": kind, "joint": host["joint"] if host else "terminal",
                                  "radius": radii[-1], "frame": [list(row) for row in socket_frame]}
                base["tip_scale"] = tip_scale
            if part:
                points = part_points(part, l["tip_params"], seated=True)
                base["tip_fit"] = measure_tip(part, points, socket_frame, tip_scale, radii[-1], length,
                                              l.get("tip_fit_ranges", {}))
            if part and role == "arm":
                base["hand_reach"] = max(v.length for v in points) * tip_scale
                base["hand_width"] = max(math.hypot(v.x, v.y) for v in points) * tip_scale
            if part and part.mount.get("motion_cap"):
                base["motion_cap"] = part.mount["motion_cap"]
            foot = None
            if part is not None and kind == "foot":
                contacts = underside_contacts(points)
                # The sole's lowest material band can sit ahead of the generic
                # IK contact point, especially on short legs with wide boots.
                base["walk_sole_z"] = walking_sole_z(points, socket_frame, tip_scale, length)
                foot = {k: socket_frame @ v * tip_scale for k, v in contacts.items()}
            elif part is None and family and family.cap == "foot":
                end = joints[-1] - hip
                pts = [rotation @ v * scale - end for v in part_points(family, l["params"])]
                foot = underside_contacts(pts)
            base.update(limb_motion(family, part, len(joints) - 2, scale, l.get("bend_limits"), foot))
            if foot and part and base.get("stance") == "digitigrade":
                base["pad_roll_surface"] = pad_roll_surface(points, socket_frame, tip_scale)
            if knuckles:
                base["stance"] = "knuckle"
                base["knuckle_local"] = list(level.transposed() @ sole)
            if "joint_axes" in base:
                base["joint_axes"] = [list(rotation @ Vector(axis)) if axis else None for axis in base["joint_axes"]]
            if self.recipe.get("construction") == "metaball":
                if part:
                    base["tip_cap"] = part.cap
                if family:
                    base["family_cap"] = family.cap
            if family:
                base.update(family=family.id, params=l["params"], rot=l["rot"])
            if l.get("root_blend"):
                base["root_blend"] = l["root_blend"]
            if paired_hip:
                if ball_hip:
                    base["ball_radius"] = min(1.26 * radii[0], .76 * (joints[1] - joints[0]).length)
                elif l.get("glute_shape"):
                    base["glute_shape"] = l["glute_shape"]
            if l.get("root_blend") or self.recipe.get("gait") == "humanoid":
                base["root_normal"] = s["n"]
            self.limbs.append(base)
            if l.get("mirror") is False:
                base["side"] = 1.0 if hip.x > 1e-5 else -1.0 if hip.x < -1e-5 else 0.0
                base["single"] = True
            elif lateral:        # off the midline -> reflected twin (automatic)
                m = dict(base)
                m["joints"] = [Vector((-j.x, j.y, j.z)) for j in joints]
                if "joint_axes" in m:
                    # A hinge rotation axis is an axial vector under reflection.
                    m["joint_axes"] = [[a[0], -a[1], -a[2]] if a else None for a in base["joint_axes"]]
                if "socket" in m:
                    m["socket"] = {**base["socket"], "frame": [list(row) for row in MIRROR.to_3x3() @ socket_frame]}
                m["name"] = l["uid"] + "_m"
                m["mirrored"] = True
                m["side"] = -base["side"]
                m["sole_local"] = Vector((-sole.x, sole.y, sole.z))
                if "pad_roll_surface" in m:
                    m["pad_roll_surface"] = [[-x, y, z] for x, y, z in base["pad_roll_surface"]]
                if "knuckle_local" in m:
                    m["knuckle_local"] = list(MIRROR.to_3x3() @ Vector(base["knuckle_local"]))
                if "contacts" in m:
                    m["contacts"] = {k: [-v[0], v[1], v[2]] for k, v in m["contacts"].items()}
                if "root_normal" in m:
                    m["root_normal"] = MIRROR.to_3x3() @ m["root_normal"]
                self.limbs.append(m)
        for l in self.limbs:
            l["sole"] = l["joints"][-1] + l["sole_local"]

    def ground_level(self, sp):
        lowest = self.body_bottom(sp)
        foot_low = min([l["sole"].y for l in self.limbs if l["has_foot"]] or [float("inf")])
        for l in self.limbs:
            if l["role"] not in ("arm", "tail", "wing", "fin"):
                lowest = min(lowest, l["sole"].y)
        ground = foot_low if foot_low < float("inf") else lowest
        ground = self.recipe.get("ground_y", ground)
        for l in self.limbs:
            if l["role"] in ("arm", "tail", "wing", "fin") and not l["has_foot"]:
                continue
            gap = l["sole"].y - ground
            if l["has_foot"]:
                hip, end = l["joints"][0], l["joints"][-1]
                drop = hip.y - (ground - l["sole_local"].y)
                horiz = math.hypot(end.x - hip.x, end.z - hip.z)
                reach = math.hypot(drop, horiz)
                reachable = reach <= l["length"] + 1e-6
                if "knuckle_local" not in l:
                    reachable = reachable or gap <= max(0.06, 0.12 * l["length"]) or drop <= 0
                if reachable:
                    l["role"] = "leg"
                else:
                    self.warnings.append("limb %s cannot reach the ground (short by %.2f)" % (l["name"], reach - l["length"]))
                    l["role"] = "arm" if "knuckle_local" in l else "appendage"
            else:
                l["role"] = "leg" if gap <= max(0.06, 0.12 * l["length"]) else "appendage"
        return ground

    # ------------------------------------------------------------ bones
    def add_bone(self, name, parent, pos, tail):
        nm, k = name, 2
        while nm in self.names:
            nm = "%s_%d" % (name, k)
            k += 1
        self.names.append(nm)
        self.parents.append(parent)
        self.rest.append(pos.copy())
        self.tails.append(tail.copy())
        return len(self.names) - 1

    def spine_bone_at(self, v):
        return self.spine_bones[min(max(int(round(v)), 0), len(self.spine_bones) - 1)]

    def make_bones(self):
        sp = self.spine
        n = len(sp.vpos)
        self.add_bone("root", -1, Vector((0, 0, 0)), Vector((0, 0, 0.2)))
        legs = [l["v"] for l in self.limbs if l["role"] == "leg"]
        self.hub = min(max(int(round(sum(legs) / len(legs))), 0), n - 1) if legs else n // 2
        self.spine_bones = [0] * n

        def tail_toward(i, j):
            d = sp.vpos[j] - sp.vpos[i] if j != i else sp.at(1.0 if i == n - 1 else 0.0)["t"] * 0.2
            return sp.vpos[i] + (d if d.length > 1e-4 else Vector((0, 0, 0.1)))
        h = self.hub
        self.spine_bones[h] = self.add_bone("spine_%d" % h, 0, sp.vpos[h], tail_toward(h, min(h + 1, n - 1)))
        for i in range(h + 1, n):
            self.spine_bones[i] = self.add_bone("spine_%d" % i, self.spine_bones[i - 1], sp.vpos[i],
                                                tail_toward(i, i + 1) if i < n - 1 else sp.vpos[i] + sp.at(1.0)["t"] * sp.vw[i])
        for i in range(h - 1, -1, -1):
            self.spine_bones[i] = self.add_bone("spine_%d" % i, self.spine_bones[i + 1], sp.vpos[i],
                                                tail_toward(i, i - 1) if i > 0 else sp.vpos[i] - sp.at(0.0)["t"] * sp.vw[i])
        for l in self.limbs:
            l["parent_bone"] = self.spine_bone_at(l["v"])
            bones = []
            J = l["joints"]
            for k in range(len(J)):
                tail = J[k + 1] if k + 1 < len(J) else J[k] + (J[k] - J[k - 1]).normalized() * max(l["radii"][-1] * 1.5, 0.03)
                bones.append(self.add_bone("%s_%d" % (l["name"], k), l["parent_bone"] if k == 0 else bones[k - 1], J[k], tail))
            l["bones"] = bones
            if "socket" in l:
                l["socket"]["bone"] = bones[-1]
                l["socket"]["position"] = list(J[-1])
            if "ball_radius" in l or l.get("family") in ("wing_feathered", "arm_grasping"):
                l["joint_support"] = [
                    self.add_bone(f"{l['name']}_bend_{k}", bones[k], J[k], J[k + 1])
                    for k in range(1, len(bones) - 1)
                ]

        if self.core and self.core["part"] == "bell_radial":
            center = self.core_origin(sp)
            self.bell_radius = max(v.x for v in self.core_geometry[0]) * self.core["scale"]
            pivot = center + RIGHT * (.50 * self.bell_radius)
            self.rim_bone = self.add_bone("bell_rim", self.spine_bones[self.hub], pivot,
                                          center + RIGHT * self.bell_radius)

    # -------------------------------------------------------- geometry
    def body_prim(self):
        if self.core:
            verts, faces = self.core_geometry
            origin, scale = self.core_origin(self.spine), self.core["scale"]
            self.skin_prims.append(([origin + v * scale for v in verts], faces))
            return
        S = self.spine.samples
        segs = 40
        verts, faces = [], []
        idx = []
        for s in S:
            if s.get("tip"):
                idx.append([len(verts)])
                verts.append(s["p"].copy())
                continue
            up = up_of(s["t"])
            row = []
            for i in range(segs):
                a = 2 * math.pi * i / segs
                row.append(len(verts))
                verts.append(s["p"] + RIGHT * math.cos(a) * s["w"] + up * math.sin(a) * s["h"])
            idx.append(row)
        for k in range(len(idx) - 1):
            a, b = idx[k], idx[k + 1]
            for i in range(segs):
                j = (i + 1) % segs
                if len(a) == 1:
                    faces.append((a[0], b[j], b[i]))
                elif len(b) == 1:
                    faces.append((a[i], a[j], b[0]))
                else:
                    faces.append((a[i], a[j], b[j], b[i]))
        self.skin_prims.append((verts, faces))

    def limb_prim(self, l):
        if l.get("family"):
            self.research_limb_prim(l)
            return
        if "ball_radius" in l:
            self.ball_hip_prim(l)
            return
        J, rad = l["joints"], l["radii"]
        d0 = (J[1] - J[0]).normalized()
        blend = l.get("root_blend", 0.0)
        glute = l.get("glute_shape", 0.0)
        if blend:
            # Extend the same upper-limb loft into its host. Its buried rings
            # approach along the surface normal instead of exposing a round cap.
            r = rad[0]
            inward = l["root_normal"] * r
            pts = [(J[0] - d0 * r * 0.70).lerp(J[0] - inward * 1.15, blend),
                   (J[0] - d0 * r * 0.35).lerp(J[0] - inward * 0.48 - d0 * r * 0.24, blend)]
            rr = [r * (0.85 - 0.15 * blend), r * (0.93 + 0.17 * blend)]
        else:
            pts, rr = [J[0] - d0 * rad[0] * 0.7], [rad[0] * 0.85]
        for k in range(len(J) - 1):
            bulge = 1.18 if k < len(J) - 2 else 1.08
            pts += [J[k], J[k].lerp(J[k + 1], 0.45)]
            root_radius = rad[k] * (1 - .17 * glute) if k == 0 else rad[k]
            rr += [root_radius, (rad[k] + rad[k + 1]) * 0.5 * bulge]
        pts.append(J[-1])
        rr.append(rad[-1])
        pc = kit.Piece()
        pc.loft(pts, rr, sides=32 if glute else 24, density=7 if glute else 4)
        vertices, faces = pc.cage()
        if glute:
            # Form the rear mass on the thigh cage before fusing the limb at
            # its socket. The loft's centerline stays aligned to the leg.
            posterior = (d0 * d0.dot(BACK) - BACK).normalized()
            span = (J[1] - J[0]).length
            offsets = np.asarray(vertices) - np.asarray(J[0])
            t = offsets @ np.asarray(d0) / span
            seat = np.clip((t + .22) / .42, 0.0, 1.0)
            taper = np.clip((.85 - t) / .65, 0.0, 1.0)
            rear = np.clip((offsets @ np.asarray(posterior)) / (.85 * rad[0]), 0.0, 1.0)
            fullness = (.56 * glute * rad[0] * seat ** 2 * (3 - 2 * seat)
                        * taper ** 2 * (3 - 2 * taper) * rear ** 2 * (3 - 2 * rear))
            vertices = [vertex + posterior * float(amount) for vertex, amount in zip(vertices, fullness)]
        self.skin_prims.append((vertices, faces))

    def ball_hip_prim(self, limb):
        """Build the thigh root on a sphere concentric with the hip pivot."""
        joints, radii = limb["joints"], limb["radii"]
        radius = limb["ball_radius"]
        axis = (joints[1] - joints[0]).normalized()
        sections = (-.998, -.97, -.88, -.70, -.46, -.20, 0.0, .24, .48)
        points = [joints[0] + axis * (radius * t) for t in sections]
        widths = [radius * math.sqrt(1 - t * t) for t in sections]
        points.append(joints[1])
        widths.append(radii[1])
        for i in range(1, len(joints) - 1):
            points.extend((joints[i].lerp(joints[i + 1], .5), joints[i + 1]))
            widths.extend(((radii[i] + radii[i + 1]) * .52, radii[i + 1]))
        piece = kit.Piece()
        piece.loft(points, widths, sides=40, density=5)
        limb["ball_meshes"] = [piece.cage()]

    def finish_ball_leg(self, limb):
        vertices, faces = [], []
        for points, polygons in limb.pop("ball_meshes"):
            start = len(vertices)
            vertices.extend(points)
            faces.extend(tuple(start + i for i in polygon) for polygon in polygons)
        if self.quality != "preview":
            obj = finish.new_object("Leg sculpt", vertices, faces)
            finish.remesh(obj, max(.002, min(.008, limb["length"] / 275)))
            finish.smooth(obj, .6, 8)
            finish.decimate(obj, 7000)
            vertices, faces = finish.read_mesh(obj)
            finish.remove(obj)
        points = np.asarray(vertices)
        weights = self.chain_weights(limb, points, np.ones(len(points)))
        rows = [tuple((bone, value) for bone, column in weights.items()
                      if (value := round(float(column[i]), 3)) > 0)
                for i in range(len(points))]
        self.details.append((vertices, faces, rows))

    def research_limb_prim(self, limb):
        part = catalog.get(limb["family"])
        metadata = catalog.metadata(part)
        chain_skinning = metadata.get("chain_skinning")
        rotation = Euler([math.radians(a) for a in limb["rot"]], "ZXY").to_matrix()
        basis = rotation @ Matrix.Diagonal((limb["scale"],) * 3)
        if limb["mirrored"]:
            basis = MIRROR.to_3x3() @ basis
        matrix = xform(basis, limb["joints"][0])
        params = limb["params"]
        if part.id == "leg_digitigrade" and limb["tip"] == "foot_hoof":
            params = {**params, "_hoof_seat": True}
        if part.id == "leg_arthropod":
            params = {**params, "_rigid_articles": True}
        if limb["tip"] and part.socket and part.socket.get("mounted_profile"):
            params = {**params, "_mounted_tip": True}
        if limb["mirrored"] and part_info.motion(part.id).get("paired_asymmetry"):
            params = {**params, "_mirrored": True}
        sculpted_tip = None
        if (part.id in ("leg_digitigrade", "leg_sprawling", "leg_jumping")
                and limb["tip"] == part.socket["default_tip"]):
            tip_frame = xform(Matrix(limb["socket"]["frame"]), limb["joints"][-1])
            tip_frame = matrix.inverted() @ tip_frame @ Matrix.Scale(limb["tip_scale"], 4)
            sculpted_tip = (catalog.get(limb["tip"]), limb["tip_params"], tip_frame)
            limb["_sculpted_tip"] = True
        flip = limb["mirrored"]
        joints, bones = limb["joints"], limb["bones"]
        guides = []
        if chain_skinning == "finger_membrane" and len(joints) == 5:
            span = (basis @ RIGHT).normalized()
            chord = (basis @ Vector((0, 0, 1))).normalized()
            dorsal = (basis @ UP).normalized()
            limits = limb.get("joint_limits") or ()
            spans = [b - a for a, b in zip(joints, joints[1:])]
            if (all(span.dot(v) > 1e-5 for v in spans) and len(limits) == 3
                    and all(lim and math.radians(lim[1]) > a.angle(b) + .01 and a.cross(b).length > 1e-7
                            for lim, a, b in zip(limits, spans, spans[1:]))):
                from .parts.pilots import BAT_BODY_EDGE, bat_finger_paths
                spars = [[matrix @ Vector((p.x * params["size"], p.y * params["size"],
                                           p.z * params["size"] * params["chord"])) for p in path]
                         for path, _ in bat_finger_paths()]
                paths = [spars[0]]
                for left, right in zip(spars, spars[1:]):
                    paths.extend(([a.lerp(b, .5) for a, b in zip(left, right)], right))
                fingers = [self.add_bone(f"{limb['name']}_{'bay' if k % 2 else 'finger'}_{k // 2}",
                                         bones[2], path[0], path[-1])
                           for k, path in enumerate(paths)]
                anchors, medial = [], []
                edge = [matrix @ (Vector((x, y, z * params["chord"])) * params["size"]) for x, y, z in BAT_BODY_EDGE]
                seats = [a.lerp(b, i / 6) for a, b in zip(edge, edge[1:]) for i in range(6)] + [edge[-1]]
                for k, point in enumerate(seats):
                    anchors.append(self.add_bone(f"{limb['name']}_flank_{k}", limb["parent_bone"], point,
                                                 point - chord * .05 * limb["scale"]))
                    medial.append(self.add_bone(f"{limb['name']}_inner_web_{k}", bones[2], joints[2], point))
                    paths.append([joints[2], joints[2].lerp(point, .5), point])
                guides = [*fingers, *medial]
                limb["membrane_guides"] = guides
                limb["finger_guides"] = fingers
                self.wing_guides.append((limb, medial, anchors, kit.to_blender(chord), kit.to_blender(dorsal)))
        if guides:
            params = {**params, "_joined_spars": True}
        ctx, regions = finish.part_regions(part, params, assembly=not self.rigid_surfaces, sculpted_tip=sculpted_tip)
        jaws = []
        hinged = {}
        for bone in part.bones:
            pivot = matrix @ ctx.pivots[bone["name"]]
            k = min(range(len(joints)), key=lambda i: (joints[i] - pivot).length_squared)
            index = self.add_bone(limb["name"] + "_" + bone["name"], bones[k], pivot, pivot + basis @ Vector((0, .05, 0)))
            hinged[bone["name"]] = index
            jaws.append({"bone": index, "axis": list(bone["axis"]), "angle": bone["angle"],
                         "role": hinge_role(part, bone["name"])})
        for name, piece in regions.items():
            for slot, verts, faces in piece:
                verts = [matrix @ v for v in verts]
                if not verts:
                    continue
                faces = [tuple(reversed(f)) for f in faces] if flip else faces
                if slot == "skin" and not self.rigid_surfaces:
                    self.skin_prims.append((verts, faces))
                    continue
                bind = hinged.get(name)
                if bind is None:
                    region = metadata.get("regions", {}).get(slot)
                    if part.id == "leg_arthropod" and slot.startswith("article_"):
                        bind = bones[int(slot.removeprefix("article_"))]
                    elif guides and slot == "spars":
                        from .parts.pilots import BAT_THUMB
                        unit = params["size"]
                        thumb = [matrix @ Vector((x * unit, y * unit, z * unit * params["chord"]))
                                 for x, y, z in BAT_THUMB]
                        bind = wing_fold.spar_weights(verts, joints, bones, limb["radii"], spars, fingers, thumb)
                    elif guides and slot == "forelimb":
                        bind = joint_weights(verts, joints[:3], bones[:2])
                    elif guides and slot == "thumb":
                        bind = bones[2]
                    elif guides and slot.startswith("finger_"):
                        bind = fingers[2 * int(slot.removeprefix("finger_"))]
                    elif guides:
                        bind = wing_fold.surface_weights(verts, paths, span, chord, guides)
                    elif limb["role"] == "wing" and region == "rigid":
                        bind = shell_weights(verts, faces, joints, bones, rooted=True)
                    elif limb["role"] == "wing" and region == "deformable":
                        # Keep each chord of the foil together through the fold. Nearest
                        # joint weights can jump between spars across the trailing edge.
                        axis = (joints[-1] - joints[0]).normalized()
                        stations = np.array([axis.dot(j - joints[0]) for j in joints])
                        if np.all(np.diff(stations) > 0):
                            centers = (stations[:-1] + stations[1:]) * .5
                            span = np.asarray(verts) @ axis - joints[0].dot(axis)
                            if limb.get("family") == "wing_feathered":
                                bind = wing_fold.mantle_weights(span, stations, bones, limb["joint_support"])
                            else:
                                bind = blend_chain_positions(np.interp(span, centers, np.arange(len(centers))), bones)
                        else:
                            bind = limb_weights(verts, joints, bones)
                    elif part.id == "arm_grasping":
                        # The continuous arm loft reaches deep elbow flexion in
                        # feeding and display poses. Spread that bend toward
                        # both shafts while preserving the short wrist blend.
                        bind = joint_weights(verts, joints, bones, radii=limb["radii"],
                                             supports=limb["joint_support"])
                    elif chain_skinning == "rings":
                        bind = ring_weights(verts, faces, joints, bones)
                    elif ((self.rigid_surfaces and chain_skinning != "smooth"
                         and not (self.deform_surface_chains and limb["role"] in ("wing", "fin")))
                            or region == "rigid"):
                        bind = shell_weights(verts, faces, joints, bones, ground=limb["role"] == "leg",
                                             radii=limb["radii"])
                    else:
                        bind = limb_weights(verts, joints, bones)
                if part.id == "leg_bird" and limb["tip"] == "foot_avian":
                    # Taper the finished distal shaft into the plantar pad while
                    # retaining the feathered knee's existing topology and bind.
                    ankle = joints[-1]
                    axis = (ankle - joints[-2]).normalized()
                    length = 2.5 * limb["radii"][-1]
                    for vertex in verts:
                        offset = vertex - ankle
                        t = max(0., min(1., 1. + offset.dot(axis) / length))
                        radial = offset - axis * offset.dot(axis)
                        vertex -= radial * (.72 * t * t * (3 - 2 * t))
                if sculpted_tip:
                    tip, tip_params, foot_frame = sculpted_tip
                    _, original = finish.part_regions(tip, tip_params, seated=True)
                    foot_points = [matrix @ foot_frame @ v for _, points, _ in original["self"] for v in points]
                    rows = []
                    for row, share in zip(bind, toe_ownership(verts, foot_points, limb)):
                        weights = {bone: weight * (1 - share) for bone, weight in row}
                        weights[bones[-1]] = weights.get(bones[-1], 0.) + share
                        rows.append(tuple((bone, w) for bone, w in weights.items() if w > 1e-7))
                    bind = rows
                if part.id == "arm_grasping" and limb["tip"] == "hand_basic" and slot == "skin":
                    limb["_wrist_mesh"] = (verts, faces, bind)
                else:
                    self.details.append((verts, faces, bind))
        limb["jaws"] = jaws
        limb["tip_frame"] = [list(row) for row in basis.normalized()]

    def limb_surface(self, l, u, theta, offset):
        J, rad = l["joints"], l["radii"]
        target, acc, k, t = u * l["length"], 0.0, 0, 0.0
        for i in range(len(J) - 1):
            sl = (J[i + 1] - J[i]).length
            if acc + sl >= target or i == len(J) - 2:
                k, t = i, min(max((target - acc) / max(sl, 1e-4), 0.0), 1.0)
                break
            acc += sl
        a, b = J[k], J[k + 1]
        d = (b - a).normalized()
        e90 = UP - d * UP.dot(d)
        if e90.length < 0.2:
            e90 = BACK - d * BACK.dot(d)
        e90.normalize()
        e0 = e90.cross(d).normalized()
        n = (e0 * math.cos(math.radians(theta)) + e90 * math.sin(math.radians(theta))).normalized()
        r = rad[k] + (rad[k + 1] - rad[k]) * t
        return {"p": a.lerp(b, t) + n * (r + offset), "n": n, "t": d, "up": e90, "bone": l["bones"][k]}

    def place(self, part, params, M, parent_bone, name, mirrored, uid, u, mount=None, membrane=None):
        """Instance one part copy: skin regions -> fused skin, others -> details, bones -> rig."""
        ctx, regions = finish.part_regions(part, params, assembly=not self.rigid_surfaces)
        world = mount if mount is not None else M.__matmul__
        pb = self.add_bone("P_" + name, parent_bone, M.translation, M @ Vector((0, 0.06, 0)))
        bone_of = {"self": pb}
        jaws = []
        for b in part.bones:
            piv = M @ ctx.pivots.get(b["name"], Vector(b["pivot"]))
            jb = self.add_bone("P_%s_%s" % (name, b["name"]), pb, piv, piv + (M.to_3x3() @ Vector((0, 0.05, 0))))
            bone_of[b["name"]] = jb
            jaws.append({"bone": jb, "axis": list(b["axis"]), "angle": b["angle"], "role": hinge_role(part, b["name"])})
        flip = M.to_3x3().determinant() < 0
        far = None
        for pn, piece in regions.items():
            for slot, rv, rf in piece:
                verts = [world(v) for v in rv]
                if verts:
                    tip = max(verts, key=lambda v: (v - M.translation).length_squared)
                    if far is None or (tip - M.translation).length > (far - M.translation).length:
                        far = tip
                faces = [tuple(reversed(f)) for f in rf] if flip else rf
                if membrane is not None:
                    points, bindings = glide_membrane.fit(rv, membrane)
                    self.details.append((points, faces, bindings))
                else:
                    self.place_region(part, pn, slot, verts, faces, bone_of.get(pn, pb))
        F = M.to_3x3().normalized()
        self.parts_rig.append({"uid": uid, "part": part.id, "category": part.category, "cap": part.cap, "bone": pb,
                               "parent": parent_bone, "frame": [list(r) for r in F], "mirrored": mirrored, "jaws": jaws, "u": u})
        if membrane is not None:
            self.parts_rig[-1]["membrane_guides"] = membrane[2]
        states = part_info.motion(part.id).get("states") or {}
        if far is not None and any(isinstance(states.get(k), dict) or states.get(k) == "stowed"
                                   for k in ("stand", "move")):
            # A rigid wing that stows: the animator turns this span back along the body.
            self.parts_rig[-1]["span"] = list(far - M.translation)
            self.parts_rig[-1]["stows"] = [k for k in ("stand", "move", "water") if states.get(k) not in (None, "rest")]
        return pb, jaws

    def place_region(self, part, piece, slot, vertices, faces, bone):
        if slot == "skin" and not self.rigid_surfaces:
            self.skin_prims.append((vertices, faces))
            if piece != "self":
                self.warnings.append("%s: skin on a hinged piece is fused rigidly" % part.id)
        else:
            if (self.rim_bone is not None and part.surface_mount.get("fits_rim")
                    and self.parents[bone] == self.spine_bones[self.hub]):
                # The support ring and hanging strands share the host's local
                # retraction. Keep the opposite side on its original mount.
                shares = self.bell_rim_share(np.asarray(vertices)[:, 0])
                bone = [tuple((owner, weight) for owner, weight in
                              ((bone, 1 - share), (self.rim_bone, share)) if weight)
                        for share in np.round(shares, 3)]
            self.details.append((vertices, faces, bone))

    def place_parts(self):
        sp = self.spine
        limb_of = {(l["uid"], l["mirrored"]): l for l in self.limbs}
        seats = {p["uid"]: catalog.get(p["part"]).surface_mount.get("seat") for p in self.recipe["parts"]}
        mounts = {}
        children = []
        core_rim = catalog.get(self.core["part"]).surface_mount.get("rim") if self.core else None

        def record_mount(instance, spec, matrix, bone, mirrored):
            params = instance["params"]
            unit = params["size"]
            anchor = Vector(spec["anchor"]) * unit
            scale = unit * (spec["scale"] + spec["scale_slope"] * params[spec["scale_control"]])
            mounts.setdefault(instance["uid"], []).append((matrix, anchor, scale, bone, mirrored, instance["u"]))
            key = spec["seat"]
            self.parts_rig[-1][key + "_socket"] = list(matrix @ anchor)
            self.parts_rig[-1][key + "_snap_radius"] = spec["snap_radius"] * instance["scale"] * unit

        for p in self.recipe["parts"]:
            part = catalog.get(p["part"])
            if part.attach == "core":
                continue
            spec = part.surface_mount
            if spec.get("accepts_seat") and seats.get(p["on"]) == spec["accepts_seat"]:
                children.append(p)
                continue
            if core_rim and spec.get("fits_rim") == core_rim and p["on"] == "body":
                origin, mount = self.fringe_mount(p, spec["rim_radius"])
                matrix = xform(Matrix.Identity(3), origin)
                self.place(part, p["params"], matrix, self.spine_bones[self.hub], p["uid"], False, p["uid"], p["u"], mount)
                continue
            on_limb = p["on"] != "body"
            if on_limb:
                l = limb_of[(p["on"], False)]
                s = self.limb_surface(l, p["u"], p["theta"], p["offset"])
                parent = s["bone"]
            else:
                s = self.body_surface(sp, p["u"], p["theta"], p["offset"])
                parent = self.spine_bone_at(s["v"])
            if part.orient == "native":
                basis = Matrix.Identity(3)
            elif part.orient == "forward":
                vertical = UP - s["n"] * UP.dot(s["n"])
                if vertical.length < 0.15:
                    vertical = -s["t"] if s["n"].y > 0 else s["t"]
                basis = frame(vertical, s["n"])
            elif part.orient == "face":
                zh = UP - s["n"] * UP.dot(s["n"])
                basis = frame(s["n"], UP if zh.length > 0.25 else s["t"])
            else:
                basis = frame(s["n"], s["t"])
            rot = Euler([math.radians(a) for a in p["rot"]], "ZXY").to_matrix()
            M = xform(basis @ rot @ Matrix.Diagonal((p["scale"],) * 3), s["p"])
            membrane = glide_membrane.anchors(self, p) if part.id == "multianchor_glide_membrane" else None
            bone, _ = self.place(part, p["params"], M, parent, p["uid"], False, p["uid"], p["u"],
                                 membrane=membrane)
            if spec.get("seat"):
                record_mount(p, spec, M, bone, False)
            twin = p.get("mirror") is not False and (
                (not on_limb and abs(abs(p["theta"]) - 90.0) > 1e-3)
                or (on_limb and not l.get("single") and (l["side"] != 0.0 or abs(s["p"].x) > 1e-4))
            )
            if twin:
                if on_limb:
                    ml = limb_of.get((p["on"], True), l)
                    mparent = self.limb_surface(ml, p["u"], p["theta"], p["offset"])["bone"]
                else:
                    mparent = self.spine_bone_at(sp.surface(p["u"], 180.0 - p["theta"])["v"])
                mirrored_matrix = MIRROR @ M
                bone, _ = self.place(part, p["params"], mirrored_matrix, mparent, p["uid"] + "_m", True, p["uid"], p["u"])
                if spec.get("seat"):
                    record_mount(p, spec, mirrored_matrix, bone, True)

        for child in children:
            part = catalog.get(child["part"])
            rot = Euler([math.radians(a) for a in child["rot"]], "ZXY").to_matrix()
            for matrix, anchor, size, bone, mirrored, u in mounts[child["on"]]:
                basis = rot @ Matrix.Diagonal((child["scale"] * size,) * 3)
                mount = matrix @ xform(basis, anchor + BACK * child["offset"])
                name = child["uid"] + ("_m" if mirrored else "")
                self.place(part, child["params"], mount, bone, name, mirrored, child["uid"], u)

    def place_tips(self):
        for l in self.limbs:
            if not l["tip"] or l.pop("_sculpted_tip", False):
                l.setdefault("jaws", [])
                if "socket" in l:
                    l["tip_frame"] = l["socket"]["frame"]
                else:
                    l.setdefault("tip_frame", [list(r) for r in Matrix.Identity(3)])
                continue
            part = catalog.get(l["tip"])
            M = xform(Matrix(l["socket"]["frame"]), l["joints"][-1]) @ Matrix.Scale(l["tip_scale"], 4)
            end_bone = l["bones"][-1]
            ctx, regions = finish.part_regions(part, l["tip_params"], assembly=not self.rigid_surfaces, seated=True)
            flip = M.to_3x3().determinant() < 0
            jaws, bone_of = [], {"self": end_bone}
            for b in part.bones:
                piv = M @ ctx.pivots.get(b["name"], Vector(b["pivot"]))
                jb = self.add_bone("%s_%s" % (l["name"], b["name"]), end_bone, piv, piv + M.to_3x3() @ Vector((0, 0.05, 0)))
                bone_of[b["name"]] = jb
                jaws.append({"bone": jb, "axis": list(b["axis"]), "angle": b["angle"], "role": hinge_role(part, b["name"])})
            if part.id == "hand_basic" and l["role"] == "arm" and not l["tip_params"].get("knuckle_walk"):
                for digit in ("thumb", "index", "middle", "ring", "little"):
                    if digit not in ctx.pivots:
                        continue
                    pivot, tip = (M @ ctx.pivots[key] for key in (digit, digit + "_tip"))
                    middle = ctx.pivots.get(digit + "_middle")
                    bend = M @ middle if middle is not None else tip
                    bone = self.add_bone(l["name"] + "_" + digit, end_bone, pivot, bend)
                    axis = (0, 1, 0) if digit == "thumb" else (1, 0, 0)
                    jaws.append({"bone": bone, "axis": axis, "angle": 40., "role": "digit"})
                    if middle is not None:
                        distal = self.add_bone(self.names[bone] + "_distal", bone, bend, tip)
                        jaws.append({"bone": distal, "axis": axis, "angle": 48., "role": "digit"})
            for pn, piece in regions.items():
                for slot, rv, rf in piece:
                    verts = [M @ v for v in rv]
                    faces = [tuple(reversed(f)) for f in rf] if flip else rf
                    if slot == "skin" and not self.rigid_surfaces:
                        if "ball_meshes" in l:
                            l["ball_meshes"].append((verts, faces))
                        else:
                            self.skin_prims.append((verts, faces))
                    elif part.id == "foot_plantigrade" and l["family"] == "leg_plantigrade":
                        # Keep the upper ankle with the shin through toe-off. The
                        # sole and forefoot stay on the terminal bone.
                        # The fitted seat retains its radius at all distal sizes.
                        points = np.asarray(rv) / part.mount["radius"]
                        height = np.clip((points[:, 1] + .43) / 1.22, 0., 1.)
                        cuff = np.clip((1.75 - np.abs(points[:, 2])) / .75, 0., 1.)
                        # The ankle shares rotation. Pulling it fully onto the
                        # shin would overstretch the instep in a running stride.
                        weights = blend_chain_positions(.45 * height * cuff, (end_bone, l["bones"][-2]))
                        self.details.append((verts, faces, weights))
                    elif slot == "skin" and "_wrist_mesh" in l:
                        distal = M.to_3x3().col[2].normalized()
                        forearm = l.pop("_wrist_mesh")
                        hand = (verts, faces, end_bone)
                        joined = wrist.join(forearm, hand, l["joints"][-1], distal, l["radii"][-1])
                        if joined is None:
                            self.details.extend((forearm, hand))
                            self.warnings.append(f"Could not bridge the wrist on {l['name']}: incompatible cross-sections")
                        else:
                            self.details.append(joined)
                    else:
                        self.details.append((verts, faces, bone_of.get(pn, end_bone)))
            l.setdefault("jaws", []).extend(jaws)
            l["tip_frame"] = [list(r) for r in M.to_3x3().normalized()]

    # ------------------------------------------------------------ build
    def build(self, collection=None):
        rc = self.recipe
        sp0 = Spine(rc["spine"])
        self.resolve_limbs(sp0)
        ground = self.ground_level(sp0)
        shift = Vector((0, -ground, 0))
        self.shift_y = -ground
        for l in self.limbs:
            l["joints"] = [j + shift for j in l["joints"]]
            l["sole"] = l["sole"] + shift
        self.spine = Spine(rc["spine"], shift)
        bottom = self.body_bottom(self.spine)
        if any(l["role"] == "leg" for l in self.limbs) and bottom < -0.02:
            self.warnings.append("body dips %.2f below the ground; lengthen the legs or raise the spine" % -bottom)
        self.make_bones()
        self.body_prim()
        for l in self.limbs:
            self.limb_prim(l)
        self.place_parts()
        self.place_tips()
        for limb in self.limbs:
            if "ball_meshes" in limb:
                self.finish_ball_leg(limb)
        return self.assemble(collection)

    def fuse(self, col):
        verts, faces = [], []
        for v, f in self.skin_prims:
            o = len(verts)
            verts += v
            faces += [tuple(i + o for i in fc) for fc in f]
        ob = finish.new_object(self.recipe["name"] + "_skin", verts, faces, col)
        if self.quality != "preview":
            height = max(v.y for v in verts) - min(v.y for v in verts)
            length = max(v.z for v in verts) - min(v.z for v in verts)
            voxel = min(max(max(height, length) / 260.0, 0.004), 0.025)
            budget = 26000
            hand_sizes = [l["tip_scale"] * l["tip_params"]["size"] for l in self.limbs if "hand_width" in l]
            if hand_sizes:
                # Preserve the gaps and rounded pads of the fingers during
                # body fusion, even when a tall torso sets the base resolution.
                voxel = min(voxel, max(.0038, .0032 * min(hand_sizes)))
                budget = 44000
            detail_voxels = [.0028 * l["tip_scale"] * l["tip_params"]["size"] for l in self.limbs
                             if l["tip"] in ("paw_padded", "foot_grasping")]
            detail_voxels += [.0034 * p["scale"] * p["params"]["size"] for p in self.recipe["parts"]
                              if p["part"] == "muzzle"]
            if detail_voxels:
                # Preserve the toe clefts and muzzle crease at ordinary
                # scales while bounding the voxel count on large creatures.
                width = max(v.x for v in verts) - min(v.x for v in verts)
                voxel = min(voxel, max(.0026, min(detail_voxels), max(width, height, length) / 700))
                budget = max(budget, 48000)
            finish.remesh(ob, voxel)
            finish.smooth(ob, 0.55, 5)
            blended = [limb for limb in self.limbs if limb.get("root_blend") and "ball_radius" not in limb]
            if blended:
                # Relax the ridge where the volumes meet while keeping nearby
                # anatomy and the rest of the limb out of the smoothing pass.
                points = np.empty(len(ob.data.vertices) * 3, dtype=np.float32)
                ob.data.vertices.foreach_get("co", points)
                points = points.reshape(-1, 3)
                weights = np.zeros(len(points), dtype=np.float32)
                for limb in blended:
                    radius = limb["radii"][0]
                    seat = limb["joints"][0] + limb["root_normal"] * (radius * 0.5)
                    center = np.asarray(kit.to_blender(seat))
                    d = np.linalg.norm(points - center, axis=1)
                    t = np.clip((1.65 * radius - d) / radius, 0, 1)
                    weights = np.maximum(weights, t * t * (3 - 2 * t) * limb["root_blend"])
                self.smooth_socket_group(ob, weights, 28)
            glute_legs = [limb for limb in self.limbs if limb.get("glute_shape")]
            if glute_legs:
                points = np.empty(len(ob.data.vertices) * 3, dtype=np.float32)
                ob.data.vertices.foreach_get("co", points)
                points = points.reshape(-1, 3)
                weights = np.zeros(len(points), dtype=np.float32)
                for limb in glute_legs:
                    radius = limb["radii"][0]
                    hip = kit.to_blender(limb["joints"][0])
                    seat = np.array((hip.x, hip.y + .52 * radius, hip.z - .15 * radius))
                    distance = np.linalg.norm(points - seat, axis=1) / radius
                    local = np.clip((1.73 - distance) / .95, 0, 1)
                    weights = np.maximum(weights, local ** 2 * (3 - 2 * local) * limb["glute_shape"])
                self.smooth_socket_group(ob, weights, 102)
            finish.decimate(ob, budget)
            ob.data.validate(clean_customdata=False)
        ob.data.shade_smooth()
        ob.data.materials.append(finish.clay_material())
        return ob

    @staticmethod
    def smooth_socket_group(ob, weights, iterations):
        group = ob.vertex_groups.new(name="Limb root smoothing")
        group_name = group.name
        weights = np.round(weights, 2)
        for weight in np.unique(weights[weights > 0]):
            group.add(np.flatnonzero(weights == weight).tolist(), float(weight), "REPLACE")
        finish.smooth(ob, 0.85, iterations, group_name)
        group = ob.vertex_groups.get(group_name)
        if group is not None:
            ob.vertex_groups.remove(group)

    def assemble(self, collection):
        rc = self.recipe
        name = rc["name"] or "Creature"
        col = collection or bpy.context.scene.collection
        skin = self.fuse(col)
        parts_ob = self.details_object(col, name)
        arm = self.armature(col, name)
        for limb, medial, anchors, chord, dorsal in self.wing_guides:
            wing_fold.install(arm, limb, self.names, medial, anchors, chord, dorsal)
        self.skin_weights(skin)
        for limb in self.limbs:
            digits = [j["bone"] for j in limb.get("jaws", ()) if j["role"] == "digit"]
            if digits:
                for obj in (skin, parts_ob):
                    if obj is not None:
                        self.weight_digits(obj, limb["bones"][-1], digits)
        for ob in (skin, parts_ob):
            if ob is None:
                continue
            ob.parent = arm
            mod = ob.modifiers.new("Armature", "ARMATURE")
            mod.object = arm
        legs = [l for l in self.limbs if l["role"] == "leg"]
        sv = [v.co for v in skin.data.vertices]
        rig = {
            "rest": [list(v) for v in self.rest], "parents": self.parents, "names": self.names,
            "spine": self.spine_bones, "hub": self.hub, "parts": self.parts_rig,
            "limbs": [{k: ([list(j) for j in v] if k == "joints" else (list(v) if isinstance(v, Vector) else v))
                       for k, v in l.items()} for l in self.limbs],
            "leg_len": sum(l["length"] for l in legs) / len(legs) if legs else 0.0,
            "body_len": self.spine.length, "body_h": self.spine.vh[self.hub], "hub_height": self.spine.vpos[self.hub].y,
            "body_w": max(self.spine.vw), "shift_y": self.shift_y,
            # Half-width and half-height of the trunk at each spine bone, so motion can keep limbs out of it.
            "spine_radii": [[w, h] for w, h in zip(self.spine.vw, self.spine.vh)],
        }
        if self.core and self.core["part"] == "bell_radial":
            rig["bell_center"] = list(self.core_origin(self.spine))
            rig["bell_rim"] = self.rim_bone
        if rc.get("gait") == "humanoid":
            rig["gait"] = "humanoid"
        if "locomotion" in rc:
            rig["locomotion"] = rc["locomotion"]
        if rc.get("construction") == "metaball":
            rig["construction"] = "metaball"
        tris = sum(len(p.vertices) - 2 for p in skin.data.polygons) + (sum(len(p.vertices) - 2 for p in parts_ob.data.polygons) if parts_ob else 0)
        report = {"name": name, "library_version": catalog.LIBRARY_VERSION, "warnings": self.warnings, "triangles": tris,
                  "bones": len(self.names), "legs": len(legs), "arms": sum(1 for l in self.limbs if l["role"] == "arm"),
                  "parts": len(self.parts_rig) + int(self.core is not None), "clearance": round(self.body_bottom(self.spine), 3),
                  "height": round(max(v.z for v in sv), 3), "length": round(max(v.y for v in sv) - min(v.y for v in sv), 3)}
        report["tip_fits"] = {l["name"]: l["tip_fit"] for l in self.limbs if "tip_fit" in l}
        arm[file_format.ARMATURE_RECIPE] = json.dumps(rc)
        arm[file_format.ARMATURE_RIG] = json.dumps(rig)
        arm[file_format.ARMATURE_REPORT] = json.dumps(report)
        return {"armature": arm, "skin": skin, "parts": parts_ob, "rig": rig, "report": report, "recipe": rc}

    def weight_digits(self, obj, palm, digits):
        """Transfer the palm's existing influence along the fitted digit axes."""
        owner = obj.vertex_groups.get(self.names[palm])
        if owner is None:
            return
        axes = []
        children = {self.parents[bone]: bone for bone in digits if self.parents[bone] != palm}
        for bone in digits:
            if self.parents[bone] != palm:
                continue
            start = kit.to_blender(self.rest[bone])
            child = children.get(bone)
            span = kit.to_blender(self.tails[child if child is not None else bone]) - start
            bend = ((kit.to_blender(self.tails[bone]) - start).dot(span) / span.length_squared)
            axes.append((bone, start, span, child, bend))
        groups = {}
        for vertex in obj.data.vertices:
            weight = next((w.weight for w in vertex.groups if w.group == owner.index), 0.)
            if not weight:
                continue
            candidates = []
            for bone, start, span, child, bend in axes:
                delta = vertex.co - start
                t = delta.dot(span) / span.length_squared
                distance = (delta - span * min(1., max(0., t))).length
                candidates.append((distance, bone, t, span.length, child, bend))
            nearest, _, _, length, _, _ = min(candidates)
            # Across a finger web the nearest segment can switch between the
            # thumb shaft and a knuckle. Blend that ownership continuously.
            weights = []
            for distance, bone, t, span_length, child, bend in candidates:
                # The web shares tissue near a knuckle, whereas the separated
                # shafts should predominantly follow their own two phalanges.
                shaft = min(1., max(0., (t - .12) / .55))
                width = .28 - .12 * shaft * shaft * (3. - 2. * shaft)
                across = max(0., 1. - (distance - nearest) / (width * min(length, span_length)))
                if across:
                    affinity = across * across * (3. - 2. * across)
                    share = min(1., max(0., t / .45))
                    share = share * share * (3. - 2. * share)
                    if child is not None:
                        # Across the interphalangeal joint, trade influence along
                        # this finger without changing ownership at the web.
                        distal = min(1., max(0., .5 + (t - bend) / .52))
                        distal = distal * distal * (3. - 2. * distal)
                        weights.append((child, affinity * distal, share))
                        affinity *= 1. - distal
                    weights.append((bone, affinity, share))
            total = sum(affinity for _, affinity, _ in weights)
            transferred = 0.
            for bone, affinity, share in weights:
                influence = weight * share * affinity / total
                if influence:
                    if bone not in groups:
                        name = self.names[bone]
                        groups[bone] = obj.vertex_groups.get(name) or obj.vertex_groups.new(name=name)
                    groups[bone].add([vertex.index], influence, "REPLACE")
                    transferred += influence
            if transferred:
                owner.add([vertex.index], max(0., weight - transferred), "REPLACE")
                # glTF keeps four influences. Fade to zero as candidates trade
                # fourth place, avoiding a jump across adjacent web vertices.
                influences = sorted(((g.weight, g.group) for g in vertex.groups), reverse=True)
                if len(influences) > 4 and influences[4][0] > 0:
                    floor = influences[4][0]
                    kept = [(max(0., value - floor), group) for value, group in influences]
                    total = sum(value for value, _ in kept)
                    if not total:
                        kept = [(value if i < 4 else 0., group)
                                for i, (value, group) in enumerate(influences)]
                        total = sum(value for value, _ in kept)
                    for value, group in kept:
                        if value:
                            obj.vertex_groups[group].add([vertex.index], value / total, "REPLACE")
                        else:
                            obj.vertex_groups[group].remove([vertex.index])

    def details_object(self, col, name):
        if not self.details:
            return None
        verts, faces, vbone = [], [], []
        for rv, rf, bone in self.details:
            o = len(verts)
            verts += rv
            vbone += bone if isinstance(bone, list) else [((bone, 1.0),)] * len(rv)
            faces += [tuple(i + o for i in f) for f in rf]
        ob = finish.new_object(name + "_parts", verts, faces, col)
        ob.data.shade_smooth()
        ob.data.materials.append(finish.clay_material())
        groups = {}
        for vi, weights in enumerate(vbone):
            for bone, weight in weights:
                groups.setdefault(bone, {}).setdefault(weight, []).append(vi)
        for bone, weights in groups.items():
            vg = ob.vertex_groups.new(name=self.names[bone])
            for weight, indices in weights.items():
                vg.add(indices, weight, "REPLACE")
        return ob

    # ------------------------------------------------- projections (numpy)
    def _project(self, P):
        """Vectorized body + limb projection for recipe-space points P (N x 3).
        Returns dict with body ring index and surface distance; nearest limb index,
        segment, t, surface distance."""
        S = [s for s in self.spine.samples if not s.get("tip")]
        sp = np.array([list(s["p"]) for s in S])
        st = np.array([list(s["t"]) for s in S])
        su = np.array([list(up_of(s["t"])) for s in S])
        sw = np.maximum(np.array([s["w"] for s in S]), 1e-3)
        sh = np.maximum(np.array([s["h"] for s in S]), 1e-3)
        rel = P[:, None, :] - sp[None]                      # N x S x 3
        along = np.einsum("nsk,sk->ns", rel, st)
        lx = rel[..., 0] / sw
        ly = np.einsum("nsk,sk->ns", rel, su) / sh
        th = np.arctan2(ly, lx)
        radial = np.hypot(lx * sw, ly * sh)
        surf = np.hypot(np.cos(th) * sw, np.sin(th) * sh)
        score = np.abs(radial - surf) + np.abs(along) * 2.0
        k = score.argmin(1)
        n = np.arange(len(P))
        body_d = (radial - surf)[n, k]
        out = {"v": np.array([S[i]["v"] for i in k]), "body_d": body_d,
               "limb": np.full(len(P), -1), "seg": np.zeros(len(P), int), "t": np.zeros(len(P)), "limb_d": np.full(len(P), np.inf)}
        for li, l in enumerate(self.limbs):
            J = [list(j) for j in l["joints"]]
            ext = l["joints"][-1] + (l["joints"][-1] - l["joints"][-2]).normalized() * max(l["radii"][-1] * 2.5, 0.05)
            J.append(list(ext))
            radii = list(l["radii"]) + [l["radii"][-1]]
            for s_ in range(len(J) - 1):
                a, b = np.array(J[s_]), np.array(J[s_ + 1])
                ab = b - a
                L2 = max(ab @ ab, 1e-9)
                t = np.clip(((P - a) @ ab) / L2, 0, 1)
                c = a + t[:, None] * ab
                r = radii[s_] + (radii[s_ + 1] - radii[s_]) * t
                d = np.linalg.norm(P - c, axis=1) - r
                better = d < out["limb_d"]
                out["limb_d"] = np.where(better, d, out["limb_d"])
                out["limb"] = np.where(better, li, out["limb"])
                out["seg"] = np.where(better, s_, out["seg"])
                out["t"] = np.where(better, t, out["t"])
        return out

    def bell_rim_share(self, x):
        # Spread the bend over the near half of the dome and its fitted fringe.
        offset = (x - self.core_origin(self.spine).x) / self.bell_radius
        return self.weight_transition((offset - .10) / .85)

    def skin_weights(self, skin, *, rigid_core=False):
        me = skin.data
        P = np.array([[v.co.x, v.co.z, -v.co.y] for v in me.vertices])
        if rigid_core:
            weights = {self.spine_bones[self.hub]: np.ones(len(P))}
        elif self.recipe.get("gait") == "humanoid":
            edges = np.empty((len(me.edges), 2), dtype=np.int32)
            me.edges.foreach_get("vertices", edges.ravel())
            weights = self.humanoid_weights(P, edges)
        else:
            weights = self.projected_weights(P)
        if self.rim_bone is not None:
            # Restrict the response to trunk-weighted bell tissue on one side.
            sector = self.bell_rim_share(P[:, 0])
            rim = np.zeros(len(P))
            for bone in self.spine_bones:
                if bone in weights:
                    share = weights[bone] * sector
                    weights[bone] -= share
                    rim += share
            weights[self.rim_bone] = rim
        total = np.maximum(sum(weights.values()), 1e-8)
        for b, arr in weights.items():
            values = np.round(arr / total, 3)
            nz = np.flatnonzero(values > 0)
            if not len(nz):
                continue
            vg = skin.vertex_groups.get(self.names[b]) or skin.vertex_groups.new(name=self.names[b])
            for value in np.unique(values[nz]):
                vg.add(nz[values[nz] == value].tolist(), float(value), "REPLACE")

    @staticmethod
    def weight_transition(value):
        t = np.clip(value, 0.0, 1.0)
        return t * t * (3.0 - 2.0 * t)

    def chain_weights(self, limb, points, remaining):
        joints = np.asarray(limb["joints"])
        radii = limb["radii"]
        directions = np.diff(joints, axis=0)
        directions /= np.linalg.norm(directions, axis=1)[:, None]
        weights = {}
        for i, bone in enumerate(limb["bones"][:-1]):
            axis = directions[i].copy()
            if i + 1 < len(directions):
                bisector = axis + directions[i + 1]
                norm = np.linalg.norm(bisector)
                if norm > 1e-6:
                    axis = bisector / norm
            half_width = 1.6 * radii[i + 1]
            if i + 1 == len(directions) and "hand_width" in limb:
                # Seat the wrist in the forearm and let the palm and
                # digits follow one bone beyond the short wrist blend.
                half_width = .72 * radii[-1]
            fraction = self.weight_transition(.5 + ((points - joints[i + 1]) @ axis) / (2.0 * half_width))
            if i == 0 and "ball_radius" in limb:
                radius = limb["ball_radius"]
                distance = np.linalg.norm(points - joints[0], axis=1)
                fraction *= self.weight_transition((distance - 1.035 * radius) / (.15 * radius))
            supports = limb.get("joint_support", ())
            if i < len(supports):
                advance = self.weight_transition(2 * fraction)
                release = self.weight_transition(2 * fraction - 1)
                weights[supports[i]] = remaining * (advance - release)
                weights[bone] = remaining * (1.0 - advance)
                remaining = remaining * release
            else:
                weights[bone] = remaining * (1.0 - fraction)
                remaining = remaining * fraction
        weights[limb["bones"][-1]] = remaining

        return weights

    def _shoulder_envelope(self, points, edges, envelope, radius):
        """Blend across the shoulder seam by distance along the fused surface."""
        arm_side = envelope >= .5
        a, b = edges.T
        crossing = arm_side[a] != arm_side[b]
        if not crossing.any():
            return envelope
        length = np.linalg.norm(points[a] - points[b], axis=1)
        left, right = a[crossing], b[crossing]
        fraction = (.5 - envelope[left]) / (envelope[right] - envelope[left])
        # Seed graph distance at the interpolated seam, including its sub-edge position.
        start = np.full(len(points), np.inf)
        np.minimum.at(start, left, fraction * length[crossing])
        np.minimum.at(start, right, (1 - fraction) * length[crossing])
        seeds = np.flatnonzero(np.isfinite(start))
        source = len(points)
        graph = csr_matrix((np.r_[length, length, start[seeds]],
                            (np.r_[a, b, np.full_like(seeds, source)], np.r_[b, a, seeds])),
                           shape=(source + 1, source + 1))
        distance = dijkstra(graph, indices=source, limit=radius)[:-1]
        return self.weight_transition(.5 + np.where(arm_side, distance, -distance) / (2 * radius))

    def humanoid_weights(self, points, edges=None):
        """Continuous limb envelopes with a separate transition at each joint."""
        transition = self.weight_transition
        fused = [limb for limb in self.limbs if "ball_radius" not in limb]

        heights = [ring.y for ring in self.spine.vpos]
        upright = np.all(np.diff(heights) > 0)
        trunk_distance = None
        if any(limb["role"] == "arm" for limb in fused) and self.skin_prims:
            # Use the actual trunk, including its end caps, to distinguish a
            # hanging hand from nearby pelvis skin after the meshes are fused.
            trunk = BVHTree.FromPolygons(*self.skin_prims[0])
            trunk_distance = np.array([trunk.find_nearest(point)[3] for point in points])
        envelopes = []
        for limb in fused:
            joints = np.asarray(limb["joints"])
            radii = limb["radii"]
            spans = np.diff(joints, axis=0)
            lengths = np.linalg.norm(spans, axis=1)
            directions = spans / lengths[:, None]
            root_offset = points - joints[0]
            along = root_offset @ directions[0]
            outward = root_offset @ np.asarray(limb["root_normal"])
            if limb["role"] == "arm":
                # A downward arm axis also points along the flank. Favor
                # the shoulder's outward direction so the flank stays put.
                seat = transition((.72 * outward + .28 * along + .22 * radii[0]) / (1.65 * radii[0]))
                if trunk_distance is not None:
                    # A distal hand can pass close to the pelvis. Leave vertices
                    # on the trunk surface attached to the spine.
                    distal = transition((along - radii[0]) / lengths[0])
                    width = radii[0] * (1.8 - 1.3 * distal)
                    free = transition(trunk_distance / width)
                    seat = (1 - distal) * np.maximum(seat, free) + distal * free
            else:
                seat = transition((np.maximum(along, outward) + .50 * radii[0]) / (1.55 * radii[0]))
                if limb.get("glute_shape"):
                    r = radii[0]
                    rear = transition(-root_offset[:, 2] / (.85 * r))
                    drop = -root_offset[:, 1]
                    hip_width = max(abs(joints[0, 0]), .03)
                    own_side = transition((limb["side"] * points[:, 0] - .46 * hip_width) / (.48 * hip_width))
                    below_socket = transition((drop + .92 * r) / (1.13 * r))
                    seat = np.maximum(seat, limb["glute_shape"] * rear * own_side * below_socket)

            # The capsule distance is continuous even where two spans meet.
            extension = max(2.5 * radii[-1], .05)
            outer_radius = radii[-1]
            distal = directions[-1]
            if "hand_width" in limb:
                distal = np.array(limb["socket"]["frame"])[:, 2]
                extension = limb["hand_reach"]
                outer_radius = limb["hand_width"]
            depth = np.full(len(points), np.inf)
            start_radii = (*radii[:-1], outer_radius)
            for a, direction, length, start_radius, end_radius in zip(
                    joints, np.vstack((directions, distal)),
                    (*lengths, extension), start_radii, (*radii[1:], outer_radius)):
                offset = points - a
                t = np.clip(offset @ direction / length, 0.0, 1.0)
                distance = np.linalg.norm(offset - (t * length)[:, None] * direction, axis=1)
                depth = np.minimum(depth, distance - (start_radius + t * (end_radius - start_radius)))
            margin = max(.025, (.74 if limb["role"] == "arm" else .5) * radii[0])
            if limb.get("glute_shape"):
                # Cover the protruding rear thigh while leaving pelvis and
                # the other leg outside this limb's binding envelope.
                upper_thigh = transition(1 - abs(drop - .42 * r) / (1.5 * r))
                depth -= .95 * r * limb["glute_shape"] * rear * own_side * upper_thigh
            envelope = seat * (1.0 - transition((depth - .55 * margin) / margin))
            if limb["role"] == "arm" and self.quality != "preview" and edges is not None:
                envelope = self._shoulder_envelope(points, edges, envelope, radii[0])
            envelopes.append(envelope)

        influence = np.sum(envelopes, axis=0) if envelopes else np.zeros(len(points))
        normalizer = np.maximum(1.0, influence)
        weights = {}
        for limb, envelope in zip(fused, envelopes):
            weights.update(self.chain_weights(limb, points, envelope / normalizer))

        # Upright body rings use height, independently of limb proximity.
        n = len(self.spine_bones)
        if upright:
            position = np.interp(points[:, 1], heights, np.arange(n))
        else:
            position = np.clip(self._project(points)["v"], 0, n - 1)
        lower = position.astype(int)
        upper = np.minimum(lower + 1, n - 1)
        taper = transition(position - lower)
        body = 1.0 - influence / normalizer
        for i, bone in enumerate(self.spine_bones):
            weights[bone] = body * ((lower == i) * (1.0 - taper) + (upper == i) * taper)
        return weights

    def projected_weights(self, P):
        pr = self._project(P)
        nsp = len(self.spine_bones)
        v = np.clip(pr["v"], 0, nsp - 1)
        i0 = np.floor(v).astype(int)
        i1 = np.minimum(i0 + 1, nsp - 1)
        f = v - i0
        wsp = 1 - f * f * (3 - 2 * f)
        # Limb membership: smooth transition where limb and body surfaces meet.
        falloff = max(0.03, self.spine.vw[self.hub] * 0.18)
        wl = 1.0 / (1.0 + np.exp(-(pr["body_d"] - pr["limb_d"]) / falloff))
        wl = np.where(pr["limb"] >= 0, wl, 0.0)
        weights = {}

        def add(bone, idx, w):
            arr = weights.setdefault(bone, np.zeros(len(P)))
            np.add.at(arr, idx, w)
        allidx = np.arange(len(P))
        body = 1 - wl
        for k in range(nsp):
            sel = i0 == k
            add(self.spine_bones[k], allidx[sel], (body * wsp)[sel])
            sel = i1 == k
            add(self.spine_bones[k], allidx[sel], (body * (1 - wsp))[sel])
        for li, l in enumerate(self.limbs):
            sel = pr["limb"] == li
            if not sel.any():
                continue
            nb = len(l["bones"])
            seg = np.minimum(pr["seg"][sel], nb - 1)
            t = pr["t"][sel]
            idx = allidx[sel]
            w = wl[sel]
            # Blend across joints: near the start of a segment share with the previous bone.
            prev_share = np.where((seg > 0) & (t < 0.25), 0.5 * (1 - t / 0.25), 0.0)
            next_share = np.where((seg < nb - 1) & (t > 0.75), 0.5 * ((t - 0.75) / 0.25), 0.0)
            own = 1 - prev_share - next_share
            for b in range(nb):
                m = seg == b
                add(l["bones"][b], idx[m], (w * own)[m])
                m2 = (seg == b + 1)
                add(l["bones"][b], idx[m2], (w * prev_share)[m2])
                m3 = (seg == b - 1)
                add(l["bones"][b], idx[m3], (w * next_share)[m3])
        return weights

    def armature(self, col, name):
        data = bpy.data.armatures.new(name + "_rig")
        arm = bpy.data.objects.new(name + "_rig", data)
        col.objects.link(arm)
        view = bpy.context.view_layer
        prev = view.objects.active
        for o in view.objects:
            o.select_set(False)
        view.objects.active = arm
        arm.select_set(True)
        bpy.ops.object.mode_set(mode="EDIT")
        ebs = []
        for i, nm in enumerate(self.names):
            eb = data.edit_bones.new(nm)
            eb.head = kit.to_blender(self.rest[i])
            tail = kit.to_blender(self.tails[i])
            if (tail - eb.head).length < 1e-4:
                tail = eb.head + Vector((0, 0, 0.05))
            eb.tail = tail
            eb.roll = 0.0
            ebs.append(eb)
        for i, p in enumerate(self.parents):
            if p >= 0:
                ebs[i].parent = ebs[p]
        bpy.ops.object.mode_set(mode="OBJECT")
        view.objects.active = prev if prev else arm
        return arm


def build(src, quality="final", collection=None):
    if src.get("construction") == "metaball":
        from .metaball import MetaballBuilder

        return MetaballBuilder(src, quality).build(collection)
    if src.get("construction") == "solid":
        from .solid import SolidBuilder

        return SolidBuilder(src, quality).build(collection)
    return Builder(src, quality).build(collection)
