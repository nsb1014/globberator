# General building tools plan

Status: steps 1 to 9 are done.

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

## The part library is gone

The Rust part library, the showcases, their research notes and the whole
Blender builder are removed. The Blender round trip and the motion studies stay.
What the library parts could do is now a setting on ordinary shapes and limbs:

| A library part had | Now |
| --- | --- |
| A seat on the skin | `orient` and `inset` on a `prims` part |
| A moving jaw, grip, fin or gill | `params.hinges`, driven by role |
| A clip response, such as an ear that flops | `params.cap` |
| Its own foot contacts | `tip.contactMode` with `params.contacts` |
| Wing joints, folds and flight poses | `limbs[].articulation` |
| A star, jelly or disc body | `radial_body`, with your own shapes |

A recipe that names a library part no longer builds. The error says what to use
instead. Build such a recipe with an earlier release, or replace the part.

`describe --examples` keeps a few small worked edits: a limb, a jointed sail, a
hump, a horn, an ear and a jaw. Each one builds as an engine test. The Beagle,
moth and ray recipes remain only as test fixtures.

## Bring outside models in

| Task | Accepts a GLB |
| --- | --- |
| Rust render, video, motion audit, deformation report, reference compare | Yes |
| Open in Blender, edit, export and compare with the source | Yes, with one skinned mesh |
| Three.js playback compared with the engine | Yes, for testing |
| Use as a shape inside a recipe | Yes, see [model import](../rust/docs/import.md) |
| `check` | Yes, every check that needs only the file, see [checking a GLB](../rust/docs/check-glb.md) |
| Turn a GLB back into an editable recipe | No |

**Import.** Add `pf rust import FILE --out SHAPE` for GLB and OBJ files. The result
attaches like any other shape. It can fuse into the clay, or keep its own surface for
thin or hard-edged pieces. It can also bend along joints. Only geometry comes in. The
report lists the rig, clips and materials it leaves behind.

**Check a file.** `pf rust check --glb FILE` runs every check that needs only the file, and
lists the ones it skipped because there is no recipe. On the prototype goose it fails the
`fold` clip, where a wingtip feather passes 13 cm through the ground. Visual review had
missed that.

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

