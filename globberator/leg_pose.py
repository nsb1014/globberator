"""Leg pose checks: catch splayed, crossed or bowed legs that contact checks miss.

A foot can stay planted while its leg sprawls sideways, crosses under the body or
bows its knee outward. These measurements compare each leg's posed joints with its
rest pose in the creature frame (+X is the creature's left), normalized by leg length.
"""
import math

# Limits for unintended leg poses. Distances are in leg lengths; the midline and pair
# limits are fractions of the creature's own rest stance, so narrow and wide stances
# are judged alike. A foot may draw in toward the midline (a run narrows its track),
# but never cross it or close to less than half its rest distance.
MAX_SPLAY = .25           # foot further outward or inward from its hip than at rest
MIN_MIDLINE = .5          # fraction of the foot's rest distance from the body midline
MIN_PAIR_GAP = .5         # fraction of the rest gap between a left foot and its right partner
MAX_FORWARD_SWAY = .12    # in straight walks and runs, how far any knee, hock or foot may
                          # wander sideways relative to its hip over the clip


def joints(anim, leg):
    """Posed joint positions of a leg chain, hip first and ankle last, in the creature frame.

    Each joint is the head of its bone; the last bone carries the foot from the ankle.
    """
    rest = anim.rest
    return [anim.G[bone] @ (leg["rest_j"][k] - rest[bone]) for k, bone in enumerate(leg["bones"])]


def _knee_bow(points, side, length):
    """Largest sideways offset of an inner joint from the hip-to-foot line, outward positive."""
    hip, foot = points[0], points[-1]
    axis = foot - hip
    span = axis.length_squared
    worst = 0.0
    for joint in points[1:-1]:
        t = (joint - hip).dot(axis) / span if span > 1e-12 else 0.0
        offset = joint - (hip + axis * t)
        if abs(offset.x * side) > abs(worst):
            worst = offset.x * side
    return worst / length


def sample(anim):
    """Per-leg pose measurements for the animator's current frame."""
    out = []
    for leg in anim.legs:
        side, length = leg["side"], max(leg["length"], 1e-6)
        if not side:
            continue
        posed, rest = joints(anim, leg), list(leg["rest_j"])
        splay = ((posed[-1].x - posed[0].x) - (rest[-1].x - rest[0].x)) * side / length
        out.append({
            "leg": leg, "splay": splay,
            "midline": posed[-1].x * side / length,          # below zero: the foot crossed under the body
            "rest_midline": rest[-1].x * side / length,
            "knee_bow": _knee_bow(posed, side, length) - _knee_bow(rest, side, length),
            "foot_x": posed[-1].x,
        })
    return out


def pair_gaps(anim, samples):
    """For mirrored leg pairs, the left foot's lead over the right in +X (below zero: crossed)."""
    by_uid = {}
    for item in samples:
        by_uid.setdefault(item["leg"]["l"]["uid"], {})[item["leg"]["side"] > 0] = item
    gaps = []
    for pair in by_uid.values():
        if True in pair and False in pair:
            leg = pair[True]["leg"]
            rest = pair[True]["rest_midline"] + pair[False]["rest_midline"]
            gaps.append(((pair[True]["foot_x"] - pair[False]["foot_x"]) / max(leg["length"], 1e-6), rest))
    return gaps


