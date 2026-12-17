"""Render variants of a recipe: sweep.py BASE OUTDIR VIEW 'label=json-patch' ...
patch is a dict {part_uid: {field: value}} merged into that part (params merged)."""
import json, sys, subprocess, os
from concurrent.futures import ThreadPoolExecutor
from PIL import Image, ImageDraw
base, out, view = sys.argv[1], sys.argv[2], sys.argv[3]
os.makedirs(out, exist_ok=True)
def job(arg):
    label, patch = arg.split("=", 1)
    r = json.load(open(base)); patch = json.loads(patch)
    for uid, ch in patch.items():
        tgt = next((p for p in r["parts"] if p["uid"] == uid), None) or next(l for l in r["limbs"] if l["uid"] == uid)
        for k, v in ch.items():
            if k == "params": tgt.setdefault("params", {}).update(v)
            else: tgt[k] = v
    rp = f"{out}/{label}.json"; json.dump(r, open(rp, "w"))
    subprocess.run(["rust/target/release/globberator", "render", rp, "--views", view, "--size", "600x450", "--out", f"{out}/{label}"], capture_output=True)
    return label, f"{out}/{label}/{view.split(',')[0]}.png"
res = list(ThreadPoolExecutor(4).map(job, sys.argv[4:]))
ims = [(l, Image.open(p)) for l, p in res if os.path.exists(p)]
W, H = ims[0][1].size; cols = min(4, len(ims)); rows = (len(ims) + cols - 1) // cols
sheet = Image.new("RGB", (W * cols, H * rows), "white")
for i, (l, im) in enumerate(ims):
    sheet.paste(im, ((i % cols) * W, (i // cols) * H)); ImageDraw.Draw(sheet).text(((i % cols) * W + 8, (i // cols) * H + 20), l, fill=(200, 0, 0))
sheet.save(f"{out}/sheet.png"); print(f"{out}/sheet.png", [l for l, _ in res])
