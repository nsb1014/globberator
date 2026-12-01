# Part library cleanup plan

Phase A triage is recorded and Phases B through F are implemented. The [Phase F motion review](../research/phase_f/README.md) covers eight fixtures, planted contacts, flight, fitted arm swing, mounted wing clearance and animated GLB verification. The [Phase E report](../research/phase_e/README.md) covers the default proportions of all 328 retained families, mounted rest poses and compatible pairings. The [Phase D review](../research/phase_d/README.md) closes all 30 assigned rows and retains all 328 active families. The [Phase C limb review](../research/limb_review/README.md) covers all 15 families. See the [Phase B pilot results](../research/socket_pilots/README.md) and [Phase A audit records](../research/part_records.json).

## Findings before the cleanup

The parts should be general building blocks. Define each part from its intended anatomy and function, then fit the finished parts to assets through recipe settings. Two problems get in the way of that today:

1. **Many parts don't reflect their core intent.** The humanoid shows it most clearly:
   - `leg_plantigrade`'s thigh radius is 20% of the leg's length, about twice a human thigh's. The thighs flare out of the pelvis and the legs touch at the knees.
   - `arm_grasping` looks acceptable from the side but not from the front. The elbow bends sideways, so the forearms splay out almost level with the shoulders, with the hands flat and palm down. The upper arm sits on the trunk as a lump instead of hanging from a shoulder.
   - The built hand extends about 68% of the upper-arm length from wrist to fingertip along the hand's axis. The adult reference is near 58%. The current hand is built into the arm and its palm angles toward the ground in the upright rest pose.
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

Set aside existing asset recipes and their renders before rebuilding the library. The proposed approach is to archive them with the repository revision that produced them so they can be retrieved later. Use the spec cards and anatomical references to judge the parts. Use simple neutral hosts to check general fit.

Once the library is stable, decide which archived assets are worth rebuilding. Any recipe migration or part ID alias work can be scoped then, based on the assets selected for reuse.

## Phase A: audit every part against its intent

1. **Spec card per part.** Record the anatomical target in each part file:
   - its core intent in one sentence
   - reference proportions as ratios (span lengths as fractions of the limb, radii as fractions of length, tip size as a fraction of the limb end), with a tolerance, a measurement definition, and a reference from `part_library.json` or relevant anatomical proportions
   - where the meatball method limits the result, the expected deviation from the anatomical target and why
   - its rest pose from the front, side and top
   - what must stay true across each control's range

   Spec cards contain only our own written ratios and descriptions, never third-party images or traced outlines.
2. **Collect evidence by batch.** Use `tools/audit_parts.py` to capture isolated front, side, and top views, mesh bounds, and preset joint measurements once per revision. Compare the measurements with the part spec and gather any additional anatomical landmarks it requires. Include a neutral host when attachment, mirrored clearance, or contact is part of the question. Reuse `tools/sweep_controls.py` and `tools/pose_limbs.py` for targeted control and static joint checks.
3. **Review.** Assign related parts to fresh, low-cost subagents with no inherited conversation. Provide only the brief and evidence for that assignment. The lead verifies findings against the source, measurements, and renders before approving a change.
4. **Triage list.** Mark each part keep, fix, merge, or remove, and record the reason. Start with the 15 limb families, then the 34 tips, then surface and core parts by category, starting with locomotion and manipulation. Give each work item a delivery phase or record why it is deferred. Group fixes by dependency: socket and tip fit in Phase B, limb shape and motion in Phase C, other standalone fixes and consolidation in Phase D.

Record the triage table in `research/part_records.json`. Review the proposed batches and deferrals before starting the socket pilot.

### Brief for each subagent

Give the agent the part IDs and baseline revision, the relevant spec cards or anatomical targets, the render and measurement paths, and the builder location if needed. Share a reference across related parts when their anatomy matches. Use the card and triage record to carry decisions between batches.

1. **Name the target.** State the intended anatomy and function in a sentence. Use a documented reference where available and flag missing reference data.
2. **Compare the build.** Check its diagnostic ratios, rest pose, and silhouette. Check the mount, symmetry, or support surface where relevant. Say whether each finding comes from the built mesh, a render, or builder data. List missing evidence as pending. A rig span can end inside the modeled part, so measure the actual surface when the spec names a skin landmark.
3. **Return a short decision.** Give the disposition, up to three findings that affect it, and the smallest proposed correction. For each finding, name the view or measurement, severity, and a concrete check for the corrected build. Aim for 250 words per part.

