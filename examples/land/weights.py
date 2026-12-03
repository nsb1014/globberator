"""Smooth Beagle skin weights in native coordinates (+Y up, +Z forward)."""
import numpy as np

from .nape import head_weights


def transition(value):
    t = np.clip(value, 0, 1)
    return t * t * (3 - 2*t)




def elbow_carriers(builder, positions, weights, spine, torso):
    # Local coordinates in standing-height units about the paired elbow mounts.
    # Two continuous fitted surfaces partition the existing ipsilateral
    # humerus, radius and thorax weights. All frames use the same rest field.
    signed_x, height, forward = positions.T
    lateral = np.abs(signed_x)
    x = (lateral - .115) / .105
    y = (height - .475) / .22
    z = (forward - .165) / .16
    quadratic = np.column_stack((np.ones(len(x)), x, y, z, x*y, x*z, y*z, x*x, y*y, z*z))
    arm_surface = [-.46, 1.03, -3.04, .49, .61, .13, -.27, -.15, 1.15, .14]
    radius_surface = [1.26, .63, -5.09, .25, .08, -.06, .12, -.18, .33, .23]
    arm_fraction = 1 / (1 + np.exp(-np.clip(quadratic @ arm_surface, -60, 60)))
    radius_fraction = 1 / (1 + np.exp(-np.clip(quadratic @ radius_surface, -60, 60)))

    # Fade into the existing shaft, shoulder cap and caudal ribs.
    blend = transition((height - .245)/.11) * transition((.91 - height)/.16)
    blend *= transition((lateral - .051)/.049) * transition((.27 - lateral)/.06)
    blend *= transition((forward + .045)/.095) * transition((.46 - forward)/.095)

    spine_delta = np.zeros(len(x))
    for limb in builder.limbs:
        if limb["uid"] != "fore":
            continue
        upper, lower = limb["bones"][:2]
        amount = blend * (limb["side"]*signed_x > 0)
        available = torso + weights[upper] + weights[lower]
        limb_share = available * arm_fraction
        upper_delta = amount * (limb_share*(1-radius_fraction) - weights[upper])
        lower_delta = amount * (limb_share*radius_fraction - weights[lower])
        weights[upper] += upper_delta
        weights[lower] += lower_delta
        spine_delta -= upper_delta + lower_delta
    for index, bone in enumerate(builder.spine_bones):
        weights[bone] += spine_delta * spine[:,index]


