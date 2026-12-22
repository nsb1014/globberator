# Try an edit

`try` draws an edit in seconds and runs no checks. Use it while
you shape or animate, then [`keep`](keep.md) the versions worth checking.

```sh
pf rust try RECIPE.json OPS.json --views side,head      # draw an edit
pf rust try RECIPE.json OPS.json --compare              # with the version before it above
pf rust try RECIPE.json OPS.json --clip trot            # frames of one clip
pf rust try NEW.json --against OLD.json --views part:ear # any two recipes
pf rust try RECIPE.json --watch --clip trot             # redraw on every save
```

- **One version by default.** Add `--compare` when the change is hard to judge
  alone. It costs a second build and drawing.
- **Same camera.** Compared rows share one camera per view and the same fractions
  of the clip. Whole-body views are framed to fit both versions. A note says when
  the clip's length changed.
- **Last pose.** Frames of a one-shot action run from its first pose to its last.
  A loop ends where it starts, so its last frame is left out.
- **Coarse clay first.** Clay is drawn at twice the recipe's voxel size and the
  sheet says so. Coarse clay loses toes and other small forms. Use `--fine`, or
  `--voxel V`, for close work.
- **`changedPixels`** is the share of each compared view that differs. Zero means the edit
  is not visible there.
- **Numbered saves.** Each try keeps its `recipe.json`, `sheet.png` and `try.json`
  in `tries/0001`, `0002` and so on beside the recipe, or in `--out DIR`. The source recipe
  is never changed. To branch, pass a saved `recipe.json` to the next `try`.

## A whole clip in one picture

`--paths` draws the clip as one picture per view, with the path each point takes:

```sh
pf rust try RECIPE.json --clip trot --paths leg,head --views side,front
pf rust try RECIPE.json OPS.json --clip trot --paths leg --compare
```

- **Points.** Name up to six limbs, parts or bones. A name covers both sides of a pair. A limb is
  followed at its ground contact, anything else at its far end. The points ride on a bone. They
  are not samples of the skin.
- **Turns.** A bone that twists about its own length hardly moves its far end. Add `:top`, `:side`
  or `:front` to follow a marker held off that point instead, for example `neck3:top`. Pick a
  direction across the bone.
- **Against the body.** `--hold-still chest` draws everything as seen from that bone, so
  a jerk in the neck is not hidden by the body's own motion.
- **Poses.** The first pose is solid and the later ones are ghosts. The large dots are the same
  poses, numbered in order. `--frames` sets how many, 6 by default.
- **Speed.** Small dots are 1/30 s apart, so wide gaps are fast and crowded dots are slow.
- **An edit.** With `--compare`, the path from before is also drawn in white under the new one.
  `changedPixels` compares the creature without the paths.
- **Numbers.** `paths` in the result gives each point's range in x, y and z, the length of its path,
  and when it is fastest. `pathsBefore` gives the same for the earlier version.

The creature is drawn as the clip plays, in place. In a walk, a planted foot leaves a flat line
that runs backward with evenly spaced dots.

## Compare timing

Compared versions show the same fractions of a clip, so an edit that only makes it slower looks almost
unchanged. Add `--clock` to compare them at the same seconds instead:

```sh
pf rust try RECIPE.json OPS.json --clip strike --compare --clock
```

A shorter action waits in its last pose, and a shorter loop comes round again. It works with or
without `--paths`. `clipSeconds` in the result gives both lengths.

## Watch

`--watch` stays open and prints one line of JSON per drawing. With `--compare`,
each save is drawn under the one before it. About a second after you stop saving,
the coarse sheet is replaced with normal clay.

An edit under `motion` reuses the creature that is already built. Any other
change rebuilds it. A save that is not valid JSON, or cannot be built, prints an
`error` line and waits for the next save. Stop it with Ctrl-C. It is not offered
over MCP.

Times on the Beagle, on a 4-core Linux container:

| Edit | Edited version only | With `--compare` |
| --- | ---: | ---: |
| Shape edit, coarse, two views | 1.1 s | 1.9 s |
| Motion edit, coarse, 4 frames, two views | 1.4 s | 1.7 s |
| Motion edit in `--watch`, normal clay | | 0.23 s |

The first two rows start a new process per edit. An MCP call also rebuilds
the creature each time. These two ran while other work shared the machine. Only
`--watch` keeps the creature in memory.

## What it skips

No gates, flags, joint-range sweep, textures or detail levels run, and `try`
draws the recipe, not the exported GLB. A good-looking try has not passed anything.