For an approved rebuild in Phases B–D, give a fresh agent the approved spec, findings, files it owns, and expected checks. Group parts that share a socket or builder so one agent owns those edits. The agent builds against the spec, regenerates the affected static evidence and part documentation, and returns the changed files and verification results. A fresh reviewer gets the spec and new renders. The lead resolves shared design changes, approves the result, and records the decision. Animation work begins in Phase F.

### Phase A triage for review

The audit records cover all 322 active parts. 275 have enough evidence to keep as distinct entries, 7 have concrete corrections, and 40 have evidence-based deferrals. Proposed consolidation remains subject to comparative fit evidence.

| Phase | Work to review |
| --- | --- |
| B | Separate the grasping hand and hind paw at their sockets, then extend tip conversion to built-in feet. Fit the hand to the wrist, align the paw pads to the support plane, and verify the backs of the supporting fingers’ middle phalanges meet the ground for a knuckle-walking hand. Check the deferred tip seats and pincer pivot as the corresponding sockets are converted. |
| C | Correct grasping-arm segment proportions and fore–aft elbow bend. Rework plantigrade knee posture and hip clearance, and open up the resting digitigrade hindlimb chain. Confirm the hydrostatic arm root, frog stance and bat membrane anchors on anatomy-appropriate neutral hosts. |
| D | Compare the dolphin dorsal fin with the generic median fin at physical scale and check the surface bat wing's role alongside the articulated limb. Resolve the recorded attachment, clearance and underside anatomy checks before making surface consolidation or rebuild decisions. |

At the Phase A baseline, the spec cards identified anatomical targets and the audit records identified the measured defaults. Five cards contained structured numerical proportion targets, and 45 cards included structured reference sources. The Phase E cards now distinguish reference-derived ranges from functional design tolerances. Some anatomical landmarks still lack species-specific calibration. Record those landmarks against a suitable exemplar before changing geometry for that part. Generic and fictional parts use documented design targets. A default mesh extent is a measurement of the build, and host seating has its own fixture check.

## Phase B: separate end effectors from limbs

1. **Limb end socket.** Each limb that takes a tip publishes the socket position at its last joint, an authored rest frame, the socket radius, and its kind (`foot` or `hand`). Derive +Z from the desired forward direction of the tip, projected onto the plane perpendicular to its sole or palm normal. Use −Y for that outward normal and complete a right-handed frame. Author both directions for the limb’s rest pose and require a nonzero forward projection. A nearly vertical shin can then carry a forward-facing foot.
   - Store the frame relative to the wrist or ankle bone so the socket and tip move with that joint. Record that joint in the limb’s `motion` data.
   - Mirror the socket and attached tip together once. Check the palm or sole direction and hinge motion on both sides.
2. **One tip frame convention.** Author the tip with its origin at the socket, +Z toward the toes, fingers, or claw tips, and −Y out through the sole or palm. Align the tip frame to the socket. Scale by socket radius with `size` as a relative adjustment. The tip declares which socket kinds it accepts, blends into the limb without a cuff or gap, and keeps its contact points and hinge axes in its local frame.
3. **Pilot the socket design.** Fit the rebuilt human hand and foot and a digitigrade paw to neutral test hosts using the new part specs. The paw exercises a raised hock and toe contact. Review rest pose, mirrored fit, and contact geometry where applicable. Use static poses at the joint limits to check socket clearance. Use these results to settle the frame and scaling rules before converting the rest of the tip library or retiring the four orientation modes.
4. **Extract built-in effectors in batches.** Add a plantigrade human foot, a digitigrade paw with an optional dewclaw, and a sprawling reptile foot. Evaluate `hand_basic` against the grasping hand spec and use it where it fits. Decide whether the pincer claw stays integrated or becomes a separate tip based on its intended function and articulation. Choose defaults for new assemblies as each family is converted. After conversion, use part data for paddling, mirroring, and socket radius.

## Phase C: rebuild the limbs, humanoid first

`arm_grasping` and `leg_plantigrade` come first. Their anatomy provides measurable references for proportions, joint placement, and rest pose. Each limb follows the same steps:

1. Proportions come from its spec card: span ratios, radii tapering from root to socket, and a root that sits where the joint really is. For the arm that means the side of the upper trunk, not buried in it. For the leg it means the hip socket below and to the side of the pelvis.
2. The rest pose reads correctly from the front, side and top.
   - **Arms** hang at the sides with a slight forward elbow bend, the elbow bending forward (not sideways), and the palms facing the thighs.
   - **Legs** stand nearly straight with the knees apart, under the hips.
3. Document joint axes, rest bends, allowed ranges, and reference poses for the rebuilt anatomy. Use static renders from `tools/pose_limbs.py` to check the extremes against the spec card.
4. Render on a neutral host from the front, side, three-quarter and top. Have a fresh reviewer check the renders against the spec card and run the relevant build and fit checks.

