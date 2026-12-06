# Creature animation library

Browse the [offline catalog](index.html) by body plan, gameplay category, or action.
Each card opens an eight-frame pose sheet with normalized phase labels, timing,
and motion notes. The [machine manifest](manifest.json)
contains the same entries, so a planner can select a stable ID such as
`hoofed_quadruped.gallop`.

Read when adding or binding a library study. To select studies for a creature, see [animation](../docs/animation.md#animation-library). The [coverage checklist](CHECKLIST.md) tracks gaps.

Targeted transition decks: [ground](decks/ground_transitions.json), [air](decks/air_transitions.json), [water](decks/water_transitions.json).

Bake report values: `review` or `unavailable` findings hold the GLB until rerun with `--accept-review`; `not_applicable` means the check doesn't apply (for example, stance on a flight clip).

## Add a native binding

1. Implement the action in [animator.py](../globberator/animator.py). Return its
   clip name from `available_clips(rig)` for supported rigs and add any new
   implementation-level requirement to `MOTION_CAPABILITIES`. Test it on the
   intended anatomy and preview for contact drift and deformation.
2. Set the entry's `native_clip` in the appropriate file under `decks/` and
   regenerate the catalog with the command below. Test that a compatible rig
   lists it as `ready` and the selected-only GLB carries the clip.
3. Run `python3 tools/render_animation_library.py --check` and
   `blender -b -t 4 --python-exit-code 1 -P pf.py -- test --fast`.
   Add any new capability case to `test_library_motion` in
   [tests/suite.py](../tests/suite.py).

The runtime sets the exported clip timing. The schematic retains its own
duration, stylization, and pose labels.

## Original studies and regeneration

Deck JSON files define the entries, durations, and authored phase overrides.
[animation_studies.py](../globberator/animation_studies.py) defines the standard
phase labels and pose geometry. Every entry is an
original authored study. Its poses are generated from parametric body plans and
general motion principles such as footfall order, stroke phase, and body waves.
The library contains original drawings. Keep third-party media and source references out of the decks. The catalog loader rejects a deck
entry that carries a `source` field. Describe a motion in your own words in its
`notes` and express it through the pose generator instead.

Regenerate the catalog and all PNGs from the checkout root with Pillow installed.

```sh
python3 tools/render_animation_library.py
python3 tools/render_animation_library.py --check
```

The catalog runs locally in a browser. The renderer validates frame bounds and
variation, and the saved PNGs before writing the index and manifest.

The check regenerates into a temporary directory and compares the index, manifest,
and sheet bytes. Use the same Pillow and DejaVu Sans font versions when checking
reproducibility. See the [review record](REVIEW.md).
