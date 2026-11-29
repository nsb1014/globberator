"""Leg pose checks: catch splayed, crossed or bowed legs that contact checks miss.

A foot can stay planted while its leg sprawls sideways, crosses under the body or
bows its knee outward. These measurements compare each leg's posed joints with its
rest pose in the creature frame (+X is the creature's left), normalized by leg length.
"""

# Limits for unintended leg poses, in leg lengths. Clean gaits stay well inside them:
# straight walks and runs splay under .1, sidesteps and turns under .22.
MAX_SPLAY = .25           # foot further outward or inward from its hip than at rest
MIN_MIDLINE = .08         # foot must stay on its own side of the body
MIN_PAIR_GAP = .20        # a left foot must stay left of its right partner


def joints(anim, leg):
    """Posed joint positions of a leg chain, hip first, in the creature frame."""
    rest = anim.rest
    points = [anim.G[bone] @ (leg["rest_j"][k] - rest[bone]) for k, bone in enumerate(leg["bones"])]
    last = leg["bones"][-1]
    points.append(anim.G[last] @ (leg["rest_j"][-1] - rest[last]))
    return points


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
            gaps.append((pair[True]["foot_x"] - pair[False]["foot_x"]) / max(leg["length"], 1e-6))
    return gaps


class Tracker:
    """Accumulate the worst leg pose over a clip."""

    def __init__(self):
        self.splay_out = self.splay_in = self.knee_bow = 0.0
        self.midline = self.pair_gap = float("inf")
        self.frames = 0

    def add(self, anim):
        samples = sample(anim)
        self.frames += 1
        for item in samples:
            self.splay_out = max(self.splay_out, item["splay"])
            self.splay_in = max(self.splay_in, -item["splay"])
            self.knee_bow = max(self.knee_bow, abs(item["knee_bow"]))
            self.midline = min(self.midline, item["midline"])
        for gap in pair_gaps(anim, samples):
            self.pair_gap = min(self.pair_gap, gap)

    def report(self):
        finite = lambda v: None if v == float("inf") else round(v, 4)
        return {"max_splay_out_leg_lengths": round(self.splay_out, 4),
                "max_splay_in_leg_lengths": round(self.splay_in, 4),
                "max_knee_bow_leg_lengths": round(self.knee_bow, 4),
                "min_midline_clearance_leg_lengths": finite(self.midline),
                "min_pair_gap_leg_lengths": finite(self.pair_gap)}


def problems(report, clip):
    """Warnings for a Tracker report that crosses the unintended-pose limits."""
    found = []
    splay = max(report["max_splay_out_leg_lengths"], report["max_splay_in_leg_lengths"])
    if splay > MAX_SPLAY:
        found.append(f"{clip}: legs splay {splay:.2f} leg lengths from their rest stance (limit {MAX_SPLAY})")
    midline = report["min_midline_clearance_leg_lengths"]
    if midline is not None and midline < MIN_MIDLINE:
        found.append(f"{clip}: a foot comes within {midline:.2f} leg lengths of the body midline (limit {MIN_MIDLINE})")
    gap = report["min_pair_gap_leg_lengths"]
    if gap is not None and gap < MIN_PAIR_GAP:
        found.append(f"{clip}: paired feet close to {gap:.2f} leg lengths or cross (limit {MIN_PAIR_GAP})")
    return found