**Improvements reach the copies**, see
[the guide](../rust/docs/presets.md#share-one-between-models). Each recipe records what its
preset gave it. `preset status` lists the models that are behind, and `preset update` shows
what it would take before it writes. A model's own changes always stay.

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
| **Stiff thin pieces** | A recipe adds thin shapes that stay separate from the clay and follow one bone each. | Scales, plates, spines, beetle wing cases |
| **Rows** | Place many pieces along a bone or across the body surface, blending size and angle between the first and last. | Feathers, scales, spines, suckers |
| **Drivers** | One named 0–1 value moves many joints, each with its own range and delay. Clips animate the value. | Wings, fans, crests, frills, jaws, claws |
| **Named poses** | Aim limbs at a target pose against the body without changing bone lengths. A driver blends to it. | Folded wings, tucked legs, curled tails |
| **Layer order** | Keep overlapping pieces in a set order with a small gap. | Feathers, scales, armor |

| **Holds** | A limb keeps a point on another bone, a moving object or a wall, between two times. | Climbing, perching, carrying, wrestling, eating from a hand |
| **Slides** | A part moves along a line on its host, between two limits, and stays seated. | Telescoping necks and limbs, tongues, blades in sheaths, sliding armor, machines |
| **Shape change** | A part swells or takes a second sculpted shape by a 0–1 value. | Throat pouches, puffing up, muscle bulge, breathing, faces |
| **Loose material** | A surface lags, sags and settles, without cutting into the body. | Dewlaps, jowls, bellies, manes, big ears |
| **Linked joints** | Bones that form a closed loop stay joined as one of them turns. | Some jaws and beaks, striking limbs, machines |

The last five came from reading the engine for what it could not express, not from the
goose. Judge a gap by how much it blocks and how poor the workaround is, not by how many
test animals happen to need it.

| Gap | Today |
| --- | --- |
| Holds | Built, see [holds](../rust/docs/motion-ops.md#holds). Before, `reach` aimed at one fixed point, and `plant` checked a contact without keeping it. |
| Slides | Built, see [slides](../rust/docs/rig-controls.md#slide-a-part-along-a-line). Before, a clip could move a bone, but nothing limited it. Straight lines only. |
| Glides | Built, see [glides](../rust/docs/glides.md). Before, a limb's root was fixed to one bone, so a shoulder blade or the root of a flipper couldn't follow the curve of the body under it. |
| Soft skin | Built, see [soft skin](../rust/docs/soft.md). Before, a flipper against a belly or a thigh against a flank cut into it. The dent is worked out for each place on the skin and each key, then a few keys' own dents are kept as shapes. A fixed grid of dents was tried first: it left a hollow round the limb and took many times more shapes. |
| Skin spoiled by a pose | Built, see [mending](../rust/docs/mend.md). Before, a far bend thinned and pinched its joint, and the only cure was a shape drawn by hand. The skin is relaxed in the pose towards its form at rest, from small bends up, since from the full bend alone it settles into folds. What it needs is taken back through the bones and written as places with a `follow` or a track, so that it can be edited. Holding the skin where its bones put it, a little, keeps a crease from opening into a notch. |
| Shape change | Built, see [shapes](../rust/docs/shapes.md). Before, exports wrote no morph targets. The skin moves in a straight line between two forms. |
| Loose material | Built, see [loose skin](../rust/docs/loose.md). Before, springs moved chains of bones only, in loops only, and passed through the body. An area moves as one lump, without folds. |
| Linked joints | Built, see [linked joints](../rust/docs/links.md). Before, there was no way to close a loop. Each bar turns about one axis or slides along one line. |

A pose must hold for any limb. Today a custom stowed pose is used by the
automatic fold only for skin wings.

Heads in shells and claws were first listed under slides. Research moved them: a
[cat's claw turns about its last joint](https://vanat.ahc.umn.edu/carnLabs/Lab04/Img4-19.html),
and [most turtles fold the neck into an S](https://en.wikipedia.org/wiki/Cryptodira). Hinges
and neck bends already cover the motion. A shelled animal joins step 13 to prove it.

**Thin pieces and rows** are built, see [the guide](../rust/docs/rows.md). As one
recipe, the prototype's 29 feathers a side land with their tips 20 mm from the
prototype's on average and 51 mm at most, on a wingspan of about 2.4 m. The same
tools make back plates, a coat of overlapping scales and rows of suckers. The scales
showed that pieces must follow the real slope of the body, which the wing had not.

**Layer order** is built, see
[the guide](../rust/docs/rows.md#keep-overlapping-pieces-in-order). None of the test
goose's feathers cut through each other by more than a quarter of a voxel, in any
clip or at any detail level. Scales on a bending back showed that lifting alone is not
enough: pieces that follow each other must open about their roots.

**Checks can be chosen** by name, and a result stands until something it looked at
changes, see [the guide](../rust/docs/check.md). On the test goose, a full check
went from 50 seconds to 37, and takes 7 when nothing has changed since the last one.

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
| 5. Holds | A limb keeps its grip within 1% of its length on a bar that moves and turns, for the whole clip and between keys, in the reimported file. The same setting holds a wall, a second limb and a carried object. A grip out of reach is reported, not stretched. |
| 6. Slides | A part goes to both limits on a reimported clip and stays seated at every detail level, on both sides of a bent body. A second part rides on it and slides from there. |
| 7. Drivers and named poses | The goose folds and flies from one value per wing, with bone lengths unchanged. A non-wing feature, such as a crest, uses the same driver. Both are measured for stretch and overlap across the whole range, not only at its ends. |
| 8. Shape change | A pouch fills and a face takes two expressions, from the same drivers. Both play the same after reimport and at every detail level. |
| 9. Layer order | Neighboring feathers do not cut through each other in open, half-closed and closed poses. |
| 10. Loose material | An ear, a dewlap and a belly settle after a stop, loop cleanly and never sink into the body by more than two voxels. |
| 11. Linked joints | A four-bar jaw opens through its full range with every bar's length unchanged and its pins together. |
| 12. Local parts | Two creatures in one project share a horn with different lengths. An improved horn is offered to both, and a hand-edited copy keeps its changes. |
| 13. Other animals | A songbird, a griffin and a bat fold using recipe changes only. A turtle pulls its head into its shell without cutting through it. |
| 13b. Separate objects | A hermit crab carries a shell, pulls into it, and walks out and leaves it. The shell never fuses with the body and is a mesh of its own in the file. |
| 14. Detail material | One pattern is baked onto one creature with no slowdown to shape or motion edits. |

**The four animals of step 13 are built**, each from a recipe with one driver, and pass
`check` with warnings. The songbird and griffin needed no engine change. The bat and
turtle turned up three general faults, now fixed: a sheet could not be declared to
fold, its grid cut the corners between anchors, and a carved shape took over the skin
of whatever was built in the hole. No engine code names an animal.

**The detail material of step 14 is built**, with scales, short fur and plain color. See
the [guide](../rust/docs/material.md). It has not been compared with the same model
finished in Blender.

Holds come first because they block the most and have the worst workaround. Drivers follow
slides so that one value can move both. Step 13 is the main test. If any of them needs engine code named after an animal,
the tools are not general enough.

## Limits

- The evidence is one goose. The prototype was written in Python on the exported
  file, so it has not passed the engine's `check`.
- It used 93 bones, up from 35, and about 67,000 triangles with no lighter detail
  levels. Rows need a way to group or drop small pieces at a distance.
- The prototype's feathers cut through each other, as the table shows. Layer order
  fixes that in a recipe.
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
