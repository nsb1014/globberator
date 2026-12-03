"""Beagle crural profile and caudal hock relief in native Y-up coordinates."""

import numpy as np

from . import kit


def hind_limb(leg):
    """Fit the standing reference silhouette without moving any limb pivots."""
    joints = leg["joints"]
    # The proximal crus carries the muscle belly. The distal shaft narrows
    # ahead of the projecting heel, then meets the straight metatarsus.
    # Columns are segment, fraction, sagittal and transverse half-breadths.
    profile = [
        (0,-.38,.108,.079), (0,.02,.151,.086), (0,.40,.150,.094),
        (0,.74,.126,.083), (1,.00,.105,.071), (1,.20,.106,.068),
        (1,.40,.088,.062), (1,.62,.066,.049), (1,.80,.047,.039),
        (1,.93,.050,.038), (2,.00,.052,.040), (2,.17,.042,.036),
        (2,.38,.035,.033), (2,.70,.034,.031), (2,1.,.040,.035),
    ]
    points, radii = [], []
    rear_shift = {(1,.80):.006, (1,.93):.020, (2,.00):.021, (2,.17):.007}
    for segment,t,depth,width in profile:
        pt = joints[segment].lerp(joints[segment+1],t)
        if segment == 0:
            pt.x -= leg["side"]*.041*(1-min(1,max(0,t)))**.75
        # Shift the distal crus and upper metatarsus toward the heel point,
        # building its prominence into one uninterrupted coat surface.
        pt.z -= rear_shift.get((segment,t),0.)
        points.append(pt)
        radii.append((depth,width))
    piece = kit.Piece()
    piece.loft(points,radii,sides=32,density=5,up=kit.RIGHT)

    return piece

def tibial_weights(limb, positions, share, chain):
    """Carry the central crural sleeve on its tibia, blending at either joint."""
    stifle, hock = np.asarray(limb["joints"])[1:3]
    axis = hock - stifle
    length = np.linalg.norm(axis)
    direction = axis / length
    offset = positions - stifle
    along = offset @ direction
    radius = np.linalg.norm(offset - along[:, None]*direction, axis=1)

    def smooth(value):
        t = np.clip(value, 0, 1)
        return t*t*(3-2*t)

    fraction = along / length
    # Gradual release on the rounded stifle and the caudal heel. Exclude the
    # opposite leg and the adjacent flank above the muscular proximal crus.
    proximal = smooth((fraction+.316)/.949)
    # Distribute support across the proximal muscle. Carry the lower shaft
    # more firmly while the caudal heel retains its natural flexion.
    support = .65 + .35*smooth((fraction-.21)/.54)
    sleeve = support * proximal * smooth((1.14-fraction)/.36)
    sleeve *= smooth((.273-radius)/.080)
    sleeve *= smooth((limb["side"]*positions[:, 0]+.005)/.090)
    sleeve *= smooth((stifle[1]+.227-positions[:, 1])/.188)
    for bone in chain:
        chain[bone] *= 1-sleeve
    chain[limb["bones"][1]] += sleeve
    return share + (1-share)*sleeve
