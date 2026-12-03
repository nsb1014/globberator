"""Run independent half-frame audits for all four delivery clips and compress raw reports.

python3 audit.py RUNTIME FINAL_EXPORT AUDIT_DIR
"""
import gzip
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

runtime, export, out = (Path(value).resolve() for value in sys.argv[1:])
out.mkdir(parents=True, exist_ok=True)
asset = export / "beagle.glb"
report = json.loads((export / "beagle.report.json").read_text())
options = json.loads((export / "expectations.json").read_text())
clips = ["idle", "walk", "run", "sniff"]
assert set(report["clips"]) == set(clips)

# Stance labels between baked samples are assigned only if both endpoints agree
# the same paw is loaded. Travel is linear between baked transforms for these
# straight gaits. Exactly timed sample labels and leg-length tolerance are kept.
for clip in ("walk", "run"):
    schedule = report["checks"][clip]["contacts"]["schedule"]
    frames = []
    for a,b in zip(schedule["frames"], schedule["frames"][1:]):
        frames.extend([a, {"time": (a["time"] + b["time"])/2,
            "travel": [(x+y)/2 for x,y in zip(a["travel"], b["travel"])],
            "stance": sorted(set(a["stance"]) & set(b["stance"]))}])
    options[clip]["stance"] = {"legs":schedule["legs"], "frames":frames+[schedule["frames"][-1]]}
(out / "dense-expectations.json").write_text(json.dumps(options, indent=2))
summary = {"asset":asset.name, "sha256":hashlib.sha256(asset.read_bytes()).hexdigest(), "clips":{}}
env = {**os.environ, "OPENBLAS_NUM_THREADS":"1", "OMP_NUM_THREADS":"1"}
for clip in clips:
    with tempfile.TemporaryDirectory(dir=out) as temp:
        raw = Path(temp)/"report.json"
        command = ["blender","-b","-t","2","--python-exit-code","1","-P",str(runtime/"pf.py"),"--",
                   "audit",str(asset),"--clip",clip,"--frame-step",".5","--expectations",
                   str(out/"dense-expectations.json"),"--out",str(raw)]
        for name in clips:
            command.extend(["--expect-clip", name])
        with (out/f"{clip}.log").open("w") as log:
            subprocess.run(command, check=True, stdout=log, stderr=subprocess.STDOUT, env=env)
        measured = json.loads(raw.read_text())
        with raw.open("rb") as src, gzip.open(out/f"{clip}.json.gz","wb",compresslevel=3) as dst:
            while block := src.read(1024*1024):
                dst.write(block)
    assert measured["sha256"] == summary["sha256"]
    metrics = measured["clips"][clip]
    episodes = [episode for rows in metrics["strain_episodes"].values() for episode in rows]
    extremes = sorted(episodes,key=lambda e:e["ratio"])
    summary["clips"][clip] = {
        "playback":metrics["playback"], "samples":len(metrics["sample_frames"]),
        "first_last":metrics["sample_frames"][::len(metrics["sample_frames"])-1],
        "unexpected_clips":measured["unexpected_clips"], "missing_clips":measured["missing_clips"],
        "unweighted":{name:len(row["unweighted"]) for name,row in measured["bind"]["meshes"].items()},
        "compressed_edges":metrics["compressed_edges"], "stretched_edges":metrics["stretched_edges"],
        "min_ratio":metrics["min_edge_ratio"], "max_ratio":metrics["max_edge_ratio"],
        "episodes":len(episodes),
        "worst_episodes":[{k:e[k] for k in ("check","peak_frame","rest_position","bone_hint","ratio")}
                          for e in ([extremes[0], extremes[-1]] if extremes else [])],
        "ground":metrics["ground"], "stance":metrics["stance_contacts"],
        "witnesses":[{k:v for k,v in w.items() if k!="samples"} for w in metrics["witnesses"]],
        "continuity":metrics["continuity"], "lost_shell_contacts":metrics["lost_shell_contacts"],
        "new_shell_contacts":metrics["new_shell_contacts"],
        "thresholds":metrics["thresholds"]
    }
    (out/"dense-summary.json").write_text(json.dumps(summary,indent=2))
    print(clip,metrics["playback"],len(metrics["sample_frames"]),"sample frames",flush=True)
