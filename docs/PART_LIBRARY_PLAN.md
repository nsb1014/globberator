# Part library cleanup plan

Status: proposed, nothing in this plan has been done yet.

## Why

The parts should be general building blocks. An agent adapts them to its asset through recipe settings and never edits them. Two problems get in the way of that today:

1. **Many parts don't reflect their core intent.** The humanoid shows it most clearly:
   - `leg_plantigrade`'s thigh radius is 20% of the leg's length, about twice a human thigh's. The thighs flare out of the pelvis and the legs touch at the knees.
   - `arm_grasping` looks acceptable from the side but not from the front. The elbow bends sideways, so the forearms splay out almost level with the shoulders, with the hands flat and palm down. The upper arm sits on the trunk as a lump instead of hanging from a shoulder.
   - The hand span is 29% of the upper arm. A human hand is closer to 55–60%.
   - Other limb families were tuned by eye one at a time, so their proportions don't come from one shared standard.
2. **Hands and feet are tied to specific limbs.**
   - Six limb parts build their own end effector: `leg_plantigrade` (`bare_foot`), `leg_digitigrade` (`paw`, `dewclaw`), `arm_grasping` (`fingers`), `leg_sprawling` (`digits`), and `pincer_limb` (its claw, `claw_bulk`).
   - The builder switches these off when a tip is mounted.
   - The 34 tip parts attach through four orientation modes (`native`, `surface`, `plantar`, `palm_in`). Each one assumes something different about the limb end, so a foot or hand only looks right on the limbs it was made with.
   - The builder and animator also special-case parts by ID: `foot_webbed_long` paddles by ID, `pincer_limb` mirrors by ID, and the `palm_in` wrist radius is a workaround.

## Goals

- Every part matches its core intent. Its proportions are written down as ratios, it has a natural rest pose that reads correctly from the front, side and top, and every control keeps it plausible across its range.
- Limbs end at a standard wrist or ankle socket. Any hand, foot, claw or other tip mounts on any limb end of a compatible kind, at the right size and orientation, with no code that names a part.
- The library is smaller and cleaner. Near-duplicates become controls on one part, and the categories are consistent. Old part IDs keep working through aliases.
- Tests enforce all of this, so it can't drift back.

## Phase A: audit every part against its intent

1. **Spec card per part.** This is an authored section of the part file that says what the part must be:
   - its core intent in one sentence
   - reference proportions as ratios (span lengths as fractions of the limb, radii as fractions of length, tip size as a fraction of the limb end), taken from the measured spec in `part_library.json` and general anatomical proportions
   - its rest pose from the front, side and top
   - what must stay true across each control's range

   Spec cards contain only our own written ratios and descriptions, never third-party images or traced outlines.
2. **Audit tool.** `tools/audit_parts.py` would:
   - render each part alone and on a generic host (front, side, top)
   - measure its built proportions against the spec card
   - flag deviations

   It extends `tools/sweep_controls.py` and `tools/pose_limbs.py`.
3. **Review.** A fresh reviewer per category gets the spec card and the renders, and returns per-part findings: part, view, evidence, severity. Each finding is checked against the spec before anything is edited.
4. **Triage list.** Each part ends up marked keep, fix, merge into another part, or remove, with the reason. Order: limb families (15), tips (34), then the surface and core parts by category, starting with locomotion and manipulation.

The output is a triage table committed to `research/part_records.json`, plus a short summary to agree on with you before Phase C starts.

## Phase B: separate end effectors from limbs

1. **Limb end socket.** Every limb part ends at a socket the builder publishes in the rig:
   - its position at the last joint
   - its frame: the axis along the last span, plus the sole/palm normal and up direction, which come from the limb's rest pose and the mount side
   - the limb's radius there
   - its kind (`foot`, `hand`, or `any`)

   The wrist or ankle joint belongs to the limb and goes in its `motion` data.
2. **One tip frame convention.** Every tip is authored in the same local frame:
   - the origin at the socket
   - +Z along the limb
   - −Y as the sole or palm normal

   The builder aligns that frame to the socket, mirroring for the other side. The four orientation modes and the `palm_in` wrist workaround go away.
3. **Tips fit any limb.**
   - A tip scales to the socket radius by default. Its `size` control stays a relative adjustment.
   - Its root blends into the limb end without a cuff or gap.
   - A tip declares the socket kinds it accepts.
   - Its own hinges (toes, fingers, claws) carry their `motion` roles, as today.
