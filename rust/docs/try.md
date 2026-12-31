# Try an edit

`try` draws an edit in seconds and runs no checks. Use it while
you shape or animate, then [`keep`](keep.md) the versions worth saving.

```sh
globberator try RECIPE.json OPS.json --views side,head      # draw an edit
globberator try RECIPE.json OPS.json --compare              # with the version before it above
globberator try RECIPE.json OPS.json --clip trot            # frames of one clip
globberator try NEW.json --against OLD.json --views part:ear # any two recipes
globberator try RECIPE.json --watch --clip trot             # redraw on every save
```

- **One version by default.** Add `--compare` when the change is hard to judge
  alone. It costs a second build and drawing.
- **Same camera.** Compared rows share one camera per view and the same fractions
  of the clip. The side, front, three-quarter, top, rear and low-side clip strips
  fit all the displayed poses from both versions, even when the body travels far
  from its rest pose, with room for the tile caption. Close-ups keep their tighter rest framing. A note says when
  the clip's length changed. View names are `side,front,three_quarter,top,rear,head,paw,paw_side,low_side`,
  `part:UID` and `joint:BONE`.
- **Last pose.** Ordinary clip strips use four frames by default (six with
  `--paths`), or set `--frames N`. Frames of a one-shot action run from its first pose to its last.
  A loop ends where it starts, so its last frame is left out.
- For try and render, each still and complete contact sheet is limited to
  50,331,648 pixels, including its header. If a sheet is too large, reduce
  --size, --views or --frames; a single 8000x6000 still fits.
  Video uses the picture limit per frame, not a fixed duration limit.
- **Coarse clay first.** Clay is drawn at twice the recipe's voxel size and the
  sheet says so. Coarse clay loses toes and other small forms. If an entire
  independent clay surface has no triangles, ordinary coarse try draws once
  at normal size instead; `normalRetry` in the result names that surface and
  the coarse base and finest sampled voxel sizes. Both versions of a comparison
  stay at the same size, and watch does not redraw an already normal-size sheet.
  An explicit `--voxel V`, `--fine`, or build does not retry. If normal clay also
  misses the surface, the error says what size was sampled: make that piece
  finer with clay.detail or a smaller voxel, or check its shapes. Use `--fine`
  or `--voxel V` for close work.
- **`changedPixels`** is the share of each compared view that differs. Zero means the edit
  is not visible there.
- **Numbered saves.** Each try keeps its `recipe.json`, `sheet.png` and `try.json`
  in `tries/0001`, `0002` and so on beside the recipe, or in `--out DIR`. The source recipe
  is never changed. To branch, pass a saved `recipe.json` to the next `try`.

## A whole clip in one picture

`--paths` draws the clip as one picture per view, with the path each point takes:

```sh
globberator try RECIPE.json --clip trot --paths leg,head --views side,front
globberator try RECIPE.json OPS.json --clip trot --paths leg --compare
```

- **Points.** Name up to six limbs, parts or bones. A name covers both sides of a pair. A limb is
  followed at its ground contact, anything else at its far end. The points ride on a bone. They
  are not samples of the skin.
- **Turns.** A bone that twists about its own length hardly moves its far end. Add `:top`, `:side`
  or `:front` to follow a marker held off that point instead, for example `neck3:top`. Pick a
  direction across the bone.
- **Against the body.** `--hold-still chest` draws everything as seen from that bone, so
  a jerk in the neck is not hidden by the body's own motion. For a clip with finite scene
  references, omit `--hold-still`: its paths use the shared world frame.
- **Poses.** The first pose is solid and the later ones are ghosts. The large dots are the same
  poses, numbered in order. `--frames` sets how many, 6 by default.
- **Speed.** Small dots are 1/30 s apart, so wide gaps are fast and crowded dots are slow.
- **An edit.** With `--compare`, the path from before is also drawn in white under the new one.
  `changedPixels` compares the creature without the paths.
- **Numbers.** `paths` in the result gives each point's range in x, y and z, the length of its path,
  and when it is fastest. `pathsBefore` gives the same for the earlier version.

Paths include the clip's explicit `rootMotion`. A firmly planted point should stay in one
place in the world; inspect ground-contact drift with `motion audit`.

## Compare timing

Compared versions show the same fractions of a clip, so an edit that only makes it slower looks almost
unchanged. Add `--clock` to compare them at the same seconds instead:

```sh
globberator try RECIPE.json OPS.json --clip strike --compare --clock
```

A shorter action waits in its last pose, and a shorter loop comes round again. It works with or
without `--paths`. `clipSeconds` in the result gives both lengths.

## Repeated calls from a source checkout

Use the compiled executable directly as in [start](start.md). Recipe edits
need no Cargo or Python process.

## Watch

`--watch` stays open and prints one line of JSON per drawing. With `--compare`,
each save is drawn under the one before it. About a second after you stop saving,
the coarse sheet is replaced with normal clay.

An edit under `motion` reuses the creature that is already built. Any other
change rebuilds it. A save that is not valid JSON, or cannot be built, prints an
`error` line and waits for the next save. Stop it with Ctrl-C. It is not offered
over MCP.

A small creature draws in 0.1 to 0.4 seconds. Fine clay and dense sculpting take longer. `--watch` keeps
the creature in memory, so a motion edit redraws without building it again.

## What it skips

No gates, flags, joint-range sweep, textures or detail levels run, and `try`
draws the recipe, not the exported GLB. A good-looking try has not passed anything.