Sequence the remaining limb families using the Phase A findings and the dependencies between limbs and tips. Each limb has its part file, thumbnail and record updated in the same change.

## Phase D: fix remaining parts and consolidate the library

1. **Fix standalone tips, surface parts, and core parts** assigned here in Phase A. Review each fix against its spec card and update its part file, thumbnail, and record in the same batch.
2. **Review potential duplicates** using `closest`, `differs`, the controls and built parts. Merge only clear duplicates. A small difference in silhouette, contact surface, adjustment or mount is enough to retain both. The review covers the webbed and swimming feet, hoof variants, dorsal spines and finlet rows.
3. **Consider retirement** for a genuinely unreadable or unusable part after trying a correction. Record evidence and a suitable replacement for any retirement.
4. **Fix categories.** The baseline had 13 categories; several hold only one to five parts (`detail`, `horn`, `tail`, `hand`, `foot`, `mouth`, `wing`, `head`). Fold them into the function categories so search filters behave consistently.
5. Regenerate part files, thumbnails, `part_comparisons.json` and the records. Close out the triage rows for delivered work and review the remaining deferrals.

## Phase E: complete the part checks and documentation

- **Proportions:** every part's built proportions fall within its spec card's tolerances at default controls.
- **Pose:** every limb's rest pose passes front-view checks: elbows and knees bend in their authored direction, limbs don't cross the midline, and the root sits at the body surface.
- **Fit:** every declared compatible pairing builds with the intended alignment and without gaps, cuffs, or unintended intersections. Check fit at rest and at representative static joint poses. Expand the fit checks as each family converts.
- **Code:** the builder reads part data for fit and attachment behavior.
- **Documentation:** complete the spec cards, part files, thumbnails, and audit records for the retained library. Document the rest and reference poses, joint axes and ranges, mounts and compatible tips, and the role and contact geometry of each applicable part. Update the part design standard in `research/README.md`, the agent instructions in `AGENTS.md`, and `docs/recipes-and-parts.md`.

## Phase F: animate the completed library

Begin animation work after the retained parts are complete, their supporting documentation is current, and the Phase E checks pass. The documented anatomy, mounts, joint limits, and contacts are the inputs for animation.

1. **Use the simplest review rigs that show the motion and retain the existing regression rigs.** Use neutral mounts for the actual skinned parts. A single elbow bend, claw grip, wing fold, or foot roll against a flat plane can show joint direction, deformation, and clearance. Use whole-body rigs for motions that require coordination, including gaits for different support-limb counts, flight, and axial swimming.
2. **Coordinate locomotion through a shared gait.** For the assembled creature, identify the load-bearing limbs and use the gait to drive their plant and lift timing and the motion of the pelvis and torso. Optional limbs follow the same stride timing. A conventional arm can swing opposite the leg on its side. An armless biped gets a complete run from its legs and torso. A forelimb that bears weight participates in the support schedule.
3. **Adapt motion to the fitted part.** Use each limb's mount, rest pose, joint axes, and allowed ranges to determine its swing plane and travel. Shorten or redirect a swing when it would exceed a joint limit or intersect the torso, keeping its timing with the stride.
4. **Review three minimal biped rigs.** Use identical legs and run settings on all three: one with no arms, one with conventional arms, and one with different arm mounts and joint ranges. Limit ground-space drift at the planted contact to 2.5% of fitted leg length. Require a flight interval and check where the loaded foot passes under the torso at midstance. In side view, measure the knee, ankle, elbow and wrist against the body through the stride. Each fitted arm should sweep forward and back opposite the leg on its side while respecting its bend limits and clearing the thigh. Use the single-part rigs to review deformation. Expand to other support layouts and compatible part combinations once the gait works across these three builds. Document how motion is driven and how the rigs are used.
5. **Verify a weight-bearing forelimb.** Add a knuckle-walking fixture. Track the supporting middle phalanges against the ground plane as the trunk advances and verify scheduled plant and lift on each side. Compare hand orientation with the fitted forearm through stance and recovery, and check that the shoulder and elbow position the loaded hand.

### Posture review follow-up

The baked-motion review at `8a9c747` identified four defects and two tuning candidates. All six changes are implemented on PR #30. The table records the baseline and acceptance criteria. The [posture follow-up measurements and baked comparisons](../research/phase_f/README.md#whole-body-posture-follow-up) show the results.

