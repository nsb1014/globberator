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
- **Remove the parts that exist.** See the next section.

## Remove the part library and showcases

Decision: remove both from the Rust engine, remove the whole Blender builder, and keep
the Blender round trip. The effort goes into a fast Rust suite for modeling and
animation.

### Rust engine

At `cabed18` the library holds 328 parts in 22 MB. The Beagle, moth and ray
recipes use one of them between them, the Beagle's `paw_digitigrade`. New recipes
already start from `blank`, and parts load from files on disk, so new work does not
depend on the library.

| Remove | Keep |
| --- | --- |
| Part shapes and cards | Shapes, joint chains, membranes and volumes written in the recipe |
| Generators that load library shapes | Walk, flight and other shared motion |
| Commands and tests that only serve the catalog | Project presets and local parts |
| The Beagle, moth and ray recipes and guides | Small test fixtures that prove engine behavior |

Do it in this order:

1. **Save the useful behavior.** Engine source names 34 part IDs. Turn anything
   general into a recipe setting first. Separate stiff feathers and the flight wing
   pose both depend on `wing_feathered` today.
2. **Replace test dependencies.** 23 of 41 Rust test files name a part, and others
   build the showcases. Rewrite tests of engine behavior with small fixtures. Delete
   tests that only check the catalog. Do not drop coverage of anything that stays.
3. **Delete the showcases, then the parts,** with their commands and docs.

### Blender side

The Blender builder has its own 328 part cards, about 14,800 lines of part code, part
thumbnails and references, and the `examples/land`, `flight` and `swim` assets. All of
these go.

| Keep | Goes with the parts |
| --- | --- |
| Open a GLB in Blender, edit it, export it and compare it (`glb`, `ship`) | Part search, describe, preview and thumbnails |
| Rust handoff and additive animation controls | Part code, cards, examples and the tools and tests that serve them |
| Viewing and auditing any GLB (`look`, `audit`) | Humanoid one-shot builds and the recipe editor, which assemble parts |

The kept tools do not load parts today, except `audit`, which loads them through
the builder's bake and deformation code. Separate that first. Prove the round trip before and after removal by
importing, exporting and comparing the same GLB.

The builder uses parts even for the body, so it has little left without them and is
removed too. Blender stays for finishing work. Old Blender recipes need an earlier
release to rebuild. Their exported GLBs and saved scenes still open.

`research/` (10 MB) and `animation_library/` (20 MB) are separate. Remove research that
only supports parts. The animation library matches the copy under
`rust/library/animations/` apart from its README and REVIEW notes, so keep the Rust copy.

### A few examples stay

Keep two or three short worked examples in `describe --examples`: a horn, a jointed
ear or tail, and later a folding wing. Each is a small recipe edit that shows how to
use a tool, and each runs as an engine test so it cannot go stale. They are not parts
to pick from.

### Order with the merged stack

Phases 1 to 9 are merged. Phase 9 tests and packages the library and showcases, and
promises that existing creature recipes keep building. Removal ends that promise for
recipes that use library parts, so release notes must say so.

Until removal lands, library parts are only for blocking out a first version, as
`AGENTS.md` now says.

Removal makes the project smaller and simpler. Whether it makes previews faster is
unmeasured. The [fast edit loop](fast-edit-loop.md) targets speed directly.

## Bring outside models in

| Task | Accepts a GLB |
| --- | --- |
| Rust render, video, motion audit, deformation report, reference compare | Yes |
| Open in Blender, edit, export and compare with the source | Yes, with one skinned mesh |
| Three.js playback compared with the engine | Yes, for testing |
| Use as a shape inside a recipe | No, to be added first |
| Full `check` | No, recipes only |
| Turn a GLB back into an editable recipe | No |

**Import.** Add `pf rust import FILE --out SHAPE` for GLB and OBJ files. The result
attaches like any other shape. It can fuse into the clay, or keep its own surface for
thin or hard-edged pieces. It can also bend along joints. Only geometry comes in. The
report lists the rig, clips and materials it leaves behind.

