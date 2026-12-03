# Vesper ray

Build the manta-inspired disc and five-section pectoral fins from the fitted `recipe.json` and local sculpt in `pelagic.py`. `seed.json` and `blockout.json` record the earlier starting body and fitting operations. The local `swim.py` extends the rig and bakes one in-place 124-frame cruise cycle at 30 fps.

Use the [showcase prerequisites](../README.md).

```bash
set -eo pipefail
export OPENBLAS_NUM_THREADS=1
S="$PWD/examples/swim"
D="$(mktemp -d)"
R="$D/runtime"
pf() { blender -b -t 2 --python-exit-code 1 -P "$R/pf.py" -- "$@"; }
python3 "$S/prepare.py" "$R"
pf review "$S/recipe.json" --reference-view 0,90 --rear-join --out "$D/review"
```

Inspect the dorsal outline, lobe spacing, thin disc in profile and caudal insertion. Set `NOTE` to your observations, then run

```bash
pf review "$S/recipe.json" --out "$D/review" --accept "$NOTE"
blender -b -t 3 --python-exit-code 1 -P "$S/swim.py" -- "$R" "$D/review/review.json" "$D/export"
pf audit "$D/export/Vesper.glb" --expect-clip pelagic_cruise --expectations "$S/expectations.json" --frame-step .5 --out "$D/audit.json"
```

Open `$D/export/Vesper.blend` to edit. Import `Vesper.glb` in a fresh scene and play **pelagic_cruise**. The audit samples 249 poses including the matching endpoint and measures pectoral travel, bending and edge strain. It leaves same-shell self-intersection and continuous visual playback for further inspection.

Blender 4.3.2 clean-build GLB SHA-256: `dbf2f7e33d73decedc92dc49204e5396bca5b48ad1cdf63f4b76055022450221`, matching the approved export.

## Reference

Fong, Hoffmann and Pate's 2022 drone study supplies the dorsal proportions (Figure 1a) and traveling swim analogue (Video S1), under CC BY 4.0. The model span/body-length ratio is 2.25 against about 2.17 in the image. Repeated maxima in projected span support a roughly four-second stroke. Thickness, underside geometry and twist are estimates. The original figure and film remain at their source. [Study and supplementary material](https://doi.org/10.3390/drones6050111) · [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)
