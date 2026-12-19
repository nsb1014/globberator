# General-purpose animal construction roadmap

**Status — proposed engineering plan.** The milestones below describe future work.
Version labels group related changes for review. They are neither release dates nor
claims about available commands. The baseline is [main at fdad0cd](https://github.com/nsb1014/globberator/commit/fdad0cd).

## Outcome

Give an agent a brief, optional images and a clean project. It should be able to
choose the anatomy, place joints, construct and sculpt the body, fit reusable
parts, author movement and produce a reviewed, skinned GLB through the public
recipe, CLI or MCP interface. The same operations should work for an animal the
engine authors have never seen. The agent decides what to build. The engine
resolves the geometry, reports what it did and helps the agent correct it.

A prototype is ready for gameplay evaluation when its defining silhouette and
joint layout read from complementary views, its intended actions survive export,
and a reviewer can reproduce the build and inspect outstanding defects. A
texture pass, simulated muscles, strand grooming, facial performance, a target
engine controller and platform-specific performance certification are separate
production work. Preserve the [Blender handoff](local-handoff.md) for refinement.

**Reuse policy.** Keep the Beagle, moth and ray as showcases and regression
controls. An agent can study their techniques or continue a user-selected asset.
For a new subject it can reuse a fitting limb, rig, socket, gait or local
assembly. Species names must never silently select a complete body, gait or
set of proportions. A new benchmark may reveal a missing general operation.
Adding a constructor named after that benchmark does not close the gap.

## Where to start

The [previous implementation plan](rust-creature-implementation-plan.md) and
[acceptance audit](creature-evidence/acceptance.md) cover native parts and
coordinated motion. Keep their passing controls. Carry forward partial findings
on seam ownership, post-bake contacts, channel conflicts, calibration and
handoff. Link each new result to the affected audit row and its reproducer.
The [connectivity](body-connectivity-plan.md) and [asset review](asset-review-plan.md)
plans supply detailed cases for phases 4 and 6.

| System | Working baseline | Missing proof or capability | Phase |
| --- | --- | --- | --- |
| Spine | [Midline stations](../rust/crates/gb-core/src/recipe.rs) and [lofts](../rust/crates/gb-parts/src/body.rs) | Sideways curvature, transported frames, twist and asymmetric sections agree across all consumers | 2 |
| Skeleton | [Resolved instances](../rust/crates/gb-rig/src/graph.rs), [landmark fitting](../rust/docs/rig-fit.md) and editable pivots | Author branches, joint frames and constraints independently of generated geometry | 3 |
| Limbs | [Segment vectors, radii and girdles](../rust/crates/gb-parts/src/limb.rs) | Branching digits, explicit bend planes, arbitrary sections and reusable contact sets | 3–4 |
| Volumes | [Distance fields](../rust/crates/gb-clay/src/prim.rs) and [custom shapes](../rust/crates/gb-parts/src/prims.rs) | Multiple anchors, tissue profiles, controlled transitions and predictable weight transfer | 4 |
| Parts | [328 audited families](../rust/docs/catalog-audit.md) and [presets](../rust/docs/presets.md) | Discover fit limits and compose new project-local parts without modifying the catalog | 1, 4 |
| Attachments | [Socket resolution](../rust/docs/creature-assembly.md) and shell modes | Multi-point bindings, sliding surfaces and seam lineage through remeshing | 2, 4 |
| Sculpting | Recipe shape edits, additions and cuts | Ordered, masked surface edits that survive pose and LOD changes | 5 |
| Rigging | [Automatic weights, paint, diffusion and pivot edits](../rust/docs/rig-controls.md) | Local weight repair, twist distribution and pose-dependent corrections across LODs | 3–5, 7 |
| Animation | [Direct tracks, IK, gait and fin controls](../rust/docs/motion-controls.md) | Compose actions from declared contacts and capabilities with explicit channel ownership | 7 |
| Validation | [Anatomy checks](../rust/docs/anatomy.md), [32-strip envelopes](../rust/crates/gb-tools/src/silhouette.rs), motion and GLB checks | Region masks, projected landmarks, actionable comparisons and independent review | 6–9 |

Two probes illustrate the boundary. A blank recipe with a three-station trunk,
a jointed primitive sail and lateral swimming can already export an animated
GLB. Changing the middle station's X coordinate leaves the stock trunk and
joint unchanged because the centre is fixed at X = 0. Preserve the first
case as a passing control. Turn the second into a failing regression case
before implementing phase 2.

## Sequence and ownership

Each numbered work item is a candidate pull request. Land the tests and
interface for a feature with its first implementation. Split a large change
at a point where the previous recipe path still works. The ranges are rough
single-engineer planning estimates including tests. Re-estimate after the
first geometry and constraint prototypes. The total is 23–42 engineer-weeks
if performed sequentially.

| Milestone | Deliverable | Depends on | Weeks |
| --- | --- | --- | --- |
| [1 · v0.2](#phase-1) | Blank-first authoring and baseline fixtures | Current main | 1–2 |
| [2 · v0.3](#phase-2) | 3D spines and cross-sections | 1 | 2–4 |
| [3 · v0.4](#phase-3) | Skeleton, constraints and limb branches | 1, frame contract from 2 | 3–5 |
| [4 · v0.5](#phase-4) | Volumes, reusable parts and attachments | 2–3 | 3–5 |
| [5 · v0.6](#phase-5) | Local sculpting and weight preservation | 4 | 4–7 |
| [6 · v0.7](#phase-6) | Visual comparison and review | 1 for masks, 3–5 for attribution | 2–4 |
| [7 · v0.8](#phase-7) | Motion composition and deformation repair | 3–4, review metrics from 6 | 4–7 |
| [8 · v0.9](#phase-8) | Independent construction trials | Baseline in 1, full run after 7 | 2–4 |
| [9 · v1.0](#phase-9) | Compatibility, performance and distribution | 8 | 2–4 |

The first useful checkpoint is a blank-to-export build after phase 4 with a
curved trunk, independently authored skeleton, two different limb chains and
a fitted feature. Repeat that build after phase 5 with a local contour edit.
Review and motion work can begin earlier using the existing mesh and rig.

### Shared engineering contracts

- **One source of truth.** Keep authored IDs and parameters in the recipe.
  Resolve station frames, instances, joint parents, sockets, shape owners
  and contacts once per revision. Mesh generation, motion, inspection and
  export consume the same results. Keep transform parents, skin influences
  and motion dependencies separate. Avoid a second skeleton in the viewer.
- **Code boundaries.** Put data types, units and validation in `gb-core`,
  geometry in `gb-clay` and `gb-parts`, hierarchy and weights in `gb-rig`,
  motion in `gb-motion`, and evaluation in `gb-tools`. Extend `gb-game`,
  `gb-gltf` and `gb-render` where the output contract changes. Start with
  modules. Extract crates only when dependencies and test boundaries justify it.
- **Compatibility.** Preserve the current reader and existing authored recipes.
  Introduce a versioned representation for incompatible fields. Convert old
  input in memory, retain the old evaluation path for unchanged controls and
  write migrations only to an explicit new destination. Reject ambiguous
  mixtures and unsupported versions with the field path and a repair example.
  Keep a copy of the source and allow replay with the previous binary.
- **Edits.** Extend [revision-checked operations](../rust/docs/topology-edits.md).
  Resolve and validate a candidate before writing it. A failed batch leaves
  the original untouched. Give every derived result an engine build, library
  lock, recipe revision and relevant reference digest. Invalidate stale
  results and explain which dependency changed.
- **Interfaces.** Implement a shared command handler, then CLI help, MCP
  schema, usage examples and matching error tests. The proposed operation
  names below are design vocabulary. Publish only operations the installed
  engine can execute. Report defaults, clamps, ignored inputs and unsupported
  features. Keep binary assets out of JSON responses unless explicitly requested.
- **Evidence.** Each PR includes one successful case, one intentional fault,
  a legacy control and the exact commands to reproduce them. Keep small
  hand-authored test inputs in the repository. Keep renders, exports,
  user references and large reports in the build directory. Record differences
  in a short acceptance table alongside the tests.

<a id="phase-1"></a>
## Phase 1 · Blank-first construction and discovery

**Goal.** An unqualified new project should carry no animal-specific decisions.
Start in [the dispatcher](../rust/crates/gb-tools/src/cmd.rs),
[recipe operations](../rust/crates/gb-tools/src/ops.rs) and
[MCP definitions](../rust/crates/gb-cli/src/mcp.rs).

1. **Capture current behaviour.** Inventory callers of `new` in the CLI, MCP,
   Python wrapper, tutorials, tests and release smoke jobs. Freeze representative
   resolved bone trees, joint positions, fitted contacts, clip names and sampled
   poses. Record which callers depend on the implicit quadruped. Save a passing
   control for each of the three showcases and a native core with no spine.
2. **Make intent explicit.** Default `new` to the current minimal `blank`
   document. Document its two stations and existing pelvis/chest labels.
   Treat those labels as editable identifiers. Allow replacing the trunk
   with a supported core without keeping phantom bones. Retain explicit
   `--template quadruped` for existing users and tests. Announce the changed
   default and show the exact flag to preserve previous behaviour.
3. **Expose capabilities.** Extend `describe` and catalog search to return
   accepted fields, coordinate systems, defaults, bounds, applicable hosts,
   required contacts and supported operations. Distinguish catalog metadata
   from measured fit and export evidence. Include a smallest valid example
   for a chain, primitive and mount, each usable independently.
4. **Detect discarded intent.** Add path-aware validation before resolving
   edits. For legacy recipes warn on unused construction fields such as
   station `x`. New strict inputs reject unknown fields. Preserve extension
   metadata separately. A draft can contain unfinished geometry with named
   diagnostics. A final export cannot contain dangling bindings.
5. **Establish benchmarks now.** Store the phase 8 briefs, source permissions,
   measurement definitions and holdouts before tuning geometry. Capture
   time, manual interventions and first-pass failures for a representative
   subset, including one unconventional body.

**Exit tests.** CLI and MCP produce equal blank recipes with no limbs, tips,
face or assumed motion. An explicit quadruped still resolves the original
paired contacts. A stale edit, invalid field and missing host each return a
specific diagnostic without modifying the source. A new agent can reproduce
the [blank swimmer exercise](../rust/docs/designing-a-creature.md) from the
packaged documentation. The catalog lock and legacy motion controls pass.

<a id="phase-2"></a>
## Phase 2 · Three-dimensional spines and section profiles

**Goal.** A local station edit moves the trunk, its mounts, the corresponding
bones and the measured silhouette by the same authored amount.

1. **Station data.** Add optional lateral position and roll, preserving the
   existing Y-up, +Z-forward convention, units and half-width/half-height
   semantics. Specify a single rotation unit at the recipe boundary. Reject
   duplicate IDs, non-finite coordinates, coincident neighbours and zero or
   negative radii. Map legacy stations to zero lateral offset and roll.
2. **Curve and frame evaluation.** Interpolate XYZ against cumulative distance.
   Derive tangents and parallel-transport a lateral axis from a declared or
   deterministic initial frame. Apply interpolated roll around the tangent.
   Handle vertical segments and inflections. Report a reversal that lacks a
   unique frame with the offending station pair and a suggested intermediate
   point. Never infer left and right from world X on a bent trunk.
3. **Section evaluator.** Implement ellipse first, then superellipse, independent
   left/right and dorsal/ventral extents and a closed custom contour. Define
   winding, seam origin, interpolation and resampling between dissimilar
   contours. Detect self-crossing rings and foldovers between stations.
   Require simple closed contours for the first implementation.
4. **Migrate consumers.** Route body lofts, angle/depth mounts, surface queries,
   paired offsets, skeleton placement, fit, scale and debug overlays through
   the same frame evaluator. Distinguish axial length from projected forward
   span in measurements. Preserve the existing traced profile path and
   explain which controls it owns.
5. **Inspection.** Draw centreline, station IDs, local axes, section boundaries
   and mount normals in the rig report. Expose station samples by ID and
   arc fraction so an agent can diagnose a flipped mount without guessing.

**Exit tests.** Build a straight control, vertical section, sideways S-bend,
rolled asymmetric body and tight turn. Move the centre of a three-station
spine laterally by 0.35 recipe units. Verify the evaluated centre and bound
joint change by 0.35 within numeric tolerance, the top silhouette changes,
and paired mounts remain opposite in the local frame. Check continuity
through the inflection. A folded profile fails with a station ID. Legacy
fixtures retain their measured spans and bind transforms.

<a id="phase-3"></a>
## Phase 3 · Skeleton authoring, branching limbs and constraints

**Goal.** Let the agent pose a skeleton before it decides what skin will
cover it. Extend [rig layout](../rust/crates/gb-rig/src/layout.rs),
[rig edits](../rust/crates/gb-tools/src/rig_edit.rs) and
[landmark fitting](../rust/docs/rig-fit.md).

1. **Author a joint tree.** Define stable IDs, optional parent, local rest
   translation and orientation, pivot, optional station binding and export
   name. Resolve parent order independently of declaration order. Allow
   multiple top-level branches under one explicit scene root. Reject cycles,
   duplicate names after mirroring, invalid axes and missing parents.
2. **Unify old and new chains.** Compile generated spines, limbs and primitive
   chains into the same resolved joint representation. Allow an authored
   chain to bind an existing shape and a shape to reference an existing
   chain. Define one owner per rest transform. Reject contradictory explicit
   and generated definitions. Preserve socket and clip references by ID.
3. **Edit topology.** Support insert, branch, split, reparent, mirror,
   detach and remove. Reparenting preserves world rest transforms by
   default. Preview descendant changes and affected tracks, attachments,
   constraints and weights. Require an explicit remap when removal would
   orphan a live reference. Keep construction edits distinct from pivot-only
   corrections on a finished sculpt.
4. **Define joints and reach.** Implement fixed, hinge and swing/twist
   constraints in local frames. Specify reference pose, signed limits,
   bend plane, pole target and end effector. Start with two-link IK,
   then bounded iteration for longer chains. Return residual distance,
   active limits and convergence state for unreachable targets. Detect
   dependency loops before solving. Preserve existing limb bend limits.
5. **Generalise appendages.** Give each branch independent segment offsets,
   section profiles, local frame, optional girdle, terminal sockets and
   zero or more contact patches. Permit unpaired, mirrored and repeated
   chains. Use the same interface for a digit, antenna or tentacle.
   Keep locomotion roles explicit and optional for static structures.
6. **Round trip.** Render a skeleton-only draft with axes and limit arcs.
   Bake supported motion to ordinary GLB transforms. Verify bind matrices,
   parent indices and attachment transforms after reimport. Retain authoring
   constraints in the editable project and report what an exported runtime
   can reproduce.

**Exit tests.** Branch a fin chain from the phase 2 middle joint. Split its
tip in two and move the trunk again. Both tips follow correctly. Reparent
one branch and verify rest preservation. Mirror a limb with an asymmetric
bend limit, exercise both extreme poses, and verify an unreachable target
produces a finite bounded solution. A cyclic edit and orphaned clip fail
atomically. A normal quadruped and a spineless core retain their old rigs.

<a id="phase-4"></a>
## Phase 4 · Volumes, individual parts and surface connections

**Goal.** Construct distinct silhouettes around the same joint hierarchy
and maintain plausible connections when that hierarchy moves.

1. **Anchor contract.** Define anchors in station, joint, socket and surface
   coordinates with local offsets and explicit side selection. Resolve bone
   anchors before meshing and surface anchors against a named preceding
   surface. Reject circular evaluation. Report missing or displaced anchors
   after a host edit. Keep structural supports distinct from skin influences.
2. **Broad masses.** Implement swept and fusiform volumes with two or more
   anchors, sampled width/depth profiles, asymmetric bulges and taper.
   Add connective lofts, ridges, grooves and soft outer envelopes through
   the existing distance-field operations. Model bone prominence, muscle
   belly, fat coverage and soft tissue as independently editable shapes.
   Define blend radius, operation order, material/region tags and influence
   falloff. Warn when a requested feature is smaller than the mesh resolution.
3. **Membranes and shells.** Bridge ordered anchor rails with a controlled
   patch grid. Define thickness, edge support, interpolation and normalized
   weights across both rails. Preserve a separate mesh for a thin moving
   membrane when voxel fusion would erase it. Detect crossed rails,
   inverted faces, unintended gaps and collapsed spans at folded poses.
4. **Attachments.** Extend existing joined, continuous and independent modes.
   Distinguish fixed sockets, multi-anchor seams and bounded sliding
   attachments. Specify whether each connection must weld, overlap or
   remain clear. Preserve attachment IDs and source-region attribution
   through field union, simplification and export. Recheck seating on the
   actual exported mesh. A single connected component cannot prove that
   a particular seam is correctly joined.
5. **Reusable local components.** Extend [presets](../rust/docs/presets.md)
   with named inputs, units, mounts, supported ranges, part dependencies
   and remappable joint IDs. Add comparison renders and search by shape,
   function, socket and tested range. Support composing local components
   as recipe data without executing project code or modifying the locked
   library. Warn about a fit outside sampled controls. Keep the agent free
   to author a fresh component.
6. **Weight transfer.** Carry the owning shape and supporting bones to the
   initial weight solve. Constrain diffusion to connected regions, preserve
   explicit paint, normalize after pruning and report lost influence.
   Check seams after posing and after each LOD reduction. Report shared
   skin extending beyond a declared root region.

**Exit tests.** Give the branched swimmer a thin membrane. Demonstrate that
the roots stay seated at rest, fold and extension on every declared LOD.
Create lean and heavy trunks with identical joint transforms. Swap a tip on
one pair and confirm neighbouring limbs are unchanged. Intentionally cross
the membrane rails, detach a tip and fuse a free limb to its neighbour.
Identify the correct failing attachment in each case. Repeat the
[catalog audit](../rust/docs/catalog-audit.md) for affected families and
run all 328 before expanding the supported matrix.

<a id="phase-5"></a>
## Phase 5 · Reproducible local sculpting

**Goal.** Let an agent refine cheeks, recesses, crests and folds through
small reviewable edits. Preserve the authored skeleton and unedited regions.

1. **Operation stack.** Store an ordered list of operations with ID, stage,
   target owner, frame, mask, falloff, radius, strength, mirror policy and
   optional deterministic seed. Resolve in rest space. Support preview,
   reorder, disable and undo by replay from source. Identify the operation
   responsible for a failed build.
2. **Masks first.** Support sphere, capsule, plane, curve, named region and
   dominant-weight filters plus union, intersection, inversion and protected
   seams. Specify when weights are sampled. A pre-mesh operation cannot
   depend on weights computed later. Mirroring uses the authored pair frame.
   Show selected area and a before/after displacement heatmap.
3. **Broad edits.** Add inflate, deflate, smooth, grab, flatten, bend,
   twist and taper to the field or construction layer. Bound the affected
   region, update field sampling bounds and re-evaluate affected attachments.
   Keep a slow full rebuild as the reference for any incremental update.
4. **Fine detail.** Add pinch, crease, scrape, projection and localized
   displacement after meshing where necessary. Use stable region and
   surface coordinates so edits survive retessellation. Recompute normals,
   tangent space, UV-dependent bakes and weights where needed. Report
   ambiguous remaps and any feature lost on a lower LOD. Define when
   high-frequency detail should bake to a normal map.
5. **Repair workflow.** Run checks for foldovers, collapsed faces, holes,
   accidental bridging, contact changes and weights escaping masks.
   Return the affected bounds, IDs and suggested smaller edit. Keep the
   last good candidate until a replacement passes review.

**Exit tests.** Raise a small ridge on one side of the swimmer, carve a
groove beside it and smooth the transition while protecting the membrane.
Repeat on a mirrored face with two recessed orbits and a unilateral scar.
Verify no displacement beyond the mask and its declared transition band
against the dense reference surface. Disable all edits and recover the
baseline. Change tessellation and check the features remain on the same
anatomical regions. Deliberate seam damage produces an actionable finding.

**Midpoint trial.** Give a fresh agent a fictional horned feline brief.
Require original geometry through public tools for this trial. Record
where a workaround or manual sculpt is still needed. Inspect the head,
paws, ears, horn roots and tail in untextured views. Keep the subject,
reference images and outputs outside the framework and release archives.
Use the findings to prioritize missing operations.

<a id="phase-6"></a>
## Phase 6 · Reference comparison and visual review

**Goal.** Explain where the candidate differs from its brief and which
controls are likely to help. Build on [reference measurement](../rust/docs/reference-measure.md),
[anatomy validation](../rust/docs/anatomy.md), [inspection](../rust/docs/inspect.md)
and [optimization](../rust/docs/optimize.md).

1. **Reference manifest.** Record the role of each source, camera and pose,
   orientation, crop, scale anchor, visible and occluded landmarks, mask,
   confidence and provenance. Separate user-approved design from generated
   views and anatomical proxies. Identify contradictions between views.
   For text-only projects store the intended proportions and assumptions.
   Missing images must leave image comparisons unevaluated.
2. **Projection.** Reuse the renderer's camera convention. Keep the legacy
   32-strip profile for compatibility. Add aligned full masks, signed
   missing/excess overlays, contour distances and reprojection of named
   landmarks. Support per-region masks and an explicit ignore area. Lock
   scale and alignment across candidate comparisons. Record the transform
   applied, and reject views with incompatible pose or unknown calibration
   for quantitative scoring.
3. **Metrics.** Report intersection over union for silhouettes, median and
   95th percentile symmetric contour distance divided by the calibration
   span, and per-landmark pixel and normalized error. Report the count of
   usable landmarks and mask coverage. Handle empty regions as unavailable.
   Use a held-out view to detect improvements that only fit one angle.
4. **Diagnosis and repair.** Associate discrepancies with visible shape IDs,
   joints and operation IDs. Suggest a small set of editable controls.
   Reuse constrained search for continuous variables. Bound changes by
   the approved brief and keep original reference measurements fixed.
   Show gains, regressions and unchanged regions for every proposal.
5. **Review output.** Extend the existing run report with aligned renders,
   a candidate comparison, skeleton and weight overlays, clip/contact
   plots, and a machine-readable list of findings. Include severity,
   evidence path, frame time, LOD, owner and a command to reproduce.
   Link the offline viewer when available. Keep the static sheets and
   JSON usable without a browser. Show separately which checks passed,
   failed, were skipped or need artistic review.

**Exit tests.** Start from known orthographic projections. Shift an eye,
shorten a limb, remove an internal gap and broaden the trunk separately.
Identify the affected region and direction even when the legacy outer
profile is unchanged. Ignore a marked occlusion. A wrong camera must
produce a calibration finding. Compare two iterations against the same
sources and demonstrate detection of a regression in the held-out view.
A clean GLB with the wrong silhouette must still fail the relevant
declared design check.

<a id="phase-7"></a>
## Phase 7 · Composable motion and deformation repair

**Goal.** Use the rig's actual supports, effectors and limits to determine
available actions. Keep specialized solvers for cases they already handle well.

1. **Capability discovery.** Extend [dispatch](../rust/crates/gb-motion/src/dispatch.rs)
   with explicit chain membership, contact patches, support groups, optional
   effectors, symmetry, joint limits and motion axes. Derive the legacy
   mapping from existing roles. Have `motion plan`, animation discovery
   and baking consume the same decision. Explain the selected solver,
   unmet prerequisites, defaults, overrides, clamps and unused tracks.
2. **Composable tracks.** Define typed inputs for oscillation, travelling
   wave, reach, track, grip, follow, compress and extend. Define plant,
   release, swing and balance as coordinated operations with contact events.
   Specify units, spaces, phase, easing, blend weight, loop boundary and
   priority. Validate dependency order. Reject ambiguous writes to a joint
   unless an explicit blend or override resolves them.
3. **Gaits.** Start with one support chain and a two-chain alternating
   pattern. Extend to a configurable sequence of support groups, duty
   factors, stride lengths and foot roll. Plan body transfer and girdle
   travel before IK. Evaluate planted contacts in travel space and apply
   root displacement exactly once. Handle deliberate aerial intervals
   separately from slow weight-bearing support. Keep the current quadruped
   fallback available to old recipes and report when it runs.
4. **Deformation.** Add twist distribution and optional auxiliary bones.
   Use pose tests to locate volume loss, shared weights and stretching.
   Offer bounded local paint or diffusion corrections first. For residual
   failures implement pose-driven corrective shapes with explicit drivers,
   transfer to each LOD and baked weight tracks for compatible GLB playback.
   Report unsupported export or handoff paths before accepting the correction.
5. **Secondary motion.** Apply bounded follow-through after primary posing.
   Lock planted effectors and protected seams. Re-evaluate contacts, limits,
   clearance and intersections after corrections. Preserve the existing
   deterministic ordering and pass budget for legacy motion. Report
   residuals when the solver runs out of iterations.
6. **Exported playback.** Sample actual vertices and contacts from the
   serialized GLB at key times, midpoints, plant/release boundaries and
   loop wrap. Compare with the engine sampler and independent Three.js
   playback. Inspect both in-place and root-motion versions. Keep slow
   support, dynamic recovery, intentional shell overlap and self-collision
   as distinct findings.

**Exit tests.** Animate the curved swimmer with an axial wave and folded fin
tips. Produce a staggered six-leg gait without calling a four-leg fallback.
On one rig, author two visibly different strides and verify measured timing.
Seed a slipping support, double root displacement, reversed joint axis,
conflicting tracks and a between-key crossing. Each must identify the
affected chain and time interval. A rigid control must remain clean.
Recheck deformation after an intentional weight repair across all LODs.

<a id="phase-8"></a>
## Phase 8 · Independent construction benchmarks

**Goal.** Measure how much an agent can accomplish from an unfamiliar brief.
Separate tests of the engine from tests of the instructions an agent receives.

### Benchmark matrix

| Brief | Construction challenge | Evidence to inspect |
| --- | --- | --- |
| Cat | Skull, flexible trunk and sliding shoulder | Muzzle silhouette, planted paws and scapular travel |
| Elephant | Heavy volumes and articulated trunk | Shoulder load, trunk curl and tip reach |
| Horse | Narrow distal limbs and hoof support | Hock direction, hoof roll and stride timing |
| Frog | Extreme hind-leg folding | Crouch clearance, takeoff and landing |
| Crocodile | Sprawling chains and long tail | Lateral limb sweep and belly clearance |
| Snake | Spatial curve without feet | Rising S-bend, continuous frames and travelling wave |
| Bat | Membranes between fingers and torso | Rail order, fold and stretched wing continuity |
| Octopus | Eight independent flexible chains | Simultaneous curl and independent target reach |
| Spider | Repeated paired chains | Alternating support groups and crossing risk |
| Mantis | Folding grasping limb | Joint limits, grasp timing and self-clearance |
| Jellyfish | Radial, deforming core | Bell pulse, rim continuity and trailing motion |
| Fictional six-legged dragon | Mixed locomotion, horns and wings | Six ground contacts, wing fold and action selection |

### Trial protocol

1. **Freeze inputs.** For each brief store a small manifest with required
   features, action list, reference roles, permitted tools, camera setup,
   scale and declared tolerances. Include a text-only case. Reserve unseen
   variants with changed proportions or joint counts. Use only redistributable
   fixtures in public tests.
2. **Run two tracks.** Deterministic engineering fixtures exercise individual
   operations and known faults in CI. In separate trials a fresh agent gets
   the packaged guide, public interface, brief and references. Exclude
   completed recipes and previous trial outputs from its starting context.
   Allow reusable components and ordinary recipe edits. Record the first
   geometry choice and the agent's reason. A copied showcase, per-subject
   engine patch or external geometry script marks that trial as assisted.
3. **Measure progress.** Record build and review time separately, attempts,
   crashes, unsupported controls, external interventions, mesh and joint
   counts, peak memory, export size, LODs, reference discrepancies, contact
   errors and unresolved warnings. Compare the same brief and environment
   across revisions. Keep raw failures in the denominator.
4. **Review independently.** Give another reviewer the brief, unlabelled
   clay turntable, aligned reference views and playback at the intended
   camera distance. Ask which features identify the subject, where weight
   transfers fail and which differences matter to gameplay. Record the
   observations before revealing the construction method. Return concrete
   defects for another pass.
5. **Generalise fixes.** Reduce each failure to a minimal synthetic fixture.
   Classify it as missing capability, wrong default, poor discoverability,
   invalid geometry, motion defect, export loss or reviewer disagreement.
   Retest the original and an unrelated subject after the fix. Keep failure
   cases separate from default authoring inputs.

**Exit tests.** Publish a row for every brief with the source revision, tool
versions, reproducible evidence, assistance used and unresolved findings.
Every case in the claimed support set must have an unassisted build and
independent review of its required actions. Rerun at least one held-out
variant per distinct construction challenge. A single successful demonstration
does not establish general coverage. If a row stays blocked, list it explicitly
in the support matrix and narrow the release claim.

<a id="phase-9"></a>
## Phase 9 · Compatibility, performance and release

**Goal.** Verify that the public interface works from a clean installation
and that a user can reproduce, inspect, edit and ship an asset.

1. **Compatibility matrix.** Exercise old and new recipes, local presets,
   legacy showcases, native cores, custom skeletons and partial drafts.
   Check migration twice for idempotence. Compare old and new transforms,
   weights, socket frames, clip names, contact times and sampled playback.
   Explain intentional changes in the migration guide. Reject lossy
   downgrades with the incompatible feature paths.
2. **Performance.** Profile parse, resolution, field sampling, meshing,
   sculpt replay, skinning, motion, baking and review separately. Run small,
   dense and many-appendage cases with one and multiple workers on named
   hardware. Record cold and warm times, peak memory and output size.
   Agree budgets from phase 1 measurements before optimizing. Compare
   medians across repeated runs. Test maximum resolution, invalid inputs,
   cancellation and useful errors under resource limits.
3. **Cross-runtime checks.** Validate GLB structure, accessor bounds, skin
   weights, bind matrices, axis conventions, units and every requested clip.
   Compare independent playback with the Rust sampler. Exercise the optional
   Blender handoff with an untouched import, a deliberate pivot correction
   and a nonzero motion rebake. Preserve authored metadata or report what
   cannot round trip.
4. **Distribution.** Reconcile the [v0.1.1 release tooling](https://github.com/nsb1014/globberator/tree/v0.1.1)
   with main before relying on the viewer or packaging workflow. Build Linux
   and Windows from the same reviewed revision. Test extracted binaries
   outside the checkout, with spaces in paths and no developer environment
   variables. Verify library discovery, CLI/MCP parity, project-local parts,
   blank construction, animated export and offline preview. Check that
   the standalone viewer starts empty, handles missing WebGL and loads
   both single and multiple LODs. Exclude private assets and benchmark runs.
5. **Documentation and recovery.** Update repository and packaged agent
   guides, generated help, MCP examples, schema reference, diagnostics,
   migration notes and the tested support matrix together. Document optional
   dependencies for review videos, validation and editing. Publish checksums,
   exact source revision and known limitations. Retain prior artifacts and
   demonstrate recovery by replaying an unchanged source recipe on the
   previous compatible version.

**Exit tests.** Download the candidate archives and verify checksums.
Repeat the phase 4 construction task and one phase 8 holdout with the
packaged instructions on each target. Restore an earlier project without
overwriting it. Resolve all blocking regressions or explicitly defer the
affected feature and exclude it from the release claims.

## Verification and handoff between phases

Use the existing [test guide](../tests/README.md) and
[evidence index](creature-evidence/README.md). These baseline commands run
from the repository root. Cargo tests require the Rust toolchain. Install
the pinned Node dependencies for independent playback and Khronos checks.

```sh
npm ci --prefix rust/tools
cargo test --manifest-path rust/Cargo.toml --locked --release -p gb-cli
cargo test --manifest-path rust/Cargo.toml --locked --release -p gb-tools --test library_lock
cargo test --manifest-path rust/Cargo.toml --locked --release -p gb-tools --test gates showcases_pass_hard_gates
cargo test --manifest-path rust/Cargo.toml --locked --release --workspace
```

Run targeted unit tests on each change. Run the full workspace and affected
catalog sweeps before a phase closes. Add independent playback, negative
controls and archive tests to CI as each public interface lands. Keep
expensive cross-platform trials separate from quick edit tests.

| Property | How to decide | Evidence to retain |
| --- | --- | --- |
| Structural correctness | No cycles, dangling bindings, non-finite data or failed required export checks | Resolver diagnostics and validator output |
| Compatibility | Exact IDs, hierarchy and clip selection. Compare numeric outputs using the existing fixture tolerance or a documented calibrated bound | Baseline, maximum delta, units, frame and LOD |
| Geometry and motion | Declared contacts, seams, limits and intended actions survive export | Worst sample and adjacent frames, plus a clean control |
| Reference fidelity | Meet brief-specific tolerances in calibrated views. Review significant unmeasured features separately | Matched views, overlays, confidence and reviewer notes |
| Generality | Build the requested structure using public operations and explain assistance | Starting recipe, edit history, unsupported operations and holdout outcome |
| Performance | Compare with the recorded platform and workload budget | Timings, memory, mesh size and regression explanation |

Before promoting a new heuristic to a blocking gate, demonstrate a known
good case, a deliberately broken pair and a plausible exception. Record
the units, tolerance, source of the threshold and observed false alarms.
For example, coincident geometry may indicate an unwanted fused limb or
an intentionally embedded shoulder. The declared relationship determines
the test. Preserve unresolved warnings in the report even if export passes.

### Reproduce the station boundary

Run this baseline probe in a fresh temporary directory with Python 3 and
the Globberator CLI on PATH. It uses a synthetic joint and sail to isolate
mount behaviour. No showcase assets are required.

```sh
globberator new --template blank --out blank.json
python3 - <<'PY'
import json
from pathlib import Path

recipe = json.loads(Path("blank.json").read_text())
station = dict(id="mid", y=0.63, z=0, w=0.16, h=0.18)
recipe["spine"].insert(1, station)
recipe["rig"]["spine"].insert(1, dict(name="bend", station="mid"))
recipe["parts"] = [{
    "uid": "sail", "part": "prims",
    "mount": {"bind": ["r0", "mid", 1], "theta": 90, "depth": 0.15},
    "params": {
        "chain": [[0, 0, 0], [0, 0.12, 0], [0, 0.22, 0]],
        "shapes": [{"type": "cone", "a": [0, -0.05, 0],
                    "b": [0, 0.22, 0], "r": [0.07, 0.015]}]
    }
}]
recipe["motion"] = dict(locomotion="axial_lateral", include=["swim"])
Path("control.json").write_text(json.dumps(recipe))
station["x"] = 0.35
Path("offset.json").write_text(json.dumps(recipe))
PY
globberator build control.json --out game --lods 3000
for name in control offset; do
  globberator rig resolve "$name.json" > "$name.graph"
  globberator render "$name.json" --views top,side --size 240x180 --out "$name"
done
python3 - <<'PY'
import json
from pathlib import Path

for name in ("control", "offset"):
    graph = json.loads(Path(name + ".graph").read_text())
    print(name, {b["bone"]: b["rest"] for b in graph["bones"]
                 if b["bone"] in ("bend", "sail")})
print("Identical top renders", Path("control/top.png").read_bytes()
      == Path("offset/top.png").read_bytes())
PY
```

At baseline the control exports a swim clip and the two rest positions
match across variants. The top renders are identical. During phase 1
expect a diagnostic on the unsupported input. In phase 2 run the offset
case through the new station representation and assert the joint delta,
the evaluated mount and the changed silhouette independently. Compare
decoded mask pixels for the long-term test so PNG encoder changes cannot
masquerade as a geometric correction.

### First implementation PR

Start with phase 1 items 1 and 2. Pin the current implicit output as the
explicit quadruped control, update intentional callers, then change the
shared default and document migration. Test the CLI, MCP and wrapper with
and without a template flag. Keep geometry algorithms untouched so any
unexpected change is easy to isolate. Follow with unused-field diagnostics
and the sideways-station regression before beginning the frame evaluator.
