"""Build-local candidate mechanics for a four-beat, three-link quadruped gallop.

This module has no asset name, breed dimensions or anatomical tuning constants.
The caller supplies its contact timing, measured spans, permitted opening,
distal orientation, bend plane and reach margins. Qualification on a second
compatible rig is still required before any library promotion.
"""
from math import acos, cos, sin, sqrt

from globberator.animator import two_span


def paw_phase(cycle, touchdown, duty):
    """Return local phase, unloaded flag and swing progress for one named paw."""
    phase = (cycle - touchdown) % 1.
    if phase > 1. - 1e-7:
        phase = 0.
    return phase, phase > duty + 1e-7, max(0., (phase - duty) / (1. - duty))


def solve_reach(root, target, lengths, pastern, bend, max_flex, swing_margin, angular_margin):
    """Three fixed spans with a controlled pole and continuous distance limit."""
    upper, middle, lower = lengths
    line = target - root
    straight = line.normalized()
    # Leave a small bend at both stifle and elbow during maximum reach.
    # A fully straight two-link chain is singular; a millimeter of paw
    # travel there can reverse the elbow visibly within one cinema frame.
    upper_reach = sqrt(upper*upper + middle*middle - 2*upper*middle*cos(max_flex))
    max_reach = upper_reach + lower
    distance_to_target = line.length
    if swing_margin:
        # Round off the stretch while the paw is free, preserving the
        # complete horizontal stationary interval during weight bearing.
        margin = swing_margin
        room = max_reach - distance_to_target
        if room < margin:
            t = max(0., min(1., (room + margin)/(2*margin)))
            distance_to_target = max_reach - margin*t*t
    distance_to_target = min(distance_to_target, max_reach - .0001)
    target = root + straight*distance_to_target

    # Closest allowed distal direction within the two-link reach cone.
    # A continuous angular bound replaces the old 25 discrete pose trials.
    cosine_limit = ((distance_to_target**2 + lower**2 - upper_reach**2) /
                    (2*distance_to_target*lower))
    limit = acos(max(-1., min(1., cosine_limit)))
    requested = straight.angle(pastern)
    angle = max(0., .5*(requested + limit - sqrt((requested-limit)**2 + angular_margin**2)))
    normal = pastern - straight*straight.dot(pastern)
    direction = straight*cos(angle) + normal.normalized()*sin(angle)
    joint = target - direction*lower
    distance = (joint-root).length
    chord = (joint - root).normalized()
    joint = root + chord * distance
    knee = two_span(root, chord, distance, (upper, middle), bend)
    return [root, knee, joint, target.copy()]
