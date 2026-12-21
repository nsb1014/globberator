# General building tools plan

Status: proposal. Nothing here is implemented yet.

Creatures should be built from general tools, guided by research, not limited to
a library of finished parts. This plan lists the tools a goose wing
needed and uses that wing as the worked example. It complements the
[fast edit loop](fast-edit-loop.md).

## Why tools before parts

The goose was built twice at `cabed18`, the second time with a scratch script
and no engine changes.

| Piece | What happened |
| --- | --- |
| Stock `wing_feathered` | Flew well. It folded badly, and none of the pose settings tried fixed it. |
| Stock `leg_bird` | Wrong proportions for a goose. Replaced by a custom joint chain. |
| Custom arm chain and stiff feathers | Folded and flew with the same setup. |
| Built-in walk and flight motion | Worked on the custom legs and wings. |

Finished shapes got in the way. Shared behavior helped. So:

- **Put engine work into general tools and shared motion.** A feature request
  should first ask which general ability is missing.
- **Add no new parts to the engine library.** Share worked examples as ordinary
  recipes.
- **Keep reusable parts in the project that needs them.** A game's shared horn,
  hoof or wing belongs with that game. See [local parts](#local-parts).
- **Treat existing parts as first-draft material.** See the next section.

## What happens to the part library

At `cabed18` the library holds 328 parts in 41 MB. The Beagle, moth and ray
recipes use one of them between them, the Beagle's `paw_digitigrade`.

**Recommended: first drafts only now, then remove in stages.**

1. **State the rule.** A library part may block out a first version. Before
   delivery it must be reshaped to the brief or replaced. Update `AGENTS.md`,
   which currently says to use a stock part when it fits.
2. **Make parts editable.** Most of a part's shape is stored as fixed geometry
   behind a few sliders, so "modify it" is often impossible. Add an `unpack`
   command that turns a placed part into ordinary shapes, joints and settings in
   the recipe. Once unpacked, nothing links back to the library.
3. **Show leftovers.** Have `check` list library parts that were never unpacked, as
   information, not a failure.
4. **Remove what is left.** Delete parts that cannot be unpacked or that no recipe
   needs. Keep the shared walk, flight and other motion.

Removing everything at once is simpler to explain but riskier. Engine source names
34 part IDs, and 23 of 41 Rust test files name at least one. Some of that is
behavior worth keeping, such as separate stiff feathers and the flight wing pose,
which both depend on the `wing_feathered` ID. Move such behavior to recipe settings
before deleting its part.

Removal makes the project smaller and simpler. Whether it makes previews faster is
unmeasured. The [fast edit loop](fast-edit-loop.md) targets speed directly.

## Local parts

Local parts suit a set of similar models, or one game whose creatures share a
trait. They stay in the project's `.globberator/` folder and never enter the engine
library.

[Project presets](../rust/docs/presets.md) already cover most of this at `cabed18`.
They can save a limb, part, clip or joint assembly from a finished recipe. An
assembly can also have named settings with tested ranges.

- **Make one from a finished model**, when a second model needs the same thing.
  Do not design it in advance.
- **Expose what varies.** Name the few settings that change between models, such as
  horn length, and test their ranges.
- **Record the shared trait.** Note what must stay the same and which game it is for.
- **Keep it editable.** A model may reshape its copy freely.

Missing today: applying a preset makes a plain copy, so improving a shared horn does
not reach the creatures already using it. Record the preset and version in each
recipe, list the models that are behind, and offer the update as a previewed edit.
Never overwrite a model's own changes silently.

## Research comes first

The first goose wing skipped this step and spent many edits adjusting a wing that
could not fold. Reading how animators build wings changed the construction, and
the first version built that way already folded into the right shape.

[From observations to an animated asset](../rust/docs/research.md) covers how a
creature looks and moves. Add a question before it: **how do people build this?**

1. Name the hard part, such as "a wing that folds flat and still flies".
2. Find how the real thing works and how animators or modelers build it. Prefer
   original sources, and record which pages were read and which were only seen
   in search results.
3. Write down the few rules that matter, such as "feathers stay stiff".
4. Turn each rule into a test before building.
5. If a recipe cannot express a rule, log the missing ability. Do not hide it
   with pose adjustments.

Save this as a short note with the run, so the next creature can reuse the
findings and check them. When sources disagree, record the choice and why.

## Tools to add

At `cabed18` the engine already has custom joints with mirroring and repeats, skin
membranes, and flight motion for custom limbs (`motion.locomotion`). These are
missing or closed to recipes:

| Tool | What it does | Also useful for |
| --- | --- | --- |
| **Stiff thin pieces** | A recipe adds thin shapes that stay separate from the clay and follow one bone each. Library parts can do this internally today. | Scales, plates, spines, beetle wing cases |
| **Rows** | Place many pieces along a bone or across the body surface, blending size and angle between the first and last. | Feathers, scales, spines, suckers |
| **Drivers** | One named 0–1 value moves many joints, each with its own range and delay. Clips animate the value. | Wings, fans, crests, frills, jaws, claws |
| **Named poses** | Aim limbs at a target pose against the body without changing bone lengths. A driver blends to it. | Folded wings, tucked legs, curled tails |
| **Layer order** | Keep overlapping pieces in a set order with a small gap. | Feathers, scales, armor |

A pose must hold for any limb. Today a custom stowed pose is used by the
automatic fold only for skin wings.

## Worked example: a folding bird wing

This recipe-level design uses the tools above and no bird-specific engine code.

- **Arm:** upper arm, forearm and hand. Closed, they form a flat Z against the
  body: elbow back, wrist forward, hand back.
- **Feathers:** 10 on the hand, 14 on the forearm and 5 near the elbow, each stiff
  with its own bone. Two or three rows of short covering feathers share those
  bones.
- **Shoulder:** a few rows of feathers fixed to the body hide the joint.
- **Fold:** one value per wing. The shoulder leads, then the elbow, then the
  wrist. Each feather's angle follows its joint in proportion.
- **Order:** outermost hand feather at the bottom, innermost forearm feather on
  top, both open and closed.
- **Flight:** the same value closes the wing slightly on the upstroke.

| Closed left wing | Stock part with a pose workaround | Prototype |
| --- | ---: | ---: |
| Worst feather bending, share of its length | 31% | 0% |
| Upper arm and forearm length kept | 40%, 30% | 100%, 100% |
| Deepest feather inside the body | 145 mm | under 1 mm |
| Nearby feather pairs that cut through each other | 31% | 23% |

The workaround itself shortened the arm bones. Wings 30% longer and 28% shorter
also folded with the same code, on the same goose body.

Skin wings, beetle wing cases and other animals should reuse the drivers and
named poses with their own coverings.

## Order and proof

Start after the construction stack merges. The first-draft rule can go into
`AGENTS.md` at any time. Build only what each step needs.

| Step | Done when |
| --- | --- |
| 1. Research note | A new creature's run records its sources, rules and tests before the first build. |
| 2. Stiff thin pieces and rows | A recipe with no library wing matches the prototype's open wing, and the same tools make a row of back plates. |
| 3. Drivers and named poses | The goose folds and flies from one value per wing, with bone lengths unchanged. A non-wing feature, such as a crest, uses the same driver. |
| 4. Layer order | Neighboring feathers do not cut through each other in open, half-closed and closed poses. |
| 5. Retire the library | The showcases build without library parts, and no engine behavior depends on a part ID. |
| 6. Local parts | Two creatures in one project share a horn with different lengths. An improved horn is offered to both, and a hand-edited copy keeps its changes. |
| 7. Other animals | A songbird, a griffin and a bat fold using recipe changes only. |

Step 7 is the main test. If any of them needs engine code named after an animal,
the tools are not general enough.

## Limits

- The evidence is one goose. The prototype was written in Python on the exported
  file, so it has not passed the engine's `check`.
- It used 93 bones, up from 35, and about 67,000 triangles with no lighter detail
  levels. Rows need a way to group or drop small pieces at a distance.
- Feathers still cut through each other, as the table shows.
- A detailed body coat is out of scope.
- Several source pages were blocked during research and were read only as search
  summaries. Recheck these before setting exact feather angles.

## Sources

- [Feather angles follow the wrist](https://www.science.org/doi/10.1126/scirobotics.aay1246) (search summary)
- [Feather stacking order, David Sibley](https://www.birdwatchingdaily.com/guides/david-sibleys-id-toolkit/wing-basics-by-david-sibley/) (search summary)
- [One bone per flight feather, Blender Artists](https://blenderartists.org/t/rigging-a-bird-wing-part-1/418016) (search summary)
- [Fold control and feather rows, Mansur-Rig](https://docs.mansur-rig.com/wing_settings/) (search summary)
- A project brief on wing folding, supplied by the project owner. It covered the
  Z-fold, a single fold value, fan spacing, layer gaps and timing.