| Priority | Observed behavior | Fix and acceptance check |
| --- | --- | --- |
| 1. Walk ↔ run | On the first 1/60 s tick into a run, the wrist travels 77–79% of leg length. Slowing to a walk raises the pelvis by 9% in one tick and produces 3.7% planted-foot drift. Selecting the other clip directly moves the planted sole 21–34% immediately. | Carry stride phase and the active footprint through a moving gait change. Blend pelvis motion, arm swing and elbow bend from the current pose as speed changes. Exercise continuous driving and direct walk/run selection in both directions with either foot loaded. Preserve fresh clip starts for baking. Require continuous position at the switch, then compare frame-to-frame wrist and pelvis travel and velocity changes against steady strides sampled at the same phase and rate. Keep loaded skin drift within 2.5% of leg length through the first stride and preserve opposite arm swing. |
| 2. Eight-legged recovery | All six neighboring pairs on the same side intersect at some point. Crossings occur in 16 of 36 sampled poses. At 42% of the stride a recovering terminal hook crosses the adjacent lower leg. | Adapt the recovery path to the spacing of the fitted mounts and the swept width of the neighboring limbs. Keep the loaded feet planted. Require zero adjacent mesh crossings through the baked stride, including half frames and finer samples around closest approach. Recheck the six-legged control, foot clearance, and the projected torso center relative to the grounded feet. |
| 3. Feathered upstroke | At quarter upstroke, 146 previously exposed vertices enter the torso by more than 2 mm. The deepest reaches 63.8 mm inside. | Adjust wing elevation or feather orientation where the moving inner fan meets the fitted flank. Identify the intentional shoulder seat in the neutral mesh. Require the previously exposed fan to clear the torso throughout flap, glide and both transfers. Inspect the quarter-upstroke close-up and retain the bat-wing clearance, folded-wing clearance and transition endpoint checks. |
| 4. Pawed quadruped contact | Each hind pad slides 28 mm at touchdown. Near push-off, the lowest surface of each paw is about 6.6 mm above the floor while still scheduled as planted. | Keep the landing target fixed once the pad reaches the floor, including when a time step lands just short of the swing endpoint. Roll around the fitted low toe-pad surface. Measure the same loaded skin points with root travel restored and the lowest pad height through scheduled stance. Keep drift within 2.5% of leg length and verify ground contact through push-off using the audit’s 0.25%-of-leg-length ground band. Test both sides, vary step size around touchdown, and preserve the neutral paw offset. |

**Posture tuning after the contact fixes**

- **Humanoid walk.** On the standard rig the near-ground sole centroid stays ahead of the pelvis for 14 of 15 planted frames, even though the foot spans the pelvis vertical at midstance. Tune walking foot placement against the fitted sole. Compare the centroid and heel-to-toe footprint at strike, midstance and push-off on the standard, short-legged and ball-hip rigs. Look for an earlier passage of the pelvis over the supporting foot, with stable contact, an intact heel-to-toe roll and reciprocal arm swing. Judge the change against each rig’s original walk.
- **Hopper.** In the authored hop the knee is still bent 63.5° after the hoof clears 1% of leg length, then stays nearly straight through the apex. Bring more extension into grounded push-off and allow the knee to recover during flight. Compare knee angle, hoof height and torso rise at deepest crouch, last contact, apex and landing. Require a planted launch, visible recovery and a flexed landing. Check the separate single-leg travelling walk for regressions.

**Verification.** Reproduce each defect at the audit revision before changing the solver. Compare the same fitted meshes and phases after each fix, using side and oblique playback at native speed, a top view for leg clearance, and a close-up for wing penetration. Recheck affected baked clips through GLB reimport, run the full Blender suite and the dedicated locomotion integration check, and record the results alongside the Phase F evidence. Keep the fused axial swimmers and the rigid-torso swimmer with its articulated tail as regression controls.

## Order and checkpoints

1. **Set aside existing asset recipes** before starting Phase A. Archive them with their source revision as the proposed approach.
2. **Audit the parts against their specs.** Review the triage, agree on which flaws to tackle first, and assign fixes or deferrals.
3. **Pilot the socket and the first limb rebuilds.** Use the human hand, plantigrade foot, and digitigrade paw on neutral test hosts to review fit in static poses.
4. **Rebuild and convert the remaining families in batches.** Keep existing attachment modes available for parts awaiting conversion. Land Phase E checks and docs alongside the work they cover.
5. **Finish the part library and its documentation.** Close out standalone fixes and consolidation, reconcile the triage table, and complete Phase E.
6. **Start animation.** Introduce minimal review rigs alongside regression coverage, review individual part motion, then validate coordinated motion on the minimal whole-body rigs. Decide separately whether to rebuild any archived assets.
