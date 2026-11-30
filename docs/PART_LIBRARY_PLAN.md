# Part library cleanup plan

Status: proposed, nothing in this plan has been done yet.

## Why

The parts should be general building blocks. Define each part from its intended anatomy and function, then fit the finished parts to assets through recipe settings. Two problems get in the way of that today:

1. **Many parts don't reflect their core intent.** The humanoid shows it most clearly:
   - `leg_plantigrade`'s thigh radius is 20% of the leg's length, about twice a human thigh's. The thighs flare out of the pelvis and the legs touch at the knees.
   - `arm_grasping` looks acceptable from the side but not from the front. The elbow bends sideways, so the forearms splay out almost level with the shoulders, with the hands flat and palm down. The upper arm sits on the trunk as a lump instead of hanging from a shoulder.
   - The hand span is 29% of the upper arm. A human hand is closer to 55–60%.
   - Other limb families were tuned by eye one at a time, so their proportions don't come from one shared standard.
2. **Hands and feet are tied to specific limbs.**
   - Several limb parts build their own end effector: `leg_plantigrade` (`bare_foot`), `leg_digitigrade` (`paw`, `dewclaw`), `arm_grasping` (`fingers`), `leg_sprawling` (`digits`), and `pincer_limb` (its claw, `claw_bulk`).
   - The builder switches these off when a tip is mounted.
   - The 34 tip parts attach through four orientation modes (`native`, `surface`, `plantar`, `palm_in`). Each one assumes something different about the limb end, so a foot or hand only looks right on the limbs it was made with.
   - The builder and animator also special-case parts by ID: `foot_webbed_long` paddles by ID, `pincer_limb` mirrors by ID, and the `palm_in` wrist radius is a workaround.

## Goals

- Every part matches its core intent. At default settings, its proportions should match the relevant real anatomy as closely as the meatball modeling method reasonably allows. Its rest pose reads correctly from the front, side and top, and every control keeps it plausible across its range.
- Limbs that accept interchangeable tips use a standard wrist or ankle socket. Any compatible tip mounts at the right size and orientation without builder code for individual part IDs.
- The library is smaller and cleaner. Near-duplicates become controls on one part, and the categories are consistent.
- Tests enforce all of this, so it can't drift back.

## Before Phase A: archive existing asset recipes

Set aside existing asset recipes and their renders before rebuilding the library. The proposed approach is to archive them with the repository revision that produced them so they can be retrieved later. Use the spec cards and anatomical references to judge the parts. Use neutral hosts to check general fit, and keep generic test rigs as engineering fixtures.

Once the library is stable, decide which archived assets are worth rebuilding. Any recipe migration or part ID alias work can be scoped then, based on the assets selected for reuse.

## Phase A: audit every part against its intent

1. **Spec card per part.** Record the anatomical target in each part file:
   - its core intent in one sentence
   - reference proportions as ratios (span lengths as fractions of the limb, radii as fractions of length, tip size as a fraction of the limb end), with a tolerance, a measurement definition, and a reference from `part_library.json` or relevant anatomical proportions
   - where the meatball method limits the result, the expected deviation from the anatomical target and why
   - its rest pose from the front, side and top
   - what must stay true across each control's range

   Spec cards contain only our own written ratios and descriptions, never third-party images or traced outlines.
2. **Audit tool.** `tools/audit_parts.py` would:
   - render each part alone and on a generic host (front, side, top)
   - measure its built proportions against the spec card
   - flag deviations

   It extends `tools/sweep_controls.py` and `tools/pose_limbs.py`.
3. **Review.** A fresh reviewer per category gets the spec card and the renders, and returns per-part findings: part, view, evidence, severity. Each finding is checked against the spec before anything is edited.
4. **Triage list.** Mark each part keep, fix, merge, or remove, and record the reason. Start with the 15 limb families, then the 34 tips, then surface and core parts by category, starting with locomotion and manipulation. Give each work item a delivery phase or record why it is deferred. Group fixes by dependency: socket and tip fit in Phase B, limb shape and motion in Phase C, other standalone fixes and consolidation in Phase D.

Record the triage table in `research/part_records.json`. Review the proposed batches and deferrals before starting the socket pilot.

## Phase B: separate end effectors from limbs

1. **Limb end socket.** Each limb that takes a tip publishes the socket position at its last joint, an authored rest frame, the socket radius, and its kind (`foot` or `hand`). Derive +Z from the desired forward direction of the tip, projected onto the plane perpendicular to its sole or palm normal. Use −Y for that outward normal and complete a right-handed frame. Author both directions for the limb’s rest pose and require a nonzero forward projection. A nearly vertical shin can then carry a forward-facing foot.
   - Store the frame relative to the wrist or ankle bone so the socket and tip move with that joint. Record that joint in the limb’s `motion` data.
   - Mirror the socket and attached tip together once. Check the palm or sole direction and hinge motion on both sides.