class Tracker:
    """Accumulate the worst leg pose over a clip."""

    def __init__(self):
        self.splay_out = self.splay_in = self.knee_bow = 0.0
        self.midline = self.pair_gap = float("inf")
        self.midline_fraction = self.pair_fraction = float("inf")
        self.rest_midline = self.rest_pair_gap = None
        self.frames = 0
        self._sideways = {}       # (leg uid, side, joint) -> (min, max, leg length)
        self._sprawl = {}         # (leg uid, side) -> (bend weights, rest-straight joints, arched joints)
        self.lowest_joint = float("inf")   # inner joints above the ground, in leg lengths
        self.straight_bend = 0.0           # degrees a rest-straight joint of a sprawling leg bends
        self.arch_drop = 0.0               # leg lengths an arched knee falls below its hip

    def add(self, anim):
        samples = sample(anim)
        self.frames += 1
        for leg in anim.legs:
            if not leg["side"]:
                continue
            points = joints(anim, leg)
            sprawl = self._sprawl_info(leg)
            if sprawl:
                weights, straight, arched = sprawl
                rest = list(leg["rest_j"])
                u, h = _frame((points[-1] - points[0]).normalized(), _UP())
                across = u * weights[0] + h * weights[1]
                world = [anim.world @ p for p in points]
                surface = leg.get("knuckle_local", leg["sole_local"])
                ground = (anim.world @ (anim.G[leg["bones"][-1]] @ surface)).y
                for k in range(1, len(points) - 1):
                    self.lowest_joint = min(self.lowest_joint, (world[k].y - ground) / leg["length"])
                for k in straight:
                    angle = (points[k] - points[k - 1]).angle(points[k + 1] - points[k], 0.0)
                    self.straight_bend = max(self.straight_bend, math.degrees(angle))
                for k in arched:
                    self.arch_drop = max(self.arch_drop, (points[0].y - points[k].y) / leg["length"])
            for k, point in enumerate(points[1:], 1):
                key = (leg["l"]["uid"], leg["side"], k)
                # Ordinary legs: sideways from the hip. Sprawling legs: along the bend
                # normal carried with the leg, since their knees sweep sideways by design.
                x = (point - points[0]).dot(across) if sprawl else (point.x - points[0].x) * leg["side"]
                low, high, _ = self._sideways.get(key, (x, x, leg["length"]))
                self._sideways[key] = (min(low, x), max(high, x), leg["length"])
        for item in samples:
            self.splay_out = max(self.splay_out, item["splay"])
            self.splay_in = max(self.splay_in, -item["splay"])
            self.knee_bow = max(self.knee_bow, abs(item["knee_bow"]))
            self.midline = min(self.midline, item["midline"])
            fraction = _fraction(item["midline"], item["rest_midline"])
            if fraction < self.midline_fraction:
                self.midline_fraction, self.rest_midline = fraction, item["rest_midline"]
        for gap, rest in pair_gaps(anim, samples):
            self.pair_gap = min(self.pair_gap, gap)
            fraction = _fraction(gap, rest)
            if fraction < self.pair_fraction:
                self.pair_fraction, self.rest_pair_gap = fraction, rest

    def _sprawl_info(self, leg):
        key = (leg["l"]["uid"], leg["side"])
        if key not in self._sprawl:
            rest = list(leg["rest_j"])
            info = None
            if sprawls(rest, leg["side"], leg["length"]):
                u, h = _frame((rest[-1] - rest[0]).normalized(), _UP())
                bend = _bend_normal(rest, leg["side"])
                straight = [k for k in range(1, len(rest) - 1)
                            if (rest[k] - rest[k - 1]).angle(rest[k + 1] - rest[k], 0.0) < math.radians(10)]
                arched = [k for k in range(1, len(rest) - 1) if rest[k].y > rest[0].y + .02 * leg["length"]]
                info = ((bend.dot(u), bend.dot(h)), straight, arched)
            self._sprawl[key] = info
        return self._sprawl[key]

    def report(self):
        finite = lambda v: None if v == float("inf") else round(v, 4)
        return {"max_splay_out_leg_lengths": round(self.splay_out, 4),
                "max_splay_in_leg_lengths": round(self.splay_in, 4),
                "max_knee_bow_leg_lengths": round(self.knee_bow, 4),
                "min_midline_clearance_leg_lengths": finite(self.midline),
                "min_pair_gap_leg_lengths": finite(self.pair_gap),
                "min_midline_fraction_of_rest": finite(self.midline_fraction),
                "min_pair_gap_fraction_of_rest": finite(self.pair_fraction),
                "min_inner_joint_height_leg_lengths": finite(self.lowest_joint),
                "max_straight_joint_bend_degrees": round(self.straight_bend, 2),
                "max_arched_knee_drop_leg_lengths": round(self.arch_drop, 4),
                "max_sideways_sway_leg_lengths": round(max(
                    ((high - low) / max(length, 1e-6) for low, high, length in self._sideways.values()),
                    default=0.0), 4)}


def _fraction(value, rest):
    """A distance as a fraction of its rest value; a rest stance on the midline only checks crossing."""
    if rest > 1e-6:
        return value / rest
    return 1.0 if value >= -1e-6 else -1.0


