# Custom motion

Read before authoring or revising any action that is not a native clip or a `ready` library study.

## Source references

Collect references for every custom action before you author it. Use them to set joint direction, range, contact order and timing, at rest, under load and during recovery.

Search in this order. Stop once the sources cover every phase of the action.

1. Footage, animation or pose sheets the user supplied, and local files in `work/references/`.
2. Footage of the target species doing the action.
3. For invented or unfilmed anatomy, an analogue animal with the same joint layout and load path. Record which mechanics carry over and which you inferred.
4. Library studies: run `pf animations list RIG`. A `reference_only` study gives poses. A `ready` study also has a playable binding. Use a study only when its anatomy and mechanics match. An action name match alone is not enough.

Extract what the source supports:

- phase order: contact, load, release, swing and recovery
- contact order and stance fraction for each support
- bend direction and approximate range at each major joint
- timing, only from a source with a known frame rate. Display rates and stills do not establish timing.
- body height and root path, including travel direction and the ground convention

If footage is unreachable or the search finds nothing, record what you tried. Then continue with library studies, stills and stated assumptions. Mark timing as unverified.

Save one note per action with the build (`work/src/motion/ACTION.md` in a workspace):

```markdown
# ACTION
Sources: URL or path · library ID · time range · view · fps if known
Phases: one line per visible phase, with its frame or time range
Expectations: contact order, stance fraction, joint directions and ranges, root travel, loop or one-shot
Inferred: what no source showed
Unknowns: what remains unverified
```

[`examples/land/motion/reference-notes.md`](../examples/land/motion/reference-notes.md) is a complete worked example.

Licensing: you may watch and measure any source you are allowed to view. Commit only your own measurements and descriptions. Never commit third-party frames, traced outlines or quoted text.

## Author, express expectations and evaluate

These steps currently live in other docs. They move here in a later phase of the cleanup:

- Private runtime for new sculpts or drivers: [recipes-and-parts](recipes-and-parts.md#build-local-parts-and-motion).
- Expectations and rig-check JSON: [asset-checkpoints](asset-checkpoints.md#build-local-inputs).
- Authoring scripts: [`examples/flight/animate.py`](../examples/flight/animate.py), [`examples/swim/swim.py`](../examples/swim/swim.py), [`examples/land/motion/`](../examples/land/motion/).
