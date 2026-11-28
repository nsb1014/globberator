# Creature animation library

Browse the [offline catalog](index.html) by body plan, gameplay category, or action.
Each card opens an eight-frame pose sheet with normalized phase labels, timing,
and motion notes. The [machine manifest](manifest.json)
contains the same entries, so a planner can select a stable ID such as
`hoofed_quadruped.gallop`.

The base decks cover 15 body plans with 22 entries each. Ground, air and water
decks cover travel, transitions, idles, feeding, game combat and reactions. See
the [coverage checklist](CHECKLIST.md) for the production and review criteria.

The targeted motion decks add one-shot studies with individually labeled poses.
The [ground deck](decks/ground_transitions.json) covers canter leads, gait changes,
hoof placement on starts and stops, and a planted turn. The [air deck](decks/air_transitions.json)
covers foot-assisted and running launches, a landing flare, and banking maneuvers.
The [water deck](decks/water_transitions.json) covers abrupt starts, braking,
coasting, and tight turns.

## Use a finished creature

The library runs after the normal creature build. List the motions that apply to
a completed Globberator rig, then select the entries that fit the scene.

```sh
python3 pf.py animations list completed-creature.blend
python3 pf.py animations bake completed-creature.blend \
  --entry hoofed_quadruped.walk \
  --out out/bull-motion
```

With the Blender CLI, substitute `blender -b --python-exit-code 1 -P pf.py --`
for `python3 pf.py`. A recipe JSON is also accepted. For a recipe bake,
provide its accepted review with `--review PATH` or put `review.json` beside it.

The listing includes the inferred body plans, entry IDs, and fit statuses. A
`ready` entry has a native clip that the rig supports. A `reference_only` entry
can guide authoring. An `incompatible` entry explains which rig requirement is
missing. For example, the hoofed gallop requires a runtime with a specialized
gallop gait. The bake writes a new animated GLB and a JSON report with the selected
IDs, verified clip names, root travel where available, and sampled contact and
deformation findings. Use those findings to decide whether to preview the
motion more closely or choose a different entry.

An entry's `native_clip` maps to the existing animator. Its sheet timing,
stylization controls, and motion notes describe the pose study.
The exporter uses the fitted native clip's timing. The report records that
duration and exposes checks that need review.

## Provenance and updating sheets

The deck JSON files under `decks/` are the source of truth. Every entry is an
original authored study. Its poses are generated from parametric body plans and
general motion principles such as footfall order, stroke phase, and body waves.
The library contains no third-party footage, frames, traced outlines, quotations,
or source links, so it needs no media license. The catalog loader rejects a deck
entry that carries a `source` field. Describe a motion in your own words in its
`notes` and express it through the pose generator instead.

Regenerate the catalog and all PNGs from the checkout root with Pillow installed.

```sh
python3 tools/render_animation_library.py
```

The catalog runs locally in a browser. The renderer validates frame bounds and
variation, and the saved PNGs before writing the index and manifest.