2. **One tip frame convention.** Author the tip with its origin at the socket, +Z toward the toes, fingers, or claw tips, and −Y out through the sole or palm. Align the tip frame to the socket. Scale by socket radius with `size` as a relative adjustment. The tip declares which socket kinds it accepts, blends into the limb without a cuff or gap, and keeps its contact points and hinge axes in its local frame.
3. **Pilot the socket design.** Fit the rebuilt human hand and foot and a digitigrade paw to neutral test hosts using the new part specs. The paw exercises a raised hock and toe contact. Review rest pose, mirrored fit, joint articulation, and planted contact where applicable. Use these results to settle the frame and scaling rules before converting the rest of the tip library or retiring the four orientation modes.
4. **Extract built-in effectors in batches.** Add a plantigrade human foot, a digitigrade paw with an optional dewclaw, and a sprawling reptile foot. Evaluate `hand_basic` against the grasping hand spec and use it where it fits. Decide whether the pincer claw stays integrated or becomes a separate tip based on its intended function and articulation. Choose defaults for new assemblies as each family is converted. After conversion, use part data for paddling, mirroring, and socket radius.

## Phase C: rebuild the limbs, humanoid first

`arm_grasping` and `leg_plantigrade` come first. Their anatomy provides measurable references for proportions, joint placement, and rest pose. Each limb follows the same steps:

1. Proportions come from its spec card: span ratios, radii tapering from root to socket, and a root that sits where the joint really is. For the arm that means the side of the upper trunk, not buried in it. For the leg it means the hip socket below and to the side of the pelvis.
2. The rest pose reads correctly from the front, side and top.
   - **Arms** hang at the sides with a slight forward elbow bend, the elbow bending forward (not sideways), and the palms facing the thighs.
   - **Legs** stand nearly straight with the knees apart, under the hips.
3. Re-author its `motion` data for the new rest pose (rest bends, ranges, states), with `tools/pose_limbs.py` renders at each range end.
4. Render on a generic host from the front, side, three-quarter and top. Have a fresh reviewer check the renders against the spec card, then run the full suite and the clip tests.

Sequence the remaining limb families using the Phase A findings and the dependencies between limbs and tips. Each limb has its part file, thumbnail and record updated in the same change.

The test rigs in `tests/rigs.py` stay generic hosts. They are not tuned to make any part look right.

## Phase D: fix remaining parts and consolidate the library

1. **Fix standalone tips, surface parts, and core parts** assigned here in Phase A. Review each fix against its spec card and update its part file, thumbnail, and record in the same batch.
2. **Merge near-duplicates** found in Phase A (from `closest`/`differs` and the reviews) into one part with a control. Examples to check: the webbed and swimming feet, the hoof variants, and the dorsal spine and finlet rows.
3. **Retire** parts that lack a distinct purpose or cannot satisfy their anatomical and functional spec. Record the reason and any suitable replacement in the triage table.
4. **Fix categories.** There are 13 categories today; several hold only one to five parts (`detail`, `horn`, `tail`, `hand`, `foot`, `mouth`, `wing`, `head`). Fold them into the function categories so search filters behave consistently.
5. Regenerate part files, thumbnails, `part_comparisons.json` and the records. Close out the triage rows for delivered work and review the remaining deferrals.

## Phase E: tests and standards

- **Proportions:** every part's built proportions fall within its spec card's tolerances at default controls.
- **Pose:** every limb's rest pose passes front-view checks: elbows and knees bend in their authored direction, limbs don't cross the midline, and the root sits at the body surface.
- **Combination matrix:** every declared compatible pairing builds with the intended alignment and without gaps, cuffs, or unintended intersections. Run the supported clips for each pairing. Check contact and ground clearance where the clip calls for them. Start with the socket pilot and expand the matrix as each family converts.
- **Code:** no builder or animator code names a part ID.
- **Docs:** update the part design standard in `research/README.md`, the agent instructions in `AGENTS.md`, and `docs/recipes-and-parts.md` with socket compatibility and tip selection for new assemblies.

## Order and checkpoints

1. **Set aside existing asset recipes** before starting Phase A. Archive them with their source revision as the proposed approach.
2. **Audit the parts against their specs.** Review the triage, agree on which flaws to tackle first, and assign fixes or deferrals.
3. **Pilot the socket and the first limb rebuilds.** Use the human hand, plantigrade foot, and digitigrade paw on neutral test hosts to review fit, articulation, and contact.
4. **Rebuild and convert the remaining families in batches.** Keep existing attachment modes available for parts awaiting conversion. Land Phase E checks and docs alongside the work they cover.
5. **Finish standalone fixes and consolidation.** Reconcile the triage table. Once the library is stable, decide whether to rebuild any archived assets and resume the remaining animation work.