def problems(report, clip):
    """Warnings for a Tracker report that crosses the unintended-pose limits."""
    found = []
    low = report.get("min_inner_joint_height_leg_lengths")
    if low is not None and low < 0:
        found.append(f"{clip}: a sprawling leg's joint goes {-low:.3f} leg lengths below the ground")
    bend = report.get("max_straight_joint_bend_degrees", 0)
    if bend > MAX_STRAIGHT_BEND:
        found.append(f"{clip}: a sprawling leg folds a joint that is straight at rest by {bend:.0f} degrees "
                     f"(limit {MAX_STRAIGHT_BEND})")
    drop = report.get("max_arched_knee_drop_leg_lengths", 0)
    if drop > 0:
        found.append(f"{clip}: a sprawling leg's arched knee drops {drop:.3f} leg lengths below its hip")
    splay = max(report["max_splay_out_leg_lengths"], report["max_splay_in_leg_lengths"])
    if splay > MAX_SPLAY:
        found.append(f"{clip}: legs splay {splay:.2f} leg lengths from their rest stance (limit {MAX_SPLAY})")
    midline = report.get("min_midline_fraction_of_rest")
    if midline is not None and midline < MIN_MIDLINE:
        found.append(f"{clip}: a foot comes to {midline:.2f} of its rest distance from the body midline"
                     f"{' (it crosses)' if midline < 0 else ''} (limit {MIN_MIDLINE})")
    gap = report.get("min_pair_gap_fraction_of_rest")
    if gap is not None and gap < MIN_PAIR_GAP:
        found.append(f"{clip}: paired feet close to {gap:.2f} of their rest gap"
                     f"{' (they cross)' if gap < 0 else ''} (limit {MIN_PAIR_GAP})")
    return found


def forward_problems(report, clip):
    """Warnings for a straight walk or run whose limbs wander sideways instead of swinging fore and aft."""
    sway = report["max_sideways_sway_leg_lengths"]
    if sway > MAX_FORWARD_SWAY:
        return [f"{clip}: a knee, hock or foot sways {sway:.2f} leg lengths sideways (limit {MAX_FORWARD_SWAY})"]
    return []


# How far a slice of the visible leg surface may move outside its rest outline, measured
# across the leg (see Outline). The frame is carried with the leg's hip-to-ankle line, so
# swinging, bending and leaning as a whole don't count; bulges, kinks and bowed knees do.
MAX_OUTLINE_POKE = .03
MAX_POSE_POKE = .06    # the rigidly carried surface: slices cut obliquely through a steeply
                       # angled segment read a little wider without any deformation
SLICES = 12


SPRAWL_LIMIT = .35   # in leg lengths: legs reaching further sideways sweep around the hip
MAX_STRAIGHT_BEND = 15   # degrees a sprawling leg's rest-straight joint may bend


def _UP():
    from mathutils import Vector
    return Vector((0, 1, 0))


def sprawls(rest_joints, side, length, limit=SPRAWL_LIMIT):
    """True for a leg that sprawls like an arthropod's: some joint reaches more than
    `limit` leg lengths sideways from the hip, or an inner joint rests above the hip.

    A hanging leg's knee is always below its hip; a sprawling leg's knee arches up and
    out, and its knee sweeps around the hip as the foot swings. The animator and the
    leg checks both use this, so they agree on which legs are which.
    """
    hip = rest_joints[0]
    length = max(length, 1e-6)
    side = side or 1.0
    if max((joint.x - hip.x) * side for joint in rest_joints[1:]) > limit * length:
        return True
    return any(joint.y > hip.y + .02 * length for joint in rest_joints[1:-1])


def _frame(line, reference):
    """Unit axes (u, h) across a leg line, u nearest the reference body axis."""
    u = reference - line * reference.dot(line)
    u.normalize()
    return u, line.cross(u)


def _bend_normal(points, side):
    """Unit normal of a leg's bend plane (hip-to-ankle line and its most bent joint)."""
    from mathutils import Vector
    hip, ankle = points[0], points[-1]
    line = (ankle - hip).normalized()
    best = None
    for joint in points[1:-1]:
        radial = joint - hip - line * (joint - hip).dot(line)
        if best is None or radial.length > best.length:
            best = radial
    normal = line.cross(best) if best is not None and best.length > 1e-6 else Vector((1, 0, 0))
    normal -= line * normal.dot(line)
    if normal.length < 1e-6:
        normal = Vector((0, 0, 1)) - line * line.z
    normal.normalize()
    return normal if normal.x * side >= 0 else -normal