4. **Remove built-in effectors.**
   - Remove `bare_foot`, `paw`, `dewclaw`, `fingers`, `digits` and the claw from those limb parts, so each limb ends at its socket.
   - Add tips where none exist yet: a plantigrade human foot, a digitigrade paw with an optional dewclaw, and a sprawling reptile foot. `hand_basic` covers the hand and `hand_pincer` the claw.
   - Each limb names a default tip (`default_tip` in its file), which the builder mounts when the recipe gives none, so recipes still get a foot or hand without asking.
5. **Old recipes.** Recipe normalization maps the removed controls to the new default tips, with a warning that names the change. Old part IDs resolve through an alias table.
6. **Remove ID special cases.** Paddling, pincer mirroring and the wrist radius come from part data (`motion`, `symmetry`, socket radius) instead of part IDs.

## Phase C: rebuild the limbs, humanoid first

`arm_grasping` and `leg_plantigrade` come first, because the humanoid shows the most problems. Each limb follows the same steps:

1. Proportions come from its spec card: span ratios, radii tapering from root to socket, and a root that sits where the joint really is. For the arm that means the side of the upper trunk, not buried in it. For the leg it means the hip socket below and to the side of the pelvis.
2. The rest pose reads correctly from the front, side and top.
   - **Arms** hang at the sides with a slight forward elbow bend, the elbow bending forward (not sideways), and the palms facing the thighs.
   - **Legs** stand nearly straight with the knees apart, under the hips.
3. Re-author its `motion` data for the new rest pose (rest bends, ranges, states), with `tools/pose_limbs.py` renders at each range end.
4. Render on a generic host from the front, side, three-quarter and top. Have a fresh reviewer check the renders against the spec card, then run the full suite and the clip tests.

Then the other limb families in turn, by how often agents use them: digitigrade, bird, sprawling, arthropod, wings, tails, then the rest. Each limb has its part file, thumbnail and record updated in the same change.

The test rigs in `tests/rigs.py` stay generic hosts. They are not tuned to make any part look right.

## Phase D: consolidate the library

1. **Merge near-duplicates** found in Phase A (from `closest`/`differs` and the reviews) into one part with a control, keeping the old IDs as aliases. Examples to check: the webbed and swimming feet, the hoof variants, and the dorsal spine and finlet rows.
2. **Remove** parts that can't meet a clear intent, with aliases to their nearest replacement.
3. **Fix categories.** There are 13 categories today; several hold only one to five parts (`detail`, `horn`, `tail`, `hand`, `foot`, `mouth`, `wing`, `head`). Fold them into the function categories so search filters behave consistently.
4. Regenerate part files, thumbnails, `part_comparisons.json` and the records.

## Phase E: tests and standards

- **Proportions:** every part's built proportions fall within its spec card's tolerances at default controls.
- **Pose:** every limb's rest pose passes front-view checks: elbows and knees bend in their authored direction, limbs don't cross the midline, and the root sits at the body surface.
- **Combination matrix:** every tip on every limb end of a kind it accepts builds without gaps, cuffs or self-intersection, and its sole or palm faces the right way. Every combination then runs every clip with feet planted and nothing below the ground. This joins the fuzz testing planned for the animation work.
- **Code:** no builder or animator code names a part ID.
- **Docs:** update the part design standard in `research/README.md`, the agent instructions in `AGENTS.md` (limbs end at sockets; pick a tip for each), and `docs/recipes-and-parts.md`.

## Order and checkpoints

1. Phase A audit and triage, then a review with you.
2. Phase B sockets and tips, together with Phase C for `arm_grasping` and `leg_plantigrade`, so the humanoid is fixed end to end. PR.
3. Phase C for the remaining limbs, in batches by family. One PR per batch.
4. Phase D consolidation. PR.
5. Phase E tests land alongside each phase. The two remaining animation steps (combination fuzz testing, then recipe-level motion settings) follow once the limbs are stable.

## Questions to settle before Phase C

- **Proportion style.** Should humanoid limbs default to realistic adult proportions, with stylized looks (the one-shot path's chibi and similar) reached through controls? Or should the default sit between the two?
- **Limbs with no tip.** Should a limb with no tip get its default tip automatically (proposed), or end in a plain rounded stump?
- **Pincer claw.** Should `pincer_limb` keep its claw as part of the limb, since the claw is its defining feature, or become an arm that takes the `hand_pincer` tip?
- **Removed parts.** Should they be deleted with an alias, or kept but hidden from search for a release first?