def field(builder, positions):
    x, height, forward = positions.T
    height = height - builder.shift_y
    rear = transition((-.29-forward)/.32)
    used = np.zeros(len(x))
    weights = {}
    for limb in builder.limbs:
        if limb["uid"] == "stern":
            share = transition((-.47-forward)/.19)*transition((height-.82)/.19)
            weights.update(builder.chain_weights(limb, positions, share))
        else:
            is_rear = limb["uid"] == "hind"
            side = limb["side"]
            # The broad front muscle sheet and deeper hip have different
            # ranges. Distal skin gradually resolves to a single support.
            if is_rear:
                gate, distal_top, medial, side_width = .288, .598, .625, .112
                top, span, plateau, fade, joint_span = 1.240, 1.161, .158, .372, .977
            else:
                gate, distal_top, medial, side_width = .26, .42, .50, .17
                top, span, plateau, fade, joint_span = .99, .50, .09, .56, 1.600
            distal = transition((distal_top-height)/.34)
            lateral = medial+(1-medial)*transition((abs(x)-.01)/gate)
            lateral += (1-lateral)*distal
            belt = transition((x*side+side_width)/(2*side_width))
            belt = belt + (transition((x*side+.035)/.07)-belt)*distal
            seat = transition((top-height)/span)
            seat += (1-seat)*transition((.50-height)/.36)
            root = limb["joints"][0].z
            proximal = 1-transition((abs(forward-root)-plateau)/fade)
            proximal += (1-proximal)*transition((.54-height)/.13)
            share = (rear if is_rear else 1-rear)*seat*lateral*belt*proximal
            if not is_rear:
                # The sternum and the back half of the ribcage are carried by
                # the spine. Only the local skin over the humerus follows its
                # excursion. Release this mask down the anatomically free leg.
                free = transition((.53-height)/.22)
                across = transition((abs(x)-.026)/.124)
                cranial = transition((forward+.045)/.205)
                humeral = across * cranial * (.20+.80*transition((.76-height)/.34))
                anchored = free+(1-free)*humeral
                # Let the skin fold over a broad axillary area on the sides;
                # keep the sternum and rear ribs on their original torso field.
                flex = transition((.600-height)/.507)
                outer = transition((abs(x)-.016)/.383)
                front = transition((forward+.095)/.213)
                sleeve = outer*front*(.20+.80*transition((.81-height)/.334))
                broadened = flex+(1-flex)*sleeve
                local = transition((abs(x)-.037)/.075)*transition((forward+.035)/.087)
                share *= anchored + local*(broadened-anchored)
                # Near the elbow the free brachium narrows to a single
                # forearm. Its central shaft belongs to the ipsilateral radius;
                # the medial sternum and caudal ribs retain their trunk carrier.
                shoulder, elbow = limb["joints"][:2]
                along = np.clip((height+builder.shift_y-elbow.y)/(shoulder.y-elbow.y),0,1)
                axis = elbow.z + along*(shoulder.z-elbow.z)
                outer_arm = transition((side*x-.048)/.090)
                sleeve_axis = 1-transition((abs(forward-axis)-.038)/.141)
                muscle = 0.124*outer_arm*sleeve_axis*transition((0.602-height)/0.550)
                share += (1-share)*muscle*(1-rear)
                carpus = limb["joints"][2]
                distal_t = np.clip((elbow.y-positions[:,1])/(elbow.y-carpus.y),0,1)
                radial_axis = elbow.z + distal_t*(carpus.z-elbow.z)
                radial = 1-transition((abs(forward-radial_axis)-.025)/.046)
                ipsilateral = transition((side*x-.033)/.047)
                free_forearm = transition((.390-height)/.200)*radial*ipsilateral
                share += (1-share)*free_forearm*(1-rear)
                # Each lower leg is an independent volume. Its opposite limb
                # cannot drive the radial shaft through the space between them.
                same_side = transition((side*x+.012)/.055)
                free_side = transition((.55-height)/.150)*radial
                share *= 1-free_side*(1-same_side)
            # Spread the transfer across the muscular elbow/stifle; the
            # actual geometry, IK radii and terminal paw attachment stay fixed.
            radii = list(limb["radii"])
            radii[1] *= joint_span
            if not is_rear:
                radii[2] *= 1.04
            chain = builder.chain_weights({**limb, "radii":radii}, positions, share)
            if not is_rear:
                # Measured shaft stations are material cross-sections, so their
                # center and diameter should follow the radius during bending.
                forearm = carpus-elbow
                fraction = ((positions-np.asarray(elbow))@np.asarray(forearm)) / forearm.length_squared
                distance = np.linalg.norm(positions-np.asarray(elbow)-fraction[:,None]*np.asarray(forearm),axis=1)
                shaft = transition((fraction+0.378)/0.898)*transition((1.03-fraction)/.31)
                shaft *= (1-transition((distance-0.099)/0.140))*same_side
                for bone in chain:
                    chain[bone] *= 1-shaft
                chain[limb["bones"][1]] += shaft
                share += (1-share)*shaft
                # The medial brisket hangs from the thorax between the arms.
                # Transfer across its breadth only above the free forearm.
                upper = transition((height-.355)/.073)
                half_chest = transition((side*x-.028)/.104)
                support = 1-upper*(1-half_chest)
                for bone in chain:
                    chain[bone] *= support
                share *= support
            if is_rear:
                from .hind_shape import tibial_weights
                share = tibial_weights(limb, positions, share, chain)
            weights.update(chain)
        used += share

    # A broad continuous spine distribution avoids a tiny, overloaded strip
    # where the last two closely spaced neck vertebrae meet the poll.
    centers = np.asarray(builder.spine.vpos)
    station = centers[:,2] + .55*(centers[:,1]-builder.shift_y)
    along = forward + .55*height
    spine = np.exp(-.5*((along[:,None]-station)/.16)**2)
    spine /= spine.sum(axis=1,keepdims=True)
    torso = np.clip(1-used,0,1)
    for i,bone in enumerate(builder.spine_bones):
        weights[bone] = torso * spine[:,i]
    elbow_carriers(builder, positions, weights, spine, torso)
    return head_weights(builder, positions, weights)
