"""Secondary pinna flexion from the actual pose of the skull, in standing-height units."""
import numpy as np
from scipy.ndimage import gaussian_filter1d


def response(head_matrices, root, free_end, side, rate, loop):
    """Return local bending rotation vectors for three successive ear sections.

    The source matrices take standing model-space points into each posed frame.
    For loops the input includes one repeated endpoint. Sniff uses held ends.
    """
    motion = head_matrices[:-1] if loop else head_matrices
    rotations = motion[:, :3, :3]
    mass_center = .48 * np.asarray(root) + .52 * np.asarray(free_end)
    path = np.einsum("tij,j->ti", rotations, mass_center) + motion[:, :3, 3]
    mode = "wrap" if loop else "nearest"
    # Filter the position before differentiating. Integer-frame animation keys
    # would otherwise give instantaneous acceleration spikes in slow gestures.
    sigma = .033 * rate
    acceleration = gaussian_filter1d(path-path[0], sigma, axis=0, order=2, mode=mode) * rate**2
    gravity = np.array([0., 0., -25.5])  # g for a ~0.385 m standing Beagle
    inertia = -np.einsum("tji,tj->ti", rotations, acceleration) / -gravity[2]
    local_gravity = np.einsum("tji,j->ti", rotations, gravity) / -gravity[2]
    down = np.array([0., 0., -1.])
    gravity_change = .72 * (local_gravity - down) + inertia
    direction = np.asarray(free_end) - np.asarray(root)
    direction /= np.linalg.norm(direction)
    torque = np.cross(direction, gravity_change)
    # A pendant couples to the outside air and cheek asymmetrically. As the
    # skull turns down from its crest, the unsupported edge billows away.
    unloading = np.maximum(0., inertia[:, 2])**1.35
    pitch = np.tanh(torque[:, 0] / .85) * .85
    outward = np.tanh((1.33*unloading - side*.38*torque[:, 1]) / 1.15) * 1.15
    outward = np.maximum(.27*outward, outward)
    # The broad caudal edge rolls laterally as the skull falls. In the
    # loaded direction the cheek limits the reciprocal turn. Most of this
    # change of aspect is carried near the base, leaving the lower leaf soft.
    roll_load = np.tanh(1.2*inertia[:, 2] + .29*inertia[:, 1])
    twist = -side * (np.maximum(roll_load, 0.) + .40*np.minimum(roll_load, 0.))
    targets = np.stack([pitch, -side*outward, twist], axis=1)
    # The buried base moves least; progressively softer cartilage lets the
    # free rim finish its turn after the fold above it.
    gains = np.array([[.41,.34,.528],[.33,.57,.352],[.28,.65,.176]])
    frequencies = np.array([6.6,4.2,3.1])
    damping = np.array([.83,.77,.69])
    omega = 2*np.pi*frequencies[:,None]
    angle = np.zeros((3,3))
    velocity = np.zeros_like(angle)
    output = np.empty((len(targets),3,3))
    for cycle in range(6 if loop else 1):
        for index, target in enumerate(targets):
            velocity += (omega**2*(gains*target-angle) - 2*damping[:,None]*omega*velocity)/rate
            angle += velocity/rate
            output[index] = angle
    # The supported inside margin beds against the cheek on the return.
    # A smooth unilateral stop limits only the cheekward roll; the larger
    # outward turn remains free. Limits follow each section's lever arm.
    inward = side * output[:, :, 2]
    limit = np.deg2rad([2.6, 1.65, .9])
    output[:, :, 2] = side * (np.minimum(inward, 0.) + limit*np.tanh(np.maximum(inward, 0.)/limit))
    if loop:
        output = np.concatenate([output, output[:1]])
    return output
