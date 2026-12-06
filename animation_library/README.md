# Creature animation library

Browse the [offline catalog](index.html) by body plan, gameplay category, or action.
Each card opens an eight-frame pose sheet with normalized phase labels, timing,
and motion notes. The [machine manifest](manifest.json)
contains the same entries, so a planner can select a stable ID such as
`hoofed_quadruped.gallop`.

Use these sheets as references for poses, phase order and timing. `pf animations list FILE` shows which studies a rig can bake. The [coverage checklist](CHECKLIST.md) tracks gaps.

Targeted transition decks: [ground](decks/ground_transitions.json), [air](decks/air_transitions.json), [water](decks/water_transitions.json).

Bake report values: `review` or `unavailable` findings hold the GLB until rerun with `--accept-review`; `not_applicable` means the check doesn't apply (for example, stance on a flight clip).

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

The catalog runs locally in a browser. The renderer validates frame bounds and
variation, and the saved PNGs before writing the index and manifest.

The check regenerates into a temporary directory and compares the index, manifest,
and sheet bytes. Use the same Pillow and DejaVu Sans font versions when checking
reproducibility. See the [review record](REVIEW.md).
