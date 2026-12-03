"""Four-beat walk with planted contacts and a forelimb-specific carpal recovery.

The armature stays in place. Its sampled travel is recorded along recipe +Z
for applications that place the creature in a moving world.
"""
import json
from math import cos, pi, radians, sin

from mathutils import Vector

from globberator import baker, file_format
from globberator.animator import Animator, two_span, write_pose, smooth

FRAMES = 32
DUTY = .61
FORE_DELAY = .15


class RelaxedWalk(Animator):
    def track(self, name):
        if name == "head_pitch" and hasattr(self, "stride_phase"):
            # Keep the muzzle attentive and slightly forward on a quiet walk.
            return 7. + 1.6 * cos(4 * pi * (self.stride_phase - .06))
        return super().track(name)

    def _gait_bob(self, legs):
        if not hasattr(self, "stride_phase"):
            return super()._gait_bob(legs)
        # Broad lift as the loaded foreleg comes under the shoulder. A smooth
        # two-beat curve avoids a drop when a leg enters or leaves the support set.
        return .007 * self.leg_len * cos(4 * pi * (self.stride_phase - FORE_DELAY - DUTY / 2))

    def _roll_profile(self, leg, stance_phase = None, profile = None):
        if not hasattr(self, "stride_phase") or stance_phase is not None:
            return super()._roll_profile(leg, stance_phase, profile)
        pitch, pivot = super()._roll_profile(leg, stance_phase, profile)
        if leg["swinging"]:
            s = leg["swing_t"]
            # The unloaded toes trail beneath the flexing wrist. They untuck
            # before maximum forward reach. Contact uses the actual pad support.
            recover = sin(pi * s)**2
            held = radians(32 if leg["l"]["uid"] == "fore" else 21) * recover
            pitch += held
        return pitch, pivot

    def _hock_chain(self, leg, parent, root, ankle):
        if not hasattr(self, "stride_phase") or leg["l"]["uid"] != "fore":
            return super()._hock_chain(leg, parent, root, ankle)
        phase = leg["phase"]
        side = leg["side"]
        lengths = leg["lengths"]
        # Translate only the buried forelimb origin. The thorax remains on its
        # own bones. Fore-aft excursion is ±.016 withers heights on this model.
        shoulder = root + Vector((0, 0, .022 * self.leg_len * cos(2 * pi * (phase + .01))))
        if leg["swinging"]:
            swing = leg["swing_t"]
            # Flex promptly after push-off; maintain the fold as the
            # elbow starts advancing, then open the pastern for landing.
            tuck = smooth(min(swing / .40, 1.)) * (1. - smooth(max(0., (swing - .52) / .48)))
            angle = 10 - 33 * tuck
        else:
            angle = 12 + 10 * sin(pi * leg["stance_t"])**2
        # The metacarpal axis has its own sagittal rhythm. Solving upper
        # arm and forearm to the carpus keeps the elbow behind the shoulder.
        lower = Vector((.044 * side, -cos(radians(angle)), sin(radians(angle)))).normalized()
        wrist = ankle - lower * lengths[2]
        line = wrist - shoulder
        if line.length > sum(lengths[:2]) - .0003:
            straight = (ankle - shoulder).normalized()
            for j in range(1, 25):
                pastern_axis = lower.lerp(straight, j / 24).normalized()
                wrist = ankle - pastern_axis * lengths[2]
                line = wrist - shoulder
                if line.length <= sum(lengths[:2]) - .0003:
                    break
        distance = min(line.length, sum(lengths[:2]) - .0002)
        direction = line.normalized()
        elbow = two_span(shoulder, direction, distance, lengths[:2], Vector((side * .06, 0, -1)))
        return [shoulder, elbow, wrist, ankle]


def bake(arm, rig):
    """Replace walk. Return (duration_seconds, legs/frames contact manifest)."""
    ad = arm.animation_data_create()
    ad.action = None
    for t in list(ad.nla_tracks):
        if t.name == "walk":
            ad.nla_tracks.remove(t)
        else:
            t.mute = True
    anim = RelaxedWalk(rig)
    anim.play("walk")
    duration = FRAMES / baker.FPS
    stride = .75 * anim.leg_len
    anim.duty = DUTY
    anim.gait_freq = 1 / duration
    anim.speed = stride / duration
    anim.walk_settle = .036 * anim.leg_len
    # Axis is set explicitly below. Suppress the procedural forward body tilt
    # intended for acceleration, since this cyclic walk has constant speed.
    anim.move_dir = Vector((0, 0, 0))
    poses = []
    roots = []
    schedule = []
    for frame in range(FRAMES + 1):
        phase = frame / FRAMES
        anim.stride_phase = anim.gait_clock = phase
        anim.otime = anim.time = phase * duration
        anim.tail_clock = phase
        travel = stride * phase
        anim.world.o = Vector((0, 0, travel))
        standing = []
        for leg in anim.legs:
            fore = leg["l"]["uid"] == "fore"
            touch = (0 if leg["side"] > 0 else .50) + (FORE_DELAY if fore else 0)
            q = (phase - touch) % 1
            leg["phase"] = q
            leg["swinging"] = q >= DUTY
            leg["stance_t"] = min(q / DUTY, 1)
            leg["swing_t"] = max((q - DUTY) / (1 - DUTY), 0)
            # In world space the stance foot is stationary. The swing uses a
            # zero-velocity easing between successive fixed footprints.
            s = leg["swing_t"]
            advance = s * s * s * (10 + s * (-15 + 6 * s))
            local_z = stride * (DUTY / 2 - q + advance)
            sole = leg["rest_j"][-1] + leg["sole_local"]
            if not fore:
                # Step under the hip and advance from the fitted hind stance.
                sole.z += .07 * anim.leg_len
            lift = 0.
            if leg["swinging"]:
                lift = anim.leg_len * (.105 if fore else .10) * sin(pi * s)**1.6
            else:
                standing.append(rig["names"][leg["bones"][-1]])
            leg["foot"] = Vector((sole.x, lift, sole.z + travel + local_z))
        anim.pose()
        write_pose(arm, anim)
        snapshot = baker._snapshot(arm)
        if poses:
            for name, (_, rotation, _) in snapshot.items():
                if rotation.dot(poses[-1][name][1]) < 0:
                    rotation.negate()
        poses.append(snapshot)
        roots.append([0., 0., travel, 0.])
        schedule.append({"time":frame / baker.FPS, "travel":[0., 0., travel], "stance":standing})
    poses[-1] = poses[0]
    act = baker._keyframe(arm, "walk", poses)
    for fc in baker._action_curves(act, getattr(ad, "action_slot", None)):
        for pt in fc.keyframe_points:
            pt.interpolation = "LINEAR"
    act[file_format.ACTION_LOOP] = True
    act[file_format.ACTION_LENGTH] = duration
    act[file_format.ACTION_ROOT_TRAVEL] = json.dumps({"fps":baker.FPS, "columns":["x", "y", "z", "yaw_degrees"], "samples":roots})
    baker._add_track(arm, "walk", act)
    return duration, {"legs":{rig["names"][l["bones"][-1]]:l["length"] for l in anim.legs}, "frames":schedule}
