# Demon cat: shared brief for the library vs generator comparison

Both builds get this file, `reference.png`, `ref_ratios.json` and nothing
else from each other. Do not read `work/demoncat/library/` or
`work/demoncat/generator/` unless that is your own folder.

## Subject

A fictional "demon cat": a kitten-proportioned big cat (snow-leopard or
jaguar kitten as the anatomical proxy) with two horns, very large flared
ears and a long, thick tail that has a ridge of spikes along its top.
Neutral clay only. Ignore the coat colour, spots and fur glow in the
reference; fur may read as soft, slightly bulky volume but nothing more.

## Reference

`reference.png` (736 x 920): three-quarter front view, slightly from above,
the animal crouched on a rock with both forelegs reaching forward, head
tilted down. Foreground paw and head are perspective-enlarged.

Missing and inferred, flag these in your run notes:

- No side, top or rear view. Trunk length, leg lengths and the hind legs
  are hidden or folded and are inferred from the kitten proxy.
- Horn roots are partly hidden by fur. The tail base is hidden.
- No mouth or teeth visible; no articulated jaw is required.

## Defining features, in priority order

1. Big kitten head: wide cheek ruff, large forward-facing eyes, short muzzle,
   small nose. Head is large relative to the body.
2. Two horns rising from the top of the skull just inside and in front of
   the ears. They sweep up and outward, then curve back inward near the tip
   (like a lyre / bull-horn shape seen from the front). Ridged, tapering,
   thick at the root.
3. Ears: very large, triangular, set low and flared out sideways almost
   horizontally, much bigger than a cat's.
4. Stocky forelegs with oversized, broad paws (visible toes).
5. Long, thick tail, at least as long as the trunk, with a single row of
   short backward-pointing spikes along its top on roughly the distal
   two-thirds.

## Measured ratios (estimated: three-quarter view, perspective)

From `ref_ratios.json`. Baseline = eye centre to eye centre.

| Span | Ratio to interocular |
| --- | --- |
| head width, cheek ruff to cheek ruff | 2.32 |
| crown (between horns) to chin | 2.50 |
| eye midpoint to nose tip (foreshortened, head tilted down) | 0.56 |
| ear tip to ear tip | 3.92 |
| ear length, base to tip (one ear) | 1.42 |
| horn length, base to tip | 1.60 to 1.77 |
| forepaw width (foreground paw, perspective-enlarged) | 1.24 |

Derived, also estimated: forepaw width is about 0.5 of head width,
ear length about 0.6 of head width, horn length about 0.7 to 0.75 of head
width, ear span about 1.7 of head width.

Inferred from the kitten proxy (design targets, not measured):
trunk length (shoulder to rump) about 2.2 head widths; standing withers
height about 1.3 head widths; tail length about 1.1 trunk lengths.

## Expected clips

Same list for both builds:

| Clip | Notes |
| --- | --- |
| `idle` | standing or crouched breathing, small head and tail motion |
| `walk` | four-beat walk |
| `run` | fast gait from the library, tail counterbalancing |
| `hop` + `landing` | pounce forward and land |
| `startle` | quick flinch and recovery |
| `scan` | look around |
| `feed` | authored with direct bone controls: head lowers to food on the ground in front of the forepaws, short eating motion (no jaw needed: head bobs/laps), returns to neutral. Forepaws stay planted. |

Library animation studies (`animations list` / `animations bake`) are
allowed in both builds.

## The one variable

- **Library build** (`work/demoncat/library/`): may use any of the 328 stock
  catalog parts (`pf rust search`, `describe --part`, `attach`) as well as
  generators.
- **Generator build** (`work/demoncat/generator/`): may use only the native
  generators listed in `allowed_generators.json` (the output of
  `pf rust describe --generators`): body `profile_body`/`spine_body`/...,
  limb generators, tip `paw_digitigrade`, parts `blob`, `prims`,
  `drop_ear`, `profile_head`. No other catalog part id may appear in the
  recipe. `search`/`describe --part` may not be used to pick parts.

Both may start from `pf rust new --template quadruped` (all of its pieces are
generators) or `blank`. Neither may change engine source, the library or
anything outside its own folder.