class Outline:
    """Track the visible leg surface: slices by height along each leg must stay inside
    their rest outline across the leg's bend plane.

    `rest_points` are skinned mesh vertices at rest and `owners[i]` the animator bone
    index that carries vertex i most (None for none), both in the creature frame.
    Joints can sit exactly where they should while the surface between them bulges,
    kinks or twists outward; this catches that.
    """

    def __init__(self, anim, rest_points, owners):
        self.legs = []
        self.worst = self.skin_worst = self.pose_worst = 0.0
        self.where = self.skin_where = self.pose_where = None
        for leg in anim.legs:
            if not leg["side"]:
                continue
            bones = set(leg["bones"])
            rest = list(leg["rest_j"])
            hip, ankle = rest[0], rest[-1]
            axis = ankle - hip
            span = max(axis.length_squared, 1e-12)
            from mathutils import Vector
            # Measure each slice along the direction the animator holds still. Ordinary
            # legs keep their sideways offsets as they bend (their knees move fore and aft),
            # so slices are measured sideways. Sprawling legs keep their bend plane, carried
            # around the vertical as they sweep, so slices are measured along its normal.
            if sprawls(rest, leg["side"], leg["length"]):
                reference = Vector((0, 1, 0))
                u, h = _frame(axis.normalized(), reference)
                bend = _bend_normal(rest, leg["side"])
                weights = (bend.dot(u), bend.dot(h))
            else:
                reference = Vector((1, 0, 0))
                weights = (1.0, 0.0)
            u, h = _frame(axis.normalized(), reference)
            normal = u * weights[0] + h * weights[1]
            slices = {}
            for i, owner in enumerate(owners):
                if owner in bones:
                    s = min(max((rest_points[i] - hip).dot(axis) / span, 0.0), 1.0)
                    slices.setdefault(min(int(s * SLICES), SLICES - 1), []).append(i)
            if not slices:
                continue
            outline = {key: (min((rest_points[i] - hip).dot(normal) for i in items),
                             max((rest_points[i] - hip).dot(normal) for i in items))
                       for key, items in slices.items()}
            self.legs.append((leg, slices, outline, reference, weights))

    def add(self, anim, points, carried=None):
        """Measure one frame. `carried` (optional) is the same mesh with every vertex
        carried rigidly by its own bone: the surface the bones alone would give. The
        skinned surface's poke beyond that is the skinning's fault; the carried
        surface's poke beyond the rest outline is the pose's."""
        for leg, slices, outline, reference, (a, b) in self.legs:
            posed = joints(anim, leg)
            hip, line = posed[0], posed[-1] - posed[0]
            if line.length_squared < 1e-12:
                continue
            u, h = _frame(line.normalized(), reference)
            normal = u * a + h * b
            length = max(leg["length"], 1e-6)

            def poke_of(source, low, high, items):
                offsets = [(source[i] - hip).dot(normal) for i in items]
                return max(max(offsets) - high, low - min(offsets)) / length
            for key, items in slices.items():
                low, high = outline[key]
                poke = poke_of(points, low, high, items)
                where = f"{leg['l']['uid']} slice {key + 1}/{SLICES}"
                if poke > self.worst:
                    self.worst, self.where = poke, where
                if carried is not None:
                    pose = poke_of(carried, low, high, items)
                    skin = poke - max(pose, 0.0)
                    if pose > self.pose_worst:
                        self.pose_worst, self.pose_where = pose, where
                    if skin > self.skin_worst:
                        self.skin_worst, self.skin_where = skin, where

    def report(self):
        out = {"max_outline_poke_leg_lengths": round(self.worst, 4), "worst_slice": self.where}
        if self.pose_where is not None or self.skin_where is not None:
            out.update(max_skin_poke_leg_lengths=round(self.skin_worst, 4), worst_skin_slice=self.skin_where,
                       max_pose_poke_leg_lengths=round(self.pose_worst, 4), worst_pose_slice=self.pose_where)
        return out


def outline_problems(report, clip):
    """Warnings for an Outline report whose leg surface bulges outside its rest outline.

    With carried points, the skinning may add at most MAX_OUTLINE_POKE beyond the
    rigidly carried surface, and the carried surface itself (the pose) at most
    MAX_POSE_POKE beyond the rest outline. Without them, the skinned surface is held to
    MAX_OUTLINE_POKE against the rest outline directly.
    """
    found = []
    if "max_skin_poke_leg_lengths" in report:
        skin, pose = report["max_skin_poke_leg_lengths"], report["max_pose_poke_leg_lengths"]
        if skin > MAX_OUTLINE_POKE:
            found.append(f"{clip}: the skinned leg surface pokes {skin:.3f} leg lengths beyond where its bones "
                         f"carry it at {report['worst_skin_slice']} (limit {MAX_OUTLINE_POKE})")
        if pose > MAX_POSE_POKE:
            found.append(f"{clip}: the posed leg's shape pokes {pose:.3f} leg lengths outside its rest outline "
                         f"at {report['worst_pose_slice']} (limit {MAX_POSE_POKE})")
        return found
    poke = report["max_outline_poke_leg_lengths"]
    if poke > MAX_OUTLINE_POKE:
        found.append(f"{clip}: the leg surface pokes {poke:.3f} leg lengths outside its rest outline "
                     f"at {report['worst_slice']} (limit {MAX_OUTLINE_POKE})")
    return found
