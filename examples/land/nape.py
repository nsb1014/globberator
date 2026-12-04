"""Blend the Beagle's occiput into its shoulder while the face follows its head."""
import numpy as np


def head_weights(builder, positions, weights):
    """Turn the skin envelope through the jaw angle below the caudal skull.

    The oblique plane approximately connects the back of the crown with the
    underside of the mandibular ramus. The ears and facial parts have their
    own rigid carriers. The eye and nasal skin falls above the rigid boundary.
    """
    head = next(p for p in builder.parts_rig if p["part"] == "beagle_head")
    bone = head["bone"]
    local = positions - np.asarray(builder.rest[bone])
    projection = .82 * local[:,1] + .57 * local[:,2]
    t = np.clip((projection + .147) / .185, 0, 1)
    share = t * t * (3 - 2*t)
    return {**{b: w * (1-share) for b, w in weights.items()}, bone: share}


def relax_nape(builder, obj):
    """Relax the meeting of the two volumetric casts in a local ellipse."""
    from .kit import to_blender
    head = next(p for p in builder.parts_rig if p["part"] == "beagle_head")
    p = np.array([v.co[:] for v in obj.data.vertices])
    mount = np.array(to_blender(builder.rest[head["bone"]]))
    relative = p - mount
    forward, up = -relative[:, 1], relative[:, 2]
    along = .82 * up + .57 * forward
    across = .82 * forward - .57 * up
    # Keep smoothing off the eye, lip line, ear root and shoulder.
    weight = np.exp(-((along+.013)/.068)**2-((across+.04)/.16)**4)
    builder.smooth_socket_group(obj, weight, 26)