**Check a file.** Add `check --glb`. Run every test that needs only the file, and list
the ones skipped because there is no recipe. The motion audit already shows the value:
on the prototype goose it found a wingtip feather passing 13 cm through the ground
while folding, which visual review had missed.

Rebuilding a recipe from a GLB is a much harder problem and is out of scope.

## A detail material, later

Plain clay stays the default look. It is not what makes builds slow: on the goose at a
0.010 voxel, shaping and meshing the clay took 0.2 of 11 seconds. A check that bends
every joint to its limits took 7 seconds and runs even without animation. The fast
loop should skip it until `check`.

An optional detail material would let the engine finish a model without Blender. Much
of the plumbing exists: each game model already gets a UV layout and baked color,
bump (normal) and roughness textures. What is missing is something to put in them.

- **Regions** choose where a material applies, reusing the sculpt masks.
- **Patterns** give color, roughness and fine bumps from a few settings, such as
  scales, short fur, skin folds or feather barbs. They follow the surface direction.
- **Baking** writes them into the existing textures at the last step, so shape and
  motion edits stay fast.

Start with one pattern on one creature, and compare it with the same model finished in
Blender. True fur strands and hand-painted markings stay in Blender.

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

The construction stack is merged. Start with `try` and `try --watch` from the
[fast edit loop](fast-edit-loop.md) alongside step 2. Build only what each step
needs.

| Step | Done when |
| --- | --- |
| 1. Research note | A new creature's run records its sources, rules and tests before the first build. |
| 2. Remove the showcases and library | Both sides pass their remaining tests with neither present. No engine behavior depends on a part ID. The Blender round trip still matches its source. |
| 3. Import and `check --glb` | A horn from a GLB fuses, mirrors and bends in a recipe. An exported file and its recipe give the same results for every shared test. |
| 4. Stiff thin pieces and rows | A recipe matches the prototype's open wing, and the same tools make a row of back plates. |
| 5. Drivers and named poses | The goose folds and flies from one value per wing, with bone lengths unchanged. A non-wing feature, such as a crest, uses the same driver. |
| 6. Layer order | Neighboring feathers do not cut through each other in open, half-closed and closed poses. |
| 7. Local parts | Two creatures in one project share a horn with different lengths. An improved horn is offered to both, and a hand-edited copy keeps its changes. |
| 8. Other animals | A songbird, a griffin and a bat fold using recipe changes only. |
| 9. Detail material | One pattern is baked onto one creature with no slowdown to shape or motion edits. |

Step 8 is the main test. If any of them needs engine code named after an animal,
the tools are not general enough.

## Limits

- The evidence is one goose. The prototype was written in Python on the exported
  file, so it has not passed the engine's `check`.
- It used 93 bones, up from 35, and about 67,000 triangles with no lighter detail
  levels. Rows need a way to group or drop small pieces at a distance.
- Feathers still cut through each other, as the table shows.
- Its `fold` clip sends a wingtip feather through the ground. A named pose needs a
  ground check along the whole path, not only at each end.
- A detailed body coat is out of scope until the detail material step.
- Several source pages were blocked during research and were read only as search
  summaries. Recheck these before setting exact feather angles.

## Sources

- [Feather angles follow the wrist](https://www.science.org/doi/10.1126/scirobotics.aay1246) (search summary)
- [Feather stacking order, David Sibley](https://www.birdwatchingdaily.com/guides/david-sibleys-id-toolkit/wing-basics-by-david-sibley/) (search summary)
- [One bone per flight feather, Blender Artists](https://blenderartists.org/t/rigging-a-bird-wing-part-1/418016) (search summary)
- [Fold control and feather rows, Mansur-Rig](https://docs.mansur-rig.com/wing_settings/) (search summary)
- A project brief on wing folding, supplied by the project owner. It covered the
  Z-fold, a single fold value, fan spacing, layer gaps and timing.
