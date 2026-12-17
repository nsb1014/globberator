"""Authored actions for the horned cat. Writes ops for `apply`. Named tracks are [t, value] in seconds;
bone tracks are [t, x, y, z] degrees (local Euler). Mirrored pairs get [x, -y, -z] on the right side."""
import json, sys

def mirror(tracks):
    out = dict(tracks)
    for k, v in tracks.items():
        if k.startswith("bone:") and "_L." in k:
            out[k.replace("_L.", "_R.")] = [[t, x, -y, -z] for t, x, y, z in v]
    return out

def loop_osc(period, amp, base=0.0, n=8, phase=0.0):
    import math
    return [[round(period * i / n, 4), round(base + amp * math.sin(2 * math.pi * (i / n + phase)), 4)] for i in range(n + 1)]

clips = {}
# Lying rest: the reference pose. Body lowered, forepaws extended ahead, slow breathing, glances, tail swish.
L = 6.0
clips["lie"] = {"loop": True, "length": L, "tracks": mirror({
    "crouch": [[0, 0.5], [L, 0.5]],
    "body_lift": loop_osc(L, 0.012, n=8),
    "body_pitch": [[0, -3], [L, -3]],
    "head_pitch": [[0, 6], [2.0, 2], [4.0, 9], [L, 6]],
    "head_yaw": [[0, 0], [1.5, 14], [3.0, 14], [4.5, -8], [L, 0]],
    "tail_lift": [[0, -18], [L, -18]],
    "bone:fore_upper_L.rotation": [[0, -38, 0, 0], [L, -38, 0, 0]],
    "bone:fore_lower_L.rotation": [[0, -20, 0, 0], [L, -20, 0, 0]],
    "bone:tail_1.rotation": [[0, 0, 28, 0], [L, 0, 28, 0]],
    "bone:tail_2.rotation": [[0, 0, 30, 0], [L, 0, 30, 0]],
    "bone:tail_3.rotation": [[0, 0, 30, 0], [1.5, 0, 40, 0], [3.0, 0, 30, 0], [4.5, 0, 20, 0], [L, 0, 30, 0]],
    "bone:tail_4.rotation": [[0, 0, 22, 0], [1.5, 0, 30, 0], [3.0, 0, 22, 0], [4.5, 0, 12, 0], [L, 0, 22, 0]],
    "bone:ear_L.rotation": [[0, 0, 0, 0], [2.6, 0, 0, 0], [2.8, 12, 0, 0], [3.0, 0, 0, 0], [L, 0, 0, 0]],
})}
# Eating from the ground: crouch at the shoulders, lower the head to the food, chew with a head bob.
E = 6.0
chew = [[0, 52]] + [[round(0.25 * i, 3), 52 + (6 if i % 2 else 0)] for i in range(1, 24)] + [[E, 52]]
clips["eat"] = {"loop": True, "length": E, "tracks": mirror({
    "crouch": [[0, 0.2], [E, 0.2]],
    "body_pitch": [[0, 12], [E, 12]],
    "head_pitch": chew,
    "head_yaw": [[0, 0], [3.0, 6], [E, 0]],
    "tail_lift": [[0, -8], [E, -8]],
})}
# Pounce: gather and wiggle, spring with forepaws reaching, land and recover. One-shot, in place.
clips["pounce"] = {"loop": False, "length": 1.1, "tracks": mirror({
    "crouch": [[0, 0], [0.3, 0.32], [0.4, 0.3], [0.48, 0.34], [0.56, 0.0], [0.8, 0.0], [0.88, 0.22], [1.1, 0.0]],
    "body_roll": [[0, 0], [0.3, 0], [0.36, 3], [0.42, -3], [0.48, 0], [1.1, 0]],
    "body_pitch": [[0, 0], [0.3, 7], [0.5, 4], [0.6, -14], [0.74, 6], [0.88, 6], [1.1, 0]],
    "jump": [[0, 0], [0.52, 0], [0.64, 0.55], [0.74, 0.4], [0.82, 0], [1.1, 0]],
    "head_pitch": [[0, 0], [0.3, 12], [0.6, -4], [0.88, 6], [1.1, 0]],
    "tail_lift": [[0, 0], [0.3, 14], [0.6, -12], [1.1, 0]],
    "bone:fore_upper_L.rotation": [[0, 0, 0, 0], [0.52, 0, 0, 0], [0.64, -50, 0, 0], [0.76, -28, 0, 0], [0.84, 0, 0, 0], [1.1, 0, 0, 0]],
    "bone:fore_lower_L.rotation": [[0, 0, 0, 0], [0.52, 0, 0, 0], [0.64, -15, 0, 0], [0.84, 0, 0, 0], [1.1, 0, 0, 0]],
    "bone:hind_upper_L.rotation": [[0, 0, 0, 0], [0.52, 0, 0, 0], [0.64, 32, 0, 0], [0.76, 12, 0, 0], [0.84, 0, 0, 0], [1.1, 0, 0, 0]],
})}
# Headbutt: rear back with the head up, then drive the horns down and forward, recover.
clips["headbutt"] = {"loop": False, "length": 1.2, "tracks": mirror({
    "body_lift": [[0, 0], [0.38, 0.07], [0.56, -0.02], [0.75, 0], [1.2, 0]],
    "body_pitch": [[0, 0], [0.38, -12], [0.56, 14], [0.75, 10], [1.2, 0]],
    "head_pitch": [[0, 0], [0.38, -22], [0.56, 42], [0.62, 40], [0.78, 30], [1.2, 0]],
    "crouch": [[0, 0], [0.2, 0.08], [0.38, 0.0], [0.58, 0.14], [0.8, 0.1], [1.2, 0]],
    "shake": [[0, 0], [0.56, 0], [0.6, 0.35], [0.7, 0], [1.2, 0]],
    "tail_lift": [[0, 0], [0.38, 18], [0.6, 26], [1.2, 0]],
    "bone:ear_L.rotation": [[0, 0, 0, 0], [0.38, -15, 0, 0], [0.56, -25, 0, -10], [0.9, 0, 0, 0], [1.2, 0, 0, 0]],
})}
def as_overlay(clip, period=6.0):
    """Authored loops record frame 0 un-posed; ride the idle loop instead (overlay times are fractions)."""
    L = clip["length"]
    ov = {}
    for k, keys in clip["tracks"].items():
        ks = [[round(k0[0] / L, 5)] + k0[1:] for k0 in keys]
        ov[k] = ks
    return {"base": "idle", "overlay": ov}

import math
def cancel_idle_look(n=48):
    # idle look: 22 sin(2pi phi) + 9 sin(6pi phi + 1) degrees (anim/pose.rs), phase phi over the 6 s loop
    return [[round(i / n, 5), round(-(22 * math.sin(2 * math.pi * i / n) + 9 * math.sin(6 * math.pi * i / n + 1)), 3)] for i in range(n + 1)]
clips["lie"]["tracks"].pop("head_yaw")
clips["lie"] = as_overlay(clips["lie"]); clips["eat"] = as_overlay(clips["eat"])
clips["eat"]["overlay"]["head_yaw"] = cancel_idle_look()
ALL = ["idle", "walk", "trot", "gallop", "sniff", "eat", "lie", "pounce", "headbutt"]
ops = [{"op": "set", "path": f"motion.clips.{k}", "value": v} for k, v in clips.items()]
ops += [{"op": "set", "path": "motion.include", "value": ALL},
        {"op": "set", "path": "expectations.clips", "value": ALL}]
ops += [json.loads(x) for x in sys.argv[2:]]
json.dump(ops, open(sys.argv[1], "w"), indent=1)
