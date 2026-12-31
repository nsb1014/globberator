# Try an edit

`try` draws recipe/edit, no checks or source changes; [`keep`](keep.md) saves a version.

```sh
globberator try RECIPE.json OPS.json --views side,head
globberator try RECIPE.json OPS.json --compare
globberator try RECIPE.json OPS.json --clip trot
globberator try NEW.json --against OLD.json --views part:ear
globberator try RECIPE.json --watch --clip trot
```

- Default one version; `--compare` costs second build/draw.
- Compared rows share view camera and clip fractions; side/front/three-quarter/top/rear/low-side strips fit all displayed poses incl translated body, caption room. Close-ups retain tight rest framing; note on changed clip length. Views: `side,front,three_quarter,top,rear,head,paw,paw_side,low_side`, `part:UID`, `joint:BONE`.
- Strip default 4 frames (6 with paths), `--frames N`. One-shot first-to-last; loop duplicate end omitted.
- Try/render each still or whole sheet ≤50,331,648 pixels incl header; single 8000x6000 fits. Reduce `--size`/views/frames if needed. Video limit per frame, not duration.
- Coarse clay 2× recipe voxel (labeled), can lose toes/small forms. If independent surface empty, default coarse try retries once at normal size. `normalRetry` names surface/coarse base/finest voxel; both comparison versions same size; watch skips redundant normal redraw. Explicit voxel/fine/build never retry. Normal miss error names sampled size; refine clay.detail/smaller voxel or fix shapes. `--fine`/`--voxel V` for close work.
- `changedPixels`: differing share per compared view (zero = not visible there).
- Numbered `tries/0001`, etc beside recipe or `--out DIR`: `recipe.json`, `sheet.png`, `try.json`; branch from saved recipe.

## A whole clip in one picture

```sh
globberator try RECIPE.json --clip trot --paths leg,head --views side,front
globberator try RECIPE.json OPS.json --clip trot --paths leg --compare
```

`--paths` one picture/view. ≤6 limbs/parts/bones (unsuffixed paired both); limb ground contact, other far end, bone-carried not skin. Twist marker offset `:top`/`:side`/`:front` e.g. `neck3:top` (across bone). `--hold-still chest`: bone-relative to remove body motion. Solid first pose, then ghosts + numbered large pose dots; 6 default `--frames`. Small dots 1/30 s apart, wider faster. Compare old path white under new, changedPixels excludes paths. `paths`/`pathsBefore`: point xyz range, path length, fastest time. In-place playback: planted walk foot flat backward line, evenly spaced dots.

## Compare timing

```sh
globberator try RECIPE.json OPS.json --clip strike --compare --clock
```

Default same clip fractions may hide slowed edit; `--clock` same seconds. Shorter action holds final pose, shorter loop repeats; with/without paths. `clipSeconds` both durations.

## Repeated calls from a source checkout

Call compiled executable directly ([start](start.md)); recipe edits need no Cargo/Python.

## Watch

`--watch`: one JSON line/drawing on saves, compare previous save, normal clay ~1s after last save. Motion-only edit reuses built creature, others rebuild. Invalid JSON/build emits error and waits. Ctrl-C stops; not available via MCP. Small creature 0.1–0.4s, fine clay/dense sculpt slower; watch holds creature in memory.

## What it skips

No gates/flags/ROM sweep, textures or LODs. Recipe drawing, not exported GLB; looking good ≠ checks passed.
