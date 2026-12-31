# Try an edit

`globberator try RECIPE.json OPS.json --views side,head --compare`. Recipe only, no source changes/checks. `globberator help try` options.

Default one version, compare costs second build/draw; compared camera + clip fractions shared, standard side/front/three-quarter/top/rear/low-side fit union poses incl translation + caption room; close-ups rest-tight; changed length noted. Views: side,front,three_quarter,top,rear,head,paw,paw_side,low_side,part:UID,joint:BONE. 4 frames default, paths6; one-shot first/last, loop seam omitted. Try/render still or sheet ≤50,331,648 pixels incl header; 8000×6000 fits, reduce size/views/frames; video per frame.

Coarse 2× recipe voxel labelled, small forms may vanish; empty independent surface default retry once normal (`normalRetry`: surface/coarse base/finest voxel); comparison same size, watch skips redundant normal redraw. Explicit --voxel/--fine/build no retry; normal miss error sampled size (clay.detail/smaller voxel/shapes). changedPixels per view difference, zero invisible. Numbered tries/0001 etc beside recipe or --out: recipe.json/sheet.png/try.json; branch from saved recipe.

## A whole clip in one picture

`globberator try RECIPE.json --clip trot --paths leg,head --views side,front`. One picture/view, ≤6 limbs/parts/bones incl paired both; limb contact/other far end, bone-carried not skin. Offset markers :top/:side/:front across twist axis; --hold-still chest bone-relative; solid first + ghosts/numbered pose dots, small dots 1/30s (wider faster); compare old white, changedPixels without paths. paths/pathsBefore XYZ range/length/fastest time. In-place planted foot flat backwards even dots.

## Compare timing

--clock with compare same seconds (default fractions); shorter action holds final, shorter loop repeats; with/without paths; clipSeconds lengths.

## Repeated calls from a source checkout

Compiled binary direct ([start](start.md)); no Cargo/Python per edit.

## Watch

JSON line/drawing per save, compare previous save, normal ~1s after stop. Motion only reuses built geometry, other rebuilds; invalid JSON/build error then waits. Ctrl-C, no MCP. Small 0.1–0.4s, fine/dense slower; retained creature in memory.

## What it skips

No gates/flags/ROM, textures, LODs; not exported GLB. [Keep](keep.md).
