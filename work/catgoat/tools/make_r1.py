"""Blockout generator for the horned cat (r1). Edits after r1 go through `apply`."""
import json, sys
src = json.load(open(sys.argv[1]))
r = dict(src)
r["name"] = "horned_cat"
r["notes"] = ("Juvenile horned cat (cat body, goat-kid horns, large sideways ears, spiked tail). "
              "Reference: single near-front view of a crouching animal; trunk, hind legs and tail length are inferred.")
r["scale"] = {"measure": "withers", "meters": 0.3}
# Kitten trunk: lower, rounder, a little shorter than the template.
st = [
 ("r0", 0.47, -0.60, 0.10, 0.12),
 ("r1", 0.49, -0.52, 0.16, 0.18),
 ("r2", 0.49, -0.34, 0.18, 0.20),
 ("r3", 0.48, -0.15, 0.185, 0.205),
 ("r4", 0.49, 0.03, 0.18, 0.205),
 ("r5", 0.52, 0.17, 0.16, 0.18),
 ("r6", 0.60, 0.26, 0.13, 0.14),
 ("r7", 0.69, 0.31, 0.115, 0.115),
 ("r8", 0.77, 0.34, 0.11, 0.10),
]
r["spine"] = [dict(id=i, y=y, z=z, w=w, h=h) for i, y, z, w, h in st]
fore, hind, tail = r["limbs"]
s = 0.74
fore["mount"] = {"bind": ["r4", "r5", 0.5], "theta": -30, "depth": 0.8}
fore["segments"] = [[0.006, -0.17, -0.07], [0, -0.17, 0.03], [0.002, -0.10, 0.02]]
fore["radii"] = [0.08, 0.06, 0.05, 0.042]
fore["tip"] = {"part": "paw_padded", "params": {"size": 0.95, "spread": 0.45}, "forward": [0, 0, 1], "up": [0, 1, 0]}
hind["mount"] = {"bind": ["r1", "r2", 0.25], "theta": -12, "depth": 0.55}
hind["segments"] = [[0.02, -0.18, 0.04], [-0.003, -0.13, -0.17], [-0.004, -0.15, 0.0]]
hind["radii"] = [0.11, 0.085, 0.052, 0.044]
hind["tip"] = {"part": "paw_padded", "params": {"size": 1.0, "spread": 0.4}, "forward": [0, 0, 1], "up": [0, 1, 0]}
# Long tail, rising then trailing (reference shows it at least as long as the trunk).
tail["mount"] = {"bind": ["r0", "r1", 0.4], "theta": 90, "depth": 0.7}
tail["segments"] = [[0, 0.06, -0.12], [0, 0.04, -0.13], [0, 0.03, -0.13], [0, 0.02, -0.12], [0, 0.01, -0.11], [0, 0.0, -0.09]]
tail["radii"] = [0.05, 0.046, 0.042, 0.038, 0.034, 0.028, 0.018]
r["rig"]["spine"] = [
 {"name": "pelvis", "station": "r1"}, {"name": "spine1", "station": "r2"},
 {"name": "spine2", "station": "r3"}, {"name": "chest", "station": "r4"},
 {"name": "neck1", "station": "r6"}, {"name": "neck2", "station": "r7"},
 {"name": "head", "station": "r8"}]
r["parts"] = [
 {"uid": "head", "part": "blob", "mount": {"bind": ["r7", "r8", 1], "theta": 0, "depth": 0}, "bone": "head",
  "params": {"radii": [0.15, 0.14, 0.14], "offset": [0, 0.05, 0.05], "blend": 0.05}},
 {"uid": "cheeks", "part": "blob", "on": "head", "params": {"radii": [0.07, 0.07, 0.07], "offset": [0.075, -0.01, 0.10], "blend": 0.05}},
 {"uid": "snout", "part": "blob", "on": "head", "mirror": False,
  "params": {"radii": [0.07, 0.055, 0.06], "offset": [0, -0.035, 0.155], "blend": 0.04}},
 {"uid": "chin", "part": "blob", "on": "head", "mirror": False,
  "params": {"radii": [0.045, 0.03, 0.045], "offset": [0, -0.085, 0.13], "blend": 0.03}},
 {"uid": "nose", "part": "blob", "on": "head", "mirror": False,
  "params": {"radii": [0.022, 0.016, 0.016], "offset": [0, -0.012, 0.21], "blend": 0.008, "tone": 0.12, "tag": "nose"}},
 {"uid": "eye", "part": "eye_camera", "on": "head", "offset": [0.06, 0.03, 0.12],
  "params": {"size": 1.9, "facing_deg": 15, "bulge": 0.6, "slit": 0.9}},
 {"uid": "ear", "part": "ear_pinna", "on": "head", "offset": [0.12, 0.05, -0.02], "rot": [0, 0, -55],
  "params": {"size": 2.4, "point": 0.85, "cup": 0.7, "flat": 0.15}},
 {"uid": "horn", "part": "horn_sweep", "on": "head", "offset": [0.055, 0.12, 0.0],
  "params": {"length": 0.36, "width": 0.07, "splay": 0.3, "lift": 1.0, "sweep": 0.45, "taper": 0.9, "hook": 0.15}},
]
r["expectations"] = {"clips": ["idle", "walk", "trot", "gallop", "sniff"], "views": ["side", "front", "three_quarter", "head"]}
r["motion"] = {"fps": 30, "include": ["idle", "walk", "trot", "gallop", "sniff"]}
json.dump(r, open(sys.argv[2], "w"), indent=1)
