# Contact-aware motion, anatomical sliding and corrective skin

Status: proposed. Follow-up to [Weight, soft skin and surface](soft-body-plan.md) (#102–110).
Make each phase a focused PR against the preceding reviewed work. Do not declare a capability
complete merely because its fixtures pass; show that it helps an agent make a better asset.

## Goal and boundaries

From one brief, the agent builds a neutral-clay, game-ready rig and believable baked motion. When
a pose intersects itself, the agent should have tools to distinguish a bad pose from bad weights,
an intended contact from accidental overlap, and a rigid obstruction from compressible tissue.
The engine should be able to propose and bake a bounded correction, not only flag the fault or
force the agent to hand-author every corrective key.

The four deliverables are:

1. **Contact-aware animation baking:** detect body/limb intersections and automatically adjust the
   editable joint trajectory within declared anatomical and contact limits; bake the result.
2. **Soft-tissue displacement:** when one surface presses on another declared soft region, create
   a localized indentation and redistribute tissue around it, driven by the posed contact, not
   by an animal-specific animation rule.
3. **Anatomical sliding:** allow an embedded limb root or intermediate attachment (such as a
   shoulder or thigh) to follow a curved deforming host surface within its permitted travel,
   while preserving a continuous attachment.
4. **Collision-aware corrective shapes:** synthesize localized, reusable corrective deformation
   from a problematic posed surface, including tight bends and intended compression, and bake
   morph weights alongside the motion.

This is an offline, deterministic authoring/baking toolkit. Standard glTF joints, skinning, morph
targets, and animation channels are the deliverable; no custom game-runtime solver, Blender
dependency, physics engine, mandatory model, or animal-specific starter is required. Blender can
still refine the result. The separate phase 9 follow-up may add an optional offline simulation backend but does not change this baseline. No old-recipe compatibility requirement: keep useful existing controls
and consolidate overlap rather than preserve parallel APIs. Fine hair, fur, surface texture and
other detail-pass work are outside scope.

The agent still owns the motion design. Research the load/thrust path, identify the intended
contacts and degrees of freedom, block the skeleton and inspect it before repairing skin. Do not
make a physically implausible flipper stroke look acceptable by moving the belly out of the way.
Gate success is not a substitute for natural motion, silhouette, or the brief.

## What exists, and what must change

| Current tools | Extend rather than duplicate | Missing |
| --- | --- | --- |
| `motion deform --diagnose`, range-of-motion, connections, grounding and playback checks | Region/owner-aware inspection and final exported pose sampling | Useful paired contact data across a clip; distinction between intended and unintended overlap |
| Hinge/ball articulation, `reach`, `hold`, gait support correction, linked joints | Existing kinematics and explicit motion ops | A general collision-aware, temporally coherent trajectory refinement, not just foot planting or secondary-motion avoidance |
| `pads` / `settle`, `loose` coupled patches and contact pushback | Posed skin, masks, bounded spring/deformation controls | Local contact with another moving body region, not only a flat floor or moving a whole lump |
| `slide`, `hold` on moving skin, `surface`, `connect`, `skin` paint/diffusion | Surface anchors and rig ownership | Curved host-relative joint guidance and a deformable embedded attachment |
| `shapes` / `follow`, sculpt masks, morph export | Existing shape channels and authoring/edit loop | Automatically derive corrective shape deltas from contact or bend residuals, with safe composition |

Relevant guides: [start](../rust/docs/start.md), [motion ops and deformation](../rust/docs/motion-ops.md),
[rig controls](../rust/docs/rig-controls.md), [pads](../rust/docs/pads.md),
[loose skin](../rust/docs/loose.md), [shapes](../rust/docs/shapes.md).
Use the current Rust implementations as the baseline, not older plans or the old part library.

## Design contract: one contact representation

Agree on a small common representation before building any solver. Names below express semantics,
not prescribed public JSON syntax. Prefer extending existing recipe structures and commands.
Publish only the additional controls that an agent actually needs.

- A pair describes two **regions/surfaces**, the permitted relationship (clearance, intended
  resting/holding contact, sliding, compression), its active interval where relevant, and an
  optional local mask. Contact intent is about what should happen, not a per-animal exemption.
  Existing `connect`, holds, ground intervals and rig ownership supply as much of this intent as
  possible. A welded seat is expected overlap inside the seam; do not erase all collisions
  between the same pair of parts or between adjacent bones. Detect nonlocal folds of the same
  continuous skin separately. A declared contact is not permission for unlimited penetration.
- Each sampled contact records clip/time, both region IDs and available bone influences,
  stable surface anchors with triangle/barycentric or equivalent rest-space references, posed
  points and normals, depth/gap in metres, validity/confidence, intended relation and active
  tolerances. References must survive normal recipe editing/renaming or become explicitly stale
  when topology changes. Never silently reuse a mesh-specific anchor on a different mesh.
- Distinguish **separation, touching, penetration, allowed displacement and unresolved residual**.
  Closed shells permit inside/outside classification; open sheets use sidedness/distance with
  explicit uncertainty, not fictitious volume. Shared vertices, legitimate welded seams, and
  near-tangent pairs require robust local filtering. Use actual skinned/morphed geometry at the
  sample; rest poses, proxy capsules and dominant-bone guesses alone are not final evidence.
- Build/reuse spatial acceleration by posed surface and frame. Proxies or lower LODs may propose
  candidates quickly; narrow-phase checks of the actual relevant triangles/vertices (including
  triangle crossing where vertices alone miss it) confirm them. Do not cache a posed surface
  across changes to pose, rig, weights, shapes, grounding, LOD, scale or geometry. Bounded
  work, explicit incomplete/approximate coverage, deterministic ordering, useful profiling.
- Run a cheap targeted preview on requested intervals, regions and clips in the fast edit loop.
  A comprehensive selected-export inspection samples all relevant exported keys, midpoints,
  contact boundaries and extra samples around rapid transitions, with final game LODs checked.
  Report actual time/LOD coverage. Sampled results are not a proof of continuous nonintersection.
  Do not make expensive analysis mandatory on every edit.

## Phases

### 1. Shared posed-contact query and agent-facing diagnosis

**Build:** extend the current contact and deformation inspection paths with the shared representation
above. Reuse the posed skin and broad-phase machinery already used by `loose`, holds, pads and
connection measurement (including the #104 memory improvement). Separate contacts that can be
measured confidently from ambiguous cases; preserve exact scale units and distinguish moving
target from moving source. A focused query should answer: what touches what, when, how deeply,
where on the mesh, and which joint or shape most plausibly affects it. Link a finding directly to
the region, time, relevant controls, and cropped before/after preview. Let the agent ask for
a contact strip or normal-speed playback with markers and show the unskinned skeleton independently.

**Evidence:** tiny generated fixtures for clear, tangent, crossing, contained, expected welded
seat, nonlocal same-shell collision, open membrane, and moving contact between keys. Compare
query results against an exhaustive small-mesh reference, including a scaled and turned rig,
simultaneous morphs, nested attachments and different LODs. Prove the same-input fast path is
deterministic and reduced-scope queries cover what they say. No automatic edits yet.

### 2. Bounded collision-aware trajectory refinement (deliverable 1)

**Build:** offer a selectively enabled motion bake/repair operation using the contact query and
existing kinematic solve. It starts with the actual authored/generated clip (after deliberate
pose/travel decisions), solves unwanted penetration by adjusting eligible joints, and uses
declared articulation as hard constraints. Reuse reach/hold and gait support constraints; preserve
joint lengths, locked tracks/axes, permitted joint limits, planted contacts, required holds,
and the authored root path unless the author permits that control to move. Unspecified anatomy
must not be invented as an enforceable limit; explain joints with no declared limit.

Solve a bounded optimization over the affected time window rather than nudging each key
independently. Objectives include clearance, proximity to the intended trajectory and silhouette,
and smoothness of rotation/translation/velocity; maintain loop seam and one-shot endpoints
where required. Permit correction budget, axis/chain selection, target clearance, and explicit
weights or priorities. Use finite iterations and a trust region; reject or reduce steps if another
protected relation worsens. Prefer a small explainable correction over a different performance.
If objectives conflict, show the residual, time, blocking joint/constraint, and alternatives
(pose, geometry, skin or contact intent); do not stretch bones, break a plant, or claim success.
Preserve the original clip and let the agent preview, keep, undo or re-author the candidate.

**Evidence:** recover a deliberately intersecting limb in a non-quadruped rig, a bending/moving
host with a held limb, and a planted gait where the corrected chain must keep its support.
Negative control with no feasible solution (locked joints or insufficient reach), legal
intentional contact and off-ground clip. Compare sampled skeleton and final skinned GLBs:
depth/contact time, corrections vs budget, angular limits, hold/plant error, speed, loop closure
and neighbouring-key jerk; view full clip at actual speed. Verify stable behaviour on a clean
control and no new collision elsewhere in the inspected interval.

### 3. Curved anatomical sliding and continuous attachments (deliverable 3)

**Build:** extend linear `slide` / moving skin anchors with an authored, bounded surface-relative
path or small tangential domain over a host. Attachment orientation is an explicit smooth
local frame (normal/tangent/secondary direction), evaluated on the **moving** host with its
deformation, not fixed in world or rest space. Allow controlling the parameter through tracks,
drivers or the trajectory solver. The root translates/rotates with this frame while descendant
bones retain their constrained degrees of freedom and lengths. Use stable chart/triangle
anchors, continuous tracking and local projection; do not jump across folds, the far side of
a shell or unrelated regions by choosing the nearest point anew at every key. Handle mirrored
frames, degeneracy, bounds and topology invalidation. Guard against dependency cycles (host
skin influenced by its sliding child): use a well-defined host-only driver surface or solve the
coupling explicitly and report unsupported cycles.

For embedded anatomy, sliding a shell into the torso is not enough. Separate the kinematic
pivot from the skin blend. Add a bounded attachment blend region/auxiliary influence where
needed, so the seat stays connected and skin slides smoothly rather than stretching the entire
trunk. Reuse connection/weight controls; maintain continuity across a welded seam and preserve
protected neighbouring joints. This may need the corrective pass in phase 5 for extreme poses,
so report that separately instead of excusing stretch. A straight telescoping plate remains a
simple slide.

**Evidence:** a scapula-like root gliding along a convex deforming rib cage and another joint
such as a thigh or flipper with a different path; no predefined animal skeletons. Include
turning/bending host, mirrored pair, endpoint/extreme pose, unrelated limb nearby, a concave
surface where nearest projection would switch sides, failed/unreachable path, and clean straight
slide. Measure root movement relative to host, lateral drift, frame continuity, bone lengths,
seam opening/stretch, attachment through the entire clip, and per-LOD export motion. Show
skeleton-only and skinned previews.

### 4. Local soft-tissue contact response (deliverable 2)

**Build:** generalize pad-like posed deformation from the ground plane to contact with a moving
rigged region. Let authors identify a receiving region/material compliance, allowed maximum
indentation, falloff and how much tissue can move sideways, using existing masks and pad/loose
controls where practical. A flipper pressing into soft skin creates a local indentation beneath
the actual contact and a smooth surrounding bulge. Choose displacement direction from the
posed surface/contact normal; respect thickness, protected bony regions, fixed seats and nearby
contacts. Work in the final posed frame rather than treating a rest-frame shape delta as
world-up. Propagate the effect spatially across the skin, with optional existing loose-patch
lag for release, without making every contacting surface floppy. Multiple simultaneous patches
must share one bounded solve, not apply duplicate displacements or create new overlaps.

Approximate volume redistribution is the initial target, not a full elastic simulation. Measure
what was removed and displaced in a defined local region, volume where a suitable closed surface
permits it; for open regions use a documented area/displacement proxy and label it as such.
Report residual, max displacement, compression/stretch, inverted triangles, displaced volume
estimate and adjacent contact effects. If indentation would exceed tissue thickness or the
declared budget, return a residual to the trajectory tool instead of silently compressing the
skin to nothing. Use inverse/skinning-aware mapping or another verified bake into the existing
morph representation. Phase 5 completes compact general corrective-shape authoring.

**Evidence:** a moving paddle/flipper presses a belly, a folded limb presses a different soft
torso, plus rigid/no-contact/release controls. An unchanged motion with soft response disabled
must show the difference; test oblique load, tilted and morphing host, two simultaneous
pressures, a protected seat, too-deep pressure, and contact while off the ground. Visual
review at onset/peak/release and normal play. Verify actual indentation, localized bulge,
bounded volume/proxy error, no excessive displacement on unrelated regions, no new fold
inversions, preservation of intended contact through export and scale/LOD changes. State the
measured tolerances and why they are useful for the fixture; no universal magic depth.

### 5. Automatic localized corrective shapes (deliverable 4)

**Build:** extend `motion deform --diagnose` and `shapes` so a selected problematic pose,
contact or interval can produce a localized **editable corrective candidate**, rather than
only report a stretch or point the agent at a weight brush. Generate a smooth displacement
on the posed mesh using phase 1 contact data and/or strain around a bad bend; preserve masks,
seats, important features, and constraints from phase 4. Decide if the issue is better
addressed by motion, pivots or weights first; do not use a shape to hide incorrect limb use.
Map desired posed deltas back to the source mesh with the actual skinning transforms (including
a diagnostic for ill-conditioned inverses) and validate the reposed result. A successful local
corrective should remove the offending penetration or compression without adding worse
stretch, cracks or collision elsewhere.

Use existing shape and morph serialization, not a custom runtime extension. Synthesize a
small bounded basis from representative contact/bend poses, with local rest-space deltas and
smooth weights over the interval; reuse near-identical corrections across keys where error
permits. Support explicit clip/time/contact-driven weights and optionally an existing
`follow`/driver for a repeatable pose-dependent shape. A bend alone is not a reliable trigger
for every collision: two identical joint angles may have different neighbouring contacts, so
bake clip-specific weights when needed. Account for current explicit, follow, pad and loose
deformation together; prevent double correction. Preserve the original recipe/clip and give the
agent a candidate that can be inspected, modified, accepted and undone. Cap target count, data
size and fitting work; report approximation error and cost rather than emit a morph per
vertex per key. If no compact correction fits, say so and leave editability intact.

**Evidence:** generate usable correctives starting from a bent knee/elbow and a contact-driven
compression on a different anatomy; the same bend without contact is an unaffected control.
Test interpolation between representative poses, two overlapping corrections with existing
shape channels, altered clip timing/loop, remeshed LODs, protected regions and fit failure.
Compare actual reimported deformation before/after: depth, strain, silhouette, weight mix,
affected region, unrelated motion, morph count/size and playback. Verify each LOD at keys and
midpoints; cross-check standard GLB playback independently using the existing Three.js tools.
No runtime solver or required hand fitting.

### 6. Compose and ship the agent-first workflow

**Build:** define a single, explicit dependency order for these features in the current bake.
Start from authored rig/clip and authored shapes; evaluate host frames, sliding attachments and
kinematics together with hold/linked constraints. Evaluate downstream bends/driven shapes,
secondary motion, pads and contact response on the resulting poses. Recheck the updated contact
surface before the final corrective solve. Because corrections can move a held point, or a sliding
root can change forces and contact, iterate affected constraints/shape solves within a small
budget or explicitly diagnose a conflicting combination. Do not represent a pre-deformation
hold report as final. All final tests/reports use the exact delivered clip, final posed geometry
and exported bytes; reconcile contact, hold, weld and grounded measurements with the corrected
version. Document any deliberately unsupported combinations (e.g. extreme self-contact,
unstable multi-body coupling) and surface useful fallback controls. No globally enabling
invasive corrections merely to make checks green.

Use a small number of tools and discoverable guides, not a checklist for every possible
species. In the ordinary loop: make an edit, request a scoped unchecked preview, inspect it,
try another, keep a promising edit and run full checks on that version; repeat until the
agent cannot materially improve the brief. Reuse `try`, `keep`, existing diagnostics and the
built-in video renderer. Report what changed and why in plain language plus compact structured
data. No mandatory A/B pass after every edit; comparisons are available as needed. Keep agent
artifacts, recipes, source/reference records and rendered GLBs/videos in project-local work
outside the repository. Commit small procedural test fixtures, not creature binaries.

**Integrated evidence:** use an unchanged trial-style recipe across the tool changes to isolate
the benefit; also apply the tools to at least two unlike body plans and a new brief (not solely
the walrus) to demonstrate that the agent can discover and combine them without hand fitting.
Include a difficult deliberate contact, a free moving clip, a planted or sliding motion, and
a clean control. Compare skeleton, rest form, motion and skinned contact at key moments and
normal playback speed. Judge results against the brief and anatomy: natural pivot/propulsion,
weight transfer, continuous attachment, plausible soft deformation, no obvious damage, and
ability to adjust the animation independently of the shape. Include measured before/after edit
latency, full bake/check time, peak memory, sample coverage, triangle/morph count and GLB size
on the same machine/input. Profile the hot path and keep scoped previews cheap; report any
quality/performance tradeoff. No model-specific requirement, no arbitrary number of iterations,
no claim that passing the checks alone is a game-ready result.

### 7. Repository cleanup and workflow consolidation (after engine work)

This is the final implementation phase of the contact/deformation work, **after phases 1–6 are complete and their reviewed
changes are integrated**. The same engineering team is responsible for the cleanup. Do not
start a competing refactor while the contact, rig and deformation tools are being implemented.
Split cleanup into reviewable commits or PRs if necessary, but finish all six items below.
This is a deletion/consolidation task, not an invitation to rewrite the working engine or
move obsolete material into another folder in this checkout.

The audit at `242b51a` found 804 tracked files totaling 31.6 MB of uncompressed content.
The old pose sheets and historical creature evidence alone accounted for 25.5 MB (81%).
These numbers describe the checked-out tree, not Git history or build artifacts. Re-measure
on the integrated head before cleanup and after it; do not rewrite Git history.

#### 7.1 Delete the legacy animation catalog

- **Remove the whole `rust/library/animations/` collection from the repository**: all 348
  rendered pose sheets, the old offline index, generated manifest, six deck files, checklist
  and review notes. Delete the obsolete library lock and root/library documentation once
  no current feature needs them. No archive subdirectory, replacement binary collection,
  Git LFS, separate required repository, or new download step. Historical revisions are
  already in Git. Do not substitute a different built-in creature library.
- Keep the actual native motion generators, authored clips, gait/pose/driver tools, project-local
  clip reuse and generic rig capability discovery. At present `gb-tools/src/animations.rs`
  guesses archetypes from old part names and UID substrings (e.g. hoof, feather and bat),
  loads the decks even to list native actions, and `animations bake` selects native clip names
  rather than playing a recorded motion asset. Consolidate discovery around the resolved
  rig's capabilities and explicit authored motion, not animal names or library filenames.
  Provide a compact action list with supported/provisional/blocked status and actionable
  prerequisites; native clip selection and bake must work without any catalog.
- Remove the catalog-only bindings, schema and validation, CLI/MCP options, lock test and
  packaging/benchmark dependencies. Update guides and tests to use direct motion discovery and
  normal recipe builds. Decouple viewer/install home discovery from `library/animations`
  (currently `gb-tools/src/library.rs` and `preview.rs`). If packaging still exists, package
  only the actually required files and licenses. A fresh CLI/checkout must work without the
  old library or its environment variables.

#### 7.2 Delete historical generated evidence and retire obsolete plans/harnesses

- **Delete `docs/creature-evidence/` in full**, including its committed GLB, MP4s, images,
  generated results, compressed catalog and old acceptance reports. No copied archive inside
  the repo, no new persistent GLBs or render artifacts. Preserve useful still-relevant tests
  as small procedural inputs and assertions, not as the generated results. Prior evidence can
  be read from its existing Git revision when needed.
- **Remove the remaining full showcase recipes as well.** The supposedly removed beagle,
  moth and ray still exist as six `*.recipe.json` / `*.study.json` files under
  `rust/crates/gb-tools/tests/fixtures/creatures/` (and the legacy quadruped recipe is still
  exposed through `ops::legacy_quadruped_fixture`). These are openly searchable whole-animal
  constructions, not just tiny regression inputs. Replace the former showcase-based tests
  with compact current-schema procedural fixtures that isolate each useful invariant:
  e.g. paired limb mounting and shoulder seam/strain, membrane and articulated thin parts,
  paired fin/body joins, playback/loop/LOD parity and deliberate negative controls. Preserve
  the actual positive and negative assertions in `gates.rs` and other live tests, and remove
  obsolete version-parity cases from `compatibility_v9.rs`. Audit all code, scripts and docs
  for these fixture paths and the legacy quadruped helper, replacing full-creature dependencies
  with minimal purpose-built fixtures before deleting the recipes/studies and old helper.
  Do not move or rename the showcases elsewhere in the checkout, embed their full recipes as
  Rust literals, or publish them through help/describe/MCP as examples. Prior creatures remain
  accessible in Git history. During phases 1–6 existing fixtures may still be used as regression
  controls; they must not become the basis for new creature construction or the sole evidence
  for a new capability. Fresh briefs start from blank and need independent generalization.
- Remove superseded construction roadmap, phase-evidence documents, implementation/follow-up
  plans, historical model-pinned benchmark configuration and associated workflow scripts.
  First transfer any still-current design rationale or genuinely useful operating instruction
  into the one relevant current guide or source comment; don't retain overlapping versions.
  In particular, the old `docs/benchmarks` frozen/model-pinned series is retired, not
  re-frozen or reactivated. Remove its active CLI harness (`gb-tools/src/benchmark.rs`),
  runner-specific tests, and phase 1–9 evidence scripts that only reproduce old results.
  Retain or extract any general-purpose diagnostic, real export regression control, or useful
  profiler/package smoke independent of that historical series. Do not delete valid tests of
  current behavior simply because they originated in an older phase.
- Update repository navigation, AGENTS.md (including its frozen-evidence instructions), and
  packaging/tests so they no longer instruct agents to rely on the removed records. Historical
  PRs and commits suffice as the archive; no mandatory historical benchmark or model pin.

#### 7.3 Remove stale dependencies and make optional tooling truly optional

- Audit every workspace manifest and actual import/usage graph. The audit found
  `gb-parts/Cargo.toml` declaring `nalgebra 0.26` and `flate2` with no uses in that crate's
  source, and workspace `glam` declared without a consuming member or lock entry. Remove
  unused direct and workspace declarations, resolve and commit the updated lock.
  `mikktspace` currently pulls `nalgebra 0.26.2` transitively for tangent generation: check
  whether a lighter maintained configuration/replacement is available and equivalent before
  changing it; do not remove required tangent generation or claim that nalgebra disappears
  simply because its direct declaration does. Keep required math, compression, PNG, hashing,
  and other live dependencies.
- Separate native authoring dependencies (Rust/Cargo for a source checkout, FFmpeg for video)
  from optional independent GLB validation/Three.js testing, optional browser preview bundling,
  and optional Blender handoff/detail tools. Keep Khronos and headless Three.js parity as useful
  independent checks, not mandatory viewer/runtime dependencies. Make setup commands explicit
  and scoped. The Python `glb compare`/handoff and Blender audit actually use different imports;
  isolate SciPy-heavy audit/strain tooling and other optional extras from the basic handoff and
  core engine rather than deleting a live feature or requiring Blender for Rust.
- Verify a clean build and direct binary/MCP use, and the optional Blender handoff, viewer and
  validation entry points independently. Report remaining dependencies and why they are needed.

#### 7.4 Retire legacy recipe compatibility

- Replace the misleading `globberator3js.recipe` identity with the current standalone
  Globberator format. Keep **one current recipe model and frame evaluator**. Remove the
  permissive version-1 parser/ignored-fields behavior, version-1-only spine and mount
  branches, `migrate --to 1|2`, downgrade/legacy parity policy, and associated CLI/MCP/guide
  surface. Do not quietly reinterpret an old-format recipe as the new one; reject obsolete
  formats with a clear message. No backward-compatibility requirement.
- Convert small useful fixtures to the current schema and preserve the geometry, mount,
  symmetry, kinematic, skinning and motion invariants they test. Remove tests whose sole
  purpose is preserving obsolete output, old-format downgrade or frozen exact hashes;
  retain deterministic behavior and exact-version delivery tests for the **current**
  engine. Audit internal references to old catalog/generator names and obsolete route
  assumptions, but keep general procedural body/part generators and live action tools that
  are useful on new anatomy. Make this conversion after the engine changes so that cleanup
  does not risk invalidating their in-flight fixtures.

#### 7.5 One agent workflow and one version/delivery model

- Use `try` → fast preview/self-review → `keep` → `kept` → full checks/exact checked
  export as the single public iteration workflow. `run init/candidate/accept/reject/status/finish`
  is a competing version system; remove it once any unique useful capabilities are integrated
  into the current path. Migrate reference locks/comparisons, local project standards and
  promotion of a checked artifact, final built-in normal-speed video and delivery manifest
  into the canonical workflow. Preserve byte-accurate restore/reject, pending background
  checks, exact artifact identity, invalidation and project-local storage/reuse. Do not
  create a third runner or enforce blind comparisons on each edit.
- Keep low-level build/render/video/recipe edit commands as composable tools, not alternative
  prescribed workflows. Consolidate redundant command/MCP entries and capability descriptions.
  Make the main README quickstart use `try` rather than manually applying and rendering
  each change. An agent should need one concise entry guide and targeted tool help, not the
  entire command list and all historical instructions in context before building.
- Measure cold setup, normal edit/preview, kept-version check, final delivery, and
  reference/preset reuse before and after on unchanged supported recipes. Verify that
  deleting the old runner doesn't lose a genuinely used ability or make agent iteration slower.

#### 7.6 Consolidate documentation and verify the lean checkout

- Keep a short root README/AGENTS.md, the current architecture and active plan, and the
  discoverable task reference under `rust/docs/` read via `guide`. One authoritative
  explanation per operation. Keep advanced reference sections available on demand, not in
  mandatory onboarding context. Remove dead links, old commands, stale part names, version and
  model pins, conflicting test instructions and repeated workflow descriptions. Keep research
  and animation design, skeleton-first diagnosis, optional Blender/detail path, and the
  quality plateau/full checked-export rule. Keep all new engine tools documented.
- Update `guide.rs`, CLI help/MCP schema, viewer/packaging scripts, launcher instructions,
  and tests with the new paths. Audit docs and source for references to removed files,
  library asset IDs, historical benchmark rules and command names. Validate relevant guide
  links and runnable examples; do not leave two incomplete supported installations.
- Final acceptance: all four engine capabilities remain usable as integrated in phase 6;
  the full current test suite passes; an agent can start from a blank recipe, discover native
  motion from its own rig, iterate quickly, keep/verify a version, play the GLB and produce the
  review MP4 on a clean checkout without the deleted catalog/evidence and without Blender
  or a browser. Test optional Blender and independent GLB playback separately. Report tracked
  files/bytes removed, dependency changes, command/doc simplifications, timings and test results.
  Record actual unresolved limitations. Generated assets and evidence for these tests stay
  outside the repository. The cleanup is complete only when the obsolete trees are gone and
  the retained workflow is coherent, not just when old files are hidden from the README.

## PR review and completion

- Link every implementation PR to this plan and identify which deliverable it advances.
  Include actual baseline/head, relevant source changes, positive and negative tests, timing
  for expensive paths, demonstration results and limitations. Ask for feedback on each phase
  before depending on it; updates should address or refute concrete findings with evidence.
- Preserve a clear difference between a useful partial implementation, measured support on
  fixtures, and general support. Show numerical evidence of contact/deformation on exported
  geometry, and visual evidence of animation. Use targeted test runs during review and the
  full integrated suite before completion; do not add unnecessary new gates where warnings,
  diagnosis and optional repair give agents more useful control.
- Engine completion (phases 1–6) means all four tools are implemented and usable together on the supported cases,
  with negative/clean controls passing and a plausible end-to-end neutral-clay result. Explicit
  residuals are acceptable for infeasible poses; generalized continuous collision-free or
  exact volume-preserving simulation is not claimed. Record unresolved cases separately, not
  as passes. Revisit the next trial output to determine whether the change actually improved
  agent performance.


## Phase 8: Agent-facing capability discovery and targeted help (before physics)

**Ordering:** phases 1–7 landed in #112–130 (main `d3cd522`, matching the reviewed
stack). Improve discovery on that implementation before adding physics in phase 9.
This is a focused tooling/documentation PR (or small series), not another modeling
workflow, a new rule set, or a change to existing geometry/animation algorithms.

### 8.1 One compact capability index

The merged engine already has 52 task guides, 26 MCP tool groups, `describe` views
and a complete CLI usage listing. Preserve that coverage. The current entry points
are useful when an agent knows the tool name, but the full help is about 13,000
characters and `guide WORDS` is a literal all-words-in-one-section search. An agent
describing a visual problem may miss the capability that solves it.

- Add a concise discovery entry point (for example `globberator find "collapsed
  shoulder"`), available through the CLI and MCP. With no query, show a short
  task-oriented index; with a query, rank a small number of relevant capabilities.
  Include synonyms and problem-oriented vocabulary as well as canonical names.
  Match both exact actions and plain-language descriptions. Use local deterministic
  search/ranking, no model, network, vector database, or heavy new dependency.
- Index individual actions, not just broad families. Each entry identifies the
  goal/problem, exact command/action, use case and limitations, required input
  kind (recipe, GLB, reference, etc.), optional setup, output/artifact, whether it
  reads or writes, rough cost class, and a link to the exact guide section.
  Return a compact human-readable view and structured data on request/through MCP.
  Default to a few top matches; allow expansion or filtering by task/input kind.
  No need to read all guides before making a change.
- Make the distinction between measuring, editing, optional repair and final
  verification visible. For example, a collapsed joint should point to
  `rig pose` / `motion deform --diagnose` before proposing `motion mend --form`;
  an intersecting limb should point to `motion touch`, bounded `motion clear`,
  and local tissue/shape controls as applicable. Foot slip, inaccurate silhouette,
  a buried attachment, loop discontinuity and slow preview should likewise lead
  to the relevant existing tools, not generic advice or animal-specific fixes.
  Preserve routes to `describe --generators`, `describe --examples`, `motion list`,
  `check --list`, project-local presets and optional Blender/detail work.
  A capability listing describes what is available, not what will pass or look good.
- Keep the existing task guides and precise sections as the deeper explanation.
  Return a minimal working invocation with placeholders and a compact example
  where useful; don't duplicate long schema/recipe text. Show units, prerequisites,
  defaults, expected report/artifact and meaningful failure/next-action information
  in targeted help. Do not add full creature recipes or resurrect the library.

### 8.2 Targeted help and shared CLI/MCP metadata

- Add focused help for a command or subcommand (e.g. `globberator help motion mend`
  or `globberator motion mend --help`) that returns only the applicable options,
  valid values, required arguments and one concise invocation. It must not open
  a recipe, build geometry or run checks. Keep full `help` available on request.
- Consolidate the public action metadata behind the capability index, CLI help,
  accepted argument validation, and MCP descriptions/schemas. Prefer extending
  the existing metadata/dispatcher over a broad rewrite. Generate or validate
  these views from one authoritative action definition so new tools cannot be
  available in one interface but invisible in another. For grouped MCP tools,
  make action-specific arguments and required inputs clear (including real enums
  where appropriate); split an action into a small tool only if that materially
  reduces ambiguity/context cost. Do not register dozens of duplicate aliases
  as separate tools. Keep exact command names and useful existing low-level
  operations. Explicitly identify intentional CLI-only operations such as a
  persistent watch process or human-only override and developer-only parity sampling.
- Update the concise entry guide and package quickstart to lead an unfamiliar
  agent to discovery and targeted help. Keep `guide TOPIC#SECTION` and existing
  working `describe`/recipe format. The existing fast edit → look → edit → keep
  path and optional expensive operations remain unchanged. No new mandatory
  stage, check, metadata field in an asset recipe, or install requirement.

### 8.3 Acceptance

- Inventory all currently supported public actions, including subcommands, against
  the CLI dispatch and MCP action schemas. Verify every action is searchable,
  relevant guide links resolve, action-specific help names all accepted public
  arguments and examples invoke real commands. Verify a representative real CLI
  and MCP call for each changed route; test invalid action/option handling and
  intentional exclusions. Preserve existing checks and exact delivery semantics.
- Compare discovery against the current help/guide baseline with a small fixed
  set of problem statements rather than a costly full-agent creature benchmark.
  Include unfamiliar wording across modeling, fitting, rigging, motion, deformation,
  reference comparison, rapid iteration and delivery (e.g. shoulder goes flat,
  feet drift in stance, flipper intersects body, silhouette differs, mesh tears,
  need to inspect a joint or recover a kept version). Record whether the right
  actionable tool appears in the top few results, misleading results, returned
  text size and latency. Include exact action names, synonyms, ambiguous queries,
  unknown queries and queries for tools with optional dependencies.
- A fresh agent should be able to find a relevant tool and valid invocation with
  one discovery call and at most one focused help/guide lookup for these cases.
  Compare response bytes or measured token counts to loading all help/guide text;
  show improvement without concealing limitations. Verify installed binary and
  source launcher behave consistently, MCP discovery returns equivalent usable
  answers, and ordinary preview/animation speed is unchanged. No committed GLBs,
  new model pins, mandatory benchmark, or new gate.
- Land this before the optional physics implementation so each new physics
  analysis/baking capability is indexed through the same mechanism, not a second
  bespoke tool catalogue.

## Separate follow-up implementation (phase 9): physics-assisted animation and tissues

**Ordering:** complete and integrate phases 1–8 first. This follow-up is not a prerequisite
for their acceptance, not a replacement for their existing bounded kinematic/deformation
tools, and not a reason to delay cleanup. Land it in focused independently reviewable PRs.
The user wants established simulation methods rather than new animal-specific animation rules.

### Interfaces worth preparing in phases 1–6

Use the current engine work to avoid duplicating the model later. In phase 1 keep contact
samples, intent, normals, region/anchor identity, scale, and confidence reusable by a dynamics
backend. Distinguish geometric depth from load; a depth alone does not measure force. In phase
2 preserve joint-axis/limit, active hold/support, root/track-lock and motion timing interfaces
as reusable constraints. In phase 3 expose continuous attachment frames and permitted travel
so a moving collision/tissue proxy can follow the same rig. In phase 4 use a single optional
region-local physical material/compliance record shared by contact response and the future
simulation (see below); initially consume only the parameters the existing solver supports.
In phase 5 retain the localized editable morph bake and approximation diagnostics as the
common output path. In phase 6 record solver inputs, resolved material assignments, unit scale,
contact/constraint state and revision provenance for exact candidate invalidation. Make these
small, useful extensions where the relevant code is already being changed; do not reopen
completed work merely to add speculative abstractions. No simulation dependency, force solver,
mass-property preprocessing or new gate is required for phases 1–8.

### 9.1 Established dynamics backend and physical description

Start with a small proof of integration, not a new physics engine. Evaluate the native Rust
[Rapier rigid-body and joint solver](https://rapier.rs/docs/user_guides/rust/rigid_bodies/)
(including [mass properties](https://www.rapier.rs/docs/user_guides/rust/collider_mass_properties/))
as the natural initial candidate; compare its constraint/contact behavior with the established
[MuJoCo dynamics formulation](https://mujoco.readthedocs.io/en/stable/computation.html)
where inverse dynamics or articulated tracking needs it. Choose one supported backend after
a reproducible prototype, accounting for licence, determinism, CPU runtime, dependency size,
supported joint/motor types and build/install cost. Do not require the user to install both,
link another Globberator repository or run a separate game engine. This is an optional
offline baker, not a default runtime or a second authoring workflow.

Derive low-cost, bone-aligned collision/mass proxies from the authored rig and geometry,
including embedded limbs and separate moving objects. Inspect and override their fit. Resolve
segment mass, centre of mass, inertia tensor and joint frames in consistent SI units, from
density/volume or explicit author-supplied masses; account for shared/overlapping volume so
it is not counted twice. Open meshes require declared thickness or other explicit mass
approximation. Distinguish uncertain estimates from measurements, preserve protected
attachments and report unsupported joint models instead of simplifying them silently.
Do not derive physics from visual clay color or part names. Use fixed internal time steps,
bounded substeps/iterations, reproducible configuration and stable ordering. Reuse phase 1
actual posed-mesh measurements to validate proxy approximations and final output.

### 9.2 Physical material presets (independent of appearance)

Define a small set of tunable, scale-aware *physical* presets, applicable by region/mask and
independent of surface shading, mesh generator or species:

| Initial preset | Behavior to approximate |
| --- | --- |
| Rigid bone / shell | High stiffness; carries load and maintains shape; nearly no local compression |
| Cartilage / flexible support | Bends under load; recovers form; bounded flex and damping |
| Muscle | Directional elastic stretch with optional authored contraction along fibers; approximate volume preservation |
| Fat / soft tissue | Compliant indentation, lateral displacement, damped recovery and inertia |
| Skin / membrane | Thin tensile layer; resists stretch, bends freely, optionally directional elasticity; explicit thickness |
| Generic elastic / loose material | Tunable springlike stretch, bending and damping for forms not covered above |

Map presets to density, stiffness/compliance (stretch, shear, bending and bulk/volume as
applicable), damping, thickness, allowed strain and surface friction/restitution. Document
units and identify calibrated values versus illustrative starting defaults; materials are
not literal biological tissue models without measurement. Allow unrestricted custom values
within physically valid ranges and blend neighboring local assignments smoothly. Keep
rigid/supporting tissue and soft skin layers distinguishable; no duplicated mass, no
automatic classification by anatomy name, no material required for ordinary clay previews.
Presets should be discoverable in tool help, not a new part library or complete creature
recipe. First demonstrate rigid versus compliant response; add the richer tissue
behaviors only when their controlled tests support them.

For localized deformable tissue, reuse the phase-4 contact patches and phase-5 morph
baking. Evaluate the backend's deformable support or an established compliant
[XPBD constraint approach](https://mmacklin.com/xpbd.pdf) with coarse local simulation
meshes, attachment/bending/strain and approximate volume constraints. Calibrate response
against small analytic or independently sampled controls; do not infer real tissue stiffness
from mesh resolution or simulation iteration count. Avoid whole dense-mesh simulation on
each preview. Preserve attachment and thickness, transfer equal-and-opposite interface
forces where dynamic coupling is enabled, and explicitly report one-way approximations
when not. Bake localized displacement through the existing corrective-shape path, including
errors due to skinning, reduction and limited morph basis size.

### 9.3 Motion tracking, environmental forces and bake

Follow the established reference-motion approach to physics-based character animation:
use the agent's authored pose sequence (or a researched/reference trajectory) as a desired
performance, with controllable joint motors/torques, contact constraints and tracking
objectives. [DeepMimic](https://www.cs.ubc.ca/~van/papers/2018-TOG-deepMimic/index.html)
demonstrates the broader principle of combining motion targets with simulated dynamics;
do not require its reinforcement-learning training process. Start with bounded
deterministic pose tracking/inverse-dynamics or trajectory refinement using existing phase-2
controls. Simulation by itself does not invent correct walking, swimming or flying.

Provide an optional analysis of loads, centre-of-mass transfer, support impulses, contact
forces, momentum, joint effort, slip and trajectory tracking. Expose useful annotated
skeleton/force-path previews and concise residual reports. Then allow the agent to bake a
candidate that improves those quantities within authored joint/track, path, timing and
hold/plant limits. A pinned root or kinematic driver supplies external energy/forces:
report it as such and distinguish that assisted simulation from freely balanced motion.
Do not just teleport the model to every reference key and call it realistic. Report
infeasible targets/required external force rather than silently loosening limits,
distorting anatomy or changing intended performance.

Use gravity, contact friction and restitution first. For aquatic/aerial motion add optional
environment/medium properties and tractable local buoyancy/drag or lift approximations
based on actual geometry, velocity and orientation. Clearly disclose approximation limits;
no full computational fluid dynamics or universal swimming/flying controller. Verify that
propulsion/contact and free-motion clips use the correct environment, and don't impose
grounded behavior on all assets.

Export corrected local joint and root tracks and compact morph weights to the normal
standard GLB, preserving loops (including periodic dynamic state, not merely identical
endpoint keys), one-shot settling, key interpolation, contacts and every intended LOD.
Allow editable original tracks and generated candidates; preview and keep/undo through
the canonical workflow. Reconcile collision repairs, sliding, hold constraints and soft
response without applying the same correction twice. Final checks operate on actual
exported skin and motion, not simulator proxies.

### 9.4 Progressive fidelity and acceptance

- Keep ordinary authoring and unchecked previews as fast as today; physics is an explicit
  optional operation on a selected clip, interval, chain, region or whole asset. Offer
  cheap proxy/short-interval evaluation and a higher-accuracy bake with stated settings
  and cost. An agent may skip intermediate refinements or request a full bake directly.
  No mandatory staged realism checklist, model-specific workflow, additional hard gate
  or new runtime dependency for standard GLB playback.
- Demonstrate a held/grounded articulated rig transferring weight, a freely moving
  spring/pendulum with mass and damping controls, rigid versus soft contact under the
  same load, a bending membrane, and an unlike aquatic or aerial body plan with
  environmental forces enabled versus disabled. Include analytic conservation/free-fall
  or pendulum controls, friction/slip expectations, material/scale/time-step convergence,
  constrained infeasible motion, overlapping contacts and an unchanged no-physics
  export. No binary fixtures or resurrected showcases.
- Compare the same intended motion before/after; show natural speed and views as well
  as joint, contact, mass/load and deformation metrics. Use real final posed GLBs,
  independent playback, loop closure, protected attachment/ground/hold checks, and
  verify that simulation did not introduce new clipping or excessive stretch.
  Include multiple unlike briefs and a clean control; measure actual physical residuals
  and separately judge naturalness. Do not claim hyper-realistic biological motion
  solely from passing numerical tests or using named material presets.
- Profile cold setup, default edit/preview with simulation off, scoped physics preview,
  full bake, peak memory and export/morph size on identical hardware/input. Measure
  convergence against a smaller time step or higher-resolution proxy and make the
  quality/cost tradeoff visible. Integrate only methods that improve agent iteration
  or the kept result; leave full biomechanical muscle activation, detailed anatomy
  simulation, learned policies, CFD and runtime dynamics explicitly out of scope.
  Keep the documentation lean with a targeted guide entry and compact CLI/MCP help.

Completion of phase 9 is a useful optional offline physics-assisted motion and tissue
bake, not a claim that any arbitrary creature's natural motion can be simulated from
geometry alone. It remains possible to build, animate, review and deliver without it.

### 9.5 Post-physics workflow optimization (before phase 10)

After the combined physics implementation is reviewed and integrated, make a focused
optimization pass across the entire agent-first modeling workflow. The goals, in order
of practical importance, are fast edit-to-visible-result iteration, the capability to
author lifelike organic animals and other rigged assets, and concise, discoverable
agent-facing documentation and controls. This is not a purge or a requirement to prove
that every optional feature earns its keep in a benchmark. Retain useful expressive
mechanisms, including specialist tools not used by every brief.

**Iteration speed.** Profile the normal agent path from edit through unchecked preview,
visual self-review, keep and exact checked export on representative simple and complex
recipes. Measure cold/warm setup, actual wall time and peak memory, not just isolated
solver calls. Identify repeated parsing, assembly, meshing/skinning, per-frame work,
rendering, unnecessary subprocesses and redundant diagnostics. Reuse valid intermediate
results where the change cannot affect them; cache/invalidate by relevant geometry,
rig, motion, settings and references, never by stale preview identity. Offer cheap
scoped geometry/pose/motion previews, meaningful time/view/region selections and
compact visual feedback; preserve the actual exported result separately. Keep expensive
analysis, full validation and physics refinement explicit and optional during iteration.
Do not sacrifice final mesh, rig, animation or independent export verification for
preview speed. A check-free preview must still be honestly marked as unchecked.

**Lifelike capability.** Walk through the tools as an agent building an unseen organic
asset from one brief. Check whether the system actually permits accurate silhouette,
proportions, organic joins and continuous skin, neutral bind and anatomical joint
movement, shape/volume retention under bending, coordinated full-body motion and
expressive, natural-speed animation. Inspect a small, diverse set of freshly authored
off-repository examples and focused poses; use visuals and actionable diagnostics to
locate missing controls or needless friction. Distinguish geometry, rig/weights, motion
and tissue behavior rather than applying generic numeric gates or species-specific
fixes. Prioritize shared tissue/attachment and deformation quality over further fluid
fidelity. The tools should make good results achievable and quick to improve, not
restrict every agent to canned motion or claim naturalness from validation alone.
Move the stock-gait decision into the optimization pass below; leave landmark fitting to phase 10. Do not require every
tool to demonstrate value across every creature, create a large permanent benchmark
or reintroduce showcase files and catalogs.

**Tools, not process constraints.** Prefer composable, directly callable primitives and
optional convenience actions with clear inputs, outputs, and useful failure diagnostics.
Agents may select, skip, reorder, combine or automate these operations as suits the
asset, and should be able to go directly from an authored change to a useful view.
Do not enforce a prescribed sequence of intermediate checks, compulsory research or
planning artifacts, repeated approvals, mandatory physics, or forced use of a
particular helper when a faster authoring route is equally valid. Keep only genuine
output correctness/safety requirements on the final checked export; optional diagnostic
warnings should explain and guide, not prevent experimentation. Judge new workflow
changes by whether they reduce time to the desired result or expand expressive
capability, rather than compliance with a preferred process. Remove procedural
friction even if a capable agent could work around it.

**Agent usability and repository maintenance.** Audit entry instructions, task guides,
CLI/MCP discovery, command options and diagnostics together. A fresh agent should be
able to locate a capability by the problem it is solving, obtain a minimal usable
example with units and side effects, see the result quickly, and know the next edit
without loading the whole repository. Keep shared machine-readable action definitions
as the source of truth; use concise task-oriented guides with links for details,
not duplicated rules or mandatory checklists. Prefer consistent naming, defaults
and input/output formats for related actions. Consolidate truly redundant or dead
paths where it simplifies use; don't delete a capable low-level operation merely
because it is infrequently used or difficult to benchmark. Remove obsolete docs,
unreferenced dependencies, stale legacy routes and redundant generated artifacts,
while retaining meaningful procedural regression coverage. Document known limitations and practical diagnostics. Correct order-dependent overlapping
soft-area fits in the engine where feasible, preserving physical caps and causal loading;
reversing unrelated area order should not change the resulting skin. Do not require agents
to learn an area-order workaround.

Use a bounded pre/post profile on matched inputs and a few small fresh-brief
walkthroughs to validate the highest-impact changes. Report the measured speed,
the observed capability gains or limitations, and whether agent discovery/use is
simpler. Avoid an elaborate scorecard for each command; do not add a new required
stage, model pin, backward-compatibility route, runtime dependency, or binary
fixture. Keep the ordinary workflow edit → fast preview → self-review → iterate;
when the result is ready, run full checks on the exact kept export, then return to
iteration if needed. Land focused optimization fixes separately from phase 9's
integration so any remaining physics review does not block design work, and start
phase 10 from the integrated optimized tree.

### Repository alignment: three core objectives (Dec 25 audit)

Globberator exists to accelerate AI-first construction of animation-ready organic
assets. An excellent neutral-clay asset is the intended result: convincing anatomy,
a continuous and deformation-friendly surface, intentional editable rig and natural
motion, with a portable handoff for optional detailing. A valid GLB or passing gate
alone is not sufficient; a cinematic fur/material/effects render is not required of
the clay workflow. Agents may choose other tools for finishing. Preserve useful
specialist capabilities without adding forced workflow steps or requiring every
feature to justify itself through a separate benchmark.

The source audit of main `ded7c9e` and pending changes found a strong underlying
construction, motion and export architecture. Address concrete gaps rather than
undertaking a general engine rewrite:

- **Anatomy and deformation.** Generalize optional proportion measurements beyond
  Z-aligned trunks and named fore/hind roles, including arbitrary named regions,
  axes and bone-pair baselines. Make rest geometry, attachment placement and
  weighting easier to distinguish visually; expose resolved trunk endpoint/cap
  information rather than assume a rounded protrusion always comes from caps.
  Evaluate close-limb skin ownership before changing proximity/connected defaults.
  Improve expressive eyes, eyelids, lips and jaw with existing hinges, drivers,
  local shapes and morph tools; use fresh reference controls before adding new
  primitives. Keep anatomy and reference checks optional unless explicitly required
  by the brief. Fine hair, pores and production textures are detail-pass work.
- **Motion authoring.** Complete a neutral direct path on actual spineless/core
  skeletons without fake spines; share bone/shape/root/constraint machinery instead
  of creating another animator. Use explicit base and clip selection so authored
  actions do not silently inherit idle or generate unrelated stock clips. Offer
  continuous track interpolation where appropriate as well as deliberate eased
  posing. Improve actual named support-chain constraints and path reporting
  (distance/speed/vertical/yaw, not just endpoint chord). Complete the bounded
  gait comparison below; preserve useful general IK and motion-editing tools.
- **Portable detail-pass handoff.** Keep the standard GLB plus editable recipe/rig/
  animation as the portable foundation. Dense clay currently has no UV atlas,
  and region identity, editable material data, tangents, UVs and some shape-normal
  information are not verified through Blender. Offer a single UV-ready detail
  mesh when desired; preserve named region/mask identity for selecting and grooming
  skin, verify the supported round-trip fields and actual animation, and let
  handoff consume exact kept build settings rather than silently rebuilding with
  defaults. Distinguish baked maps/vertex colors from editable material slots;
  investigate the observed existing Blender morph-weight round-trip failure
  separately. Retain the exact checked source/export and describe the Blender
  source of truth honestly; no reverse recipe regeneration or engine-specific
  detail renderer is required.

Use these priorities to evaluate docs, discovery, architecture and focused changes.
Keep read-only diagnosis and optional refinement accessible. Ensure quick visual
iteration and independent final export verification, not compulsory intermediate
checks. The earlier physics phase is complete; do not expand fluid or simulation
scope merely because it exists. Fix genuinely reproduced defects in focused PRs.
Do not close the realignment based on prose alone: check actual source and a small
number of illustrative real exports, with costs and limitations as appropriate.

### 9.6 Gait and gate audit (part of workflow optimization)

The existing walking tools already include configurable foot phases, duty/stride,
girdle and pastern cycles, and optional whole-body coordination
(`motion plan`, `motion.wholeBody`, the gait and walks guides). Do not introduce a
second quadruped gait engine tuned to a single dog, freeze anatomical defaults, or
make all walkers move alike. Audit the existing legacy quadruped fallback separately:
its fore/hind-specific phase, pastern, curl, lift and tail/head defaults resemble a
canine template. The normal animator's walk is a different route with generic
phase, stride and whole-body heuristics; do not assume every stiff walk comes from
the fallback. Use the actual dispatch report and isolate which motion parameters or
coordination produce the stiffness. Retain useful gait-specific behavior only when
appropriate to the authored motion; avoid silently imposing dog-derived values on
other body plans. Improve shared authoring controls and custom tracks from relevant source motion;
phase 10 fitting can build on the outcome. Use a real
dog walk as one off-repository reference when appropriate, not as a template to
impose on unrelated creatures.

For stiff locomotion, fit/inspect the relationship between foot support and swing,
body forward travel and weight transfer, pelvis/chest counter-rotation, spine bend,
shoulder/hip translation where the rig supports it, coordinated knee/pastern and
foot roll, and head/tail follow-through when present. These are independently
editable motion relationships and observed trajectories, not compulsory dog-like
features. Other body plans should be able to use arbitrary limb groups, contacts
or non-grounded movement. Preserve the creature's intended anatomy and distinguish
incorrect joint motion from skin deformation that requires its own correction.
Do not assume a gait generator is necessary. Before committing to retaining or
reworking either path, run a bounded comparative trial on the same rigs and motion
briefs: current generated gait (including fallback where it actually dispatches),
native generic/whole-body gait with the fallback bypassed, and agent-authored
tracks using the ordinary joint/trajectory/plant tools without any generated gait.
Reference fitting is phase 10 follow-up, not a prerequisite for this audit. Use several unlike
stances/body plans and speeds, identical reference criteria and comparable iteration
budgets. Compare natural-speed appearance, support/body transfer, joint motion,
contact/skin quality, ability to express the intended action, and actual agent
time/effort to reach a usable result. Distinguish generated gait quality from
rig/weighting issues; numerical gates alone are not success. In particular, measure
whether fresh agents leave a poor generated gait untouched and deliver it as finished,
rather than merely timing how quickly a starting gait is generated. Score the final
autonomously iterated result against the brief. Keep the trial small,
off-repository for creature builds, and do not turn it into a mandatory per-asset
A/B workflow.

Before spending on that trial, verify the comparison arms with a tiny exported
tracks/ops-only control. An authored clip may still inherit a stock `base` or a
locomotion `from` underlay; an `authored tracks` label alone does not establish
independence. Inspect dispatch, pose curves and actual exported root travel. Compare
matched in-place clips for visual coordination if independent root travel is not
available; do not infer world-space foot planting from an in-place trial. For
traveling comparisons, use the same verified explicit root trajectory in each arm.
Retain the unedited starting samples and compare the final hip/chest/foot curves
and normal-speed appearance to establish whether the agent improved the stock
motion at all; do not score a passing check or unchanged wrapper as improvement.

Make an evidence-based decision: consolidate genuinely useful behavior into a single
generic, optional gait/coordination tool if that improves outcomes; alternatively
retain only the useful low-level mechanisms (support scheduling, foot trajectories,
IK, body transfer and motion tracks), and remove redundant stock gait generators
if direct authoring/fitting produces equal or better motion with less complexity.
Retire the legacy canine-shaped fallback if it provides no distinct demonstrated
benefit; preserve useful expressive behavior as authored controls, not compatibility
routes or animal-specific defaults. Do not add another solver or impose a generic
gait on non-walking actions. If the evidence is mixed, keep bounded optional tools
and document when they help rather than hardcoding a default.

Audit existing validation gates alongside gait behavior, focusing on whether they help
an agent identify and correct actual problems. Keep fast optional diagnostics and
final export correctness checks, but remove redundant process enforcement, unnecessary
preview blocking and misleading proxies for naturalness. An agent may choose how to
review and iterate; passing checks alone does not make an asset good. No mandatory
per-asset gait comparison, audit checklist or additional workflow stage.

### 9.7 Fidelity and LOD optimization (after realignment and physics)

Keep fidelity controls optional: quick unchecked clay preview, normal clay
preview, dense editable source or a UV-ready detail mesh, and actual game LODs
are distinct representations. The existing game reducer allows custom triangle
targets and protects weights, morphs, topology, UV seams, rigid joint boundaries,
membrane/weld attachments and optional joint rings. A budget is a target, not
permission to destroy the asset. Current rest silhouette comparisons cover lower
LODs against LOD0, not the dense-to-LOD0 loss or visual quality in motion.

- Verify any protected-vertex collapse defect with a minimal procedural control,
  and fix it only if reproduced. Preserve achieved-budget and refusal diagnostics.
- Make an optional efficient matched-view comparison of dense and actual exported
  tiers, including rest and representative demanding poses, facial/feature
  closeups, silhouette, attachment and skin/morph/contact retention. Use actual
  screen-size or region error where useful; do not pretend numeric geometry
  measures determine aesthetic quality. Reuse existing exports, never force a
  full LOD bake for each edit.
- Evaluate optional region/mask importance or quality-based stopping where the
  present reduction demonstrably loses features. Prioritize silhouette, eyes/
  eyelids, lips, fingers and load-bearing joints while preserving the requested
  cost tradeoff. No universal triangle-count rules, new default gate, full
  animated simplification pass or species-specific optimization without evidence.
- Detailed fur illustrates why lower fidelity needs a different representation,
  not just destructive decimation. Preserve a coherent base and let the optional
  external detail pass use fewer intentional clumps/cards or baked surface
  detail at distance, keeping rig, actions and region/material identities aligned.
  Generic core mesh reduction is not a groom simplifier. Document independent
  per-tier portable assets or consumer-selected named LOD nodes; the current
  multi-node GLB does not itself implement automatic distance-based switching.
  Do not force Blender or Unreal, add proprietary runtime formats, or attempt
  cinematic detail in the clay engine.

Measure quality and edit-to-result cost on a few matched examples, avoiding
fixed creature fixtures. Land only focused, useful changes after the alignment
work and integrated physics; preserve the fast ordinary authoring path and
the standard GLB output. Phase 10 follows this optimization work.

## Phase 10: Generic landmark-to-animation fitting and motion-capture retargeting (after physics and workflow optimization)

Natural animation remains an authoring problem even with physically plausible motion.
Add an optional, agent-facing numerical fitting tool that turns timed observations of
motion into editable tracks on an existing Globberator rig. An agent may derive
observations from a reference video, a set of still poses, existing motion-capture data,
or its own intended trajectories. The tool must be useful without a particular species,
reference library, pretrained skeleton, or computer-vision service.

**Scope boundary:** this is conventional numerical optimization/kinematics in Rust.
Do not develop, fine-tune, train, bundle or require an AI model, model weights, GPU,
inference service or additional repository. An agent can supply landmarks directly, or
use an independently chosen optional external tracker (such as
[CoTracker](https://github.com/facebookresearch/co-tracker) or
[TAPIR](https://deepmind-tapir.github.io/)) and convert its observations into the same
data format. Tracking surface pixels is not the same as recovering anatomical joint
centres or true 3D poses. Treat observations as evidence, not truth. No automatic
downloading of footage or model dependencies.

### 10.1 Observation and correspondence interface

- Define a small documented, tool-neutral observation file: time in seconds, named
  landmarks, measured 2D pixel/normalized image coordinates or 3D coordinates with
  explicit units and coordinate frame, optional confidence/visibility, and optional
  contact or orientation observations. Support missing/occluded samples, irregular
  timestamps, multiple camera views and partial sequences. Record source scale/camera
  metadata when known; never silently treat pixel distances as metres.
- Map observations to arbitrary target-rig bones, bone-local points, or named
  surface/attachment landmarks. Allow the agent to inspect, edit or omit correspondences
  (e.g. a shoulder surface landmark need not be the actual shoulder pivot). The source
  and target may have different proportions, joint counts or limb arrangements; no
  dog, human or other fixed skeleton schema. Reuse existing resolve/rig/pose and
  motion-sample interfaces where appropriate.
- Start with temporally consistent 3D landmark observations and calibrated/fixed-camera
  2D fitting. For unconstrained single-view footage, separate camera/root motion,
  scale and pose where observations support it; accept supplied camera estimates and
  anatomical priors, or report ambiguity. Add joint camera refinement/multi-view
  triangulation only where independently validated. Never present unobserved depth,
  rotation about a limb, or hidden limbs as reliably measured.

### 10.1.1 Motion-capture import and retargeting

Accept existing motion-capture files as a first-class, optional source of observations,
not as another animation catalog. Provide a lightweight native BVH adapter for
skeletal motion (hierarchy, rest offsets, declared channel order, frame time and
animated root/joint transforms), a C3D marker-trajectory adapter (point labels,
timestamps/rate, declared length units and missing/invalid markers), and reuse the
existing GLB animation reader where a source already has animated joints. Prefer
small maintained parsers or existing code; do not build a general FBX stack or ship
a new heavyweight DCC dependency. FBX and other proprietary/container formats may
be converted outside the tool to BVH, GLB or the documented observation format
(e.g. through an independently installed Blender). Verify what each adapter reads
and disclose unsupported variants rather than guessing at channel or marker data.

An import/inspection action should expose the source skeleton or marker names,
sample rate, duration, available tracks, coordinate/axis and unit metadata, and a
compact preview/sample export for the agent to establish correspondence. Require
explicit units/up/forward when they are absent or ambiguous; support handedness,
rest-frame conventions, root position/orientation, translation channels and the
source's actual Euler channel order. Preserve timing and meaningful root travel;
allow explicit trimming, resampling, speed scaling and root-motion choices.
Mark occluded/missing C3D points as such; a marker is not necessarily a bone or joint
centre. Do not silently use zero positions for missing points.

Retarget through the common fitter to the target's existing rig, not by replacing
the rig or blindly copying joint-local Euler angles. Convert skeletal observations
to world/root-relative joint positions, directions and orientation constraints
as appropriate; permit editable arbitrary source-to-target correspondences, rest-pose
offsets, proportions and joint axes, one-to-many/many-to-one/omitted mappings,
and mixed landmark and orientation targets. Fit body/root motion, limb trajectories,
contacts and the target's joint limits together; preserve target bone lengths and
rigging. Let the agent select/edit a subset of the source motion and its intended
style, and author missing actions separately. Handle very different body plans
honestly, with residuals, uncertain mappings and unavailable directions, rather
than assuming human or dog anatomy or promising an exact transfer.

Verify the adapters with small procedurally created text/marker fixtures and known
poses, axis/unit conversions, nontrivial channel order, root motion, noisy/missing
markers, partial mappings and different target proportions. Validate retargeted
tracks, normal-speed preview, saved GLB playback and contact/loop behavior through
10.3. Use a user-provided or appropriately licensed recording off-repository in an
optional realistic trial. No bundled mocap datasets, animal clip catalog, external
service, AI training, mandatory import stage or mandatory motion-capture dependency
for ordinary modeling and animation.

### 10.2 Bounded numerical motion fitting

Fit the existing rig to the observations with constrained inverse kinematics and
temporal optimization across the clip (e.g. robust weighted least squares with
explicit regularization). Parameterize joint degrees of freedom using the existing
hinge/cone/twist/translation and attachment controls. Fit root translation/orientation,
body and limb motion together when warranted, rather than treating each extremity as
an independent rotating piece. Retarget relative positions, directions, phase and
timing to the actual target's lengths; do not stretch bones or change the clay geometry
to reduce a reprojection residual.

Use confidence/visibility and outlier handling; preserve the agent's authored pose
prior, untouched tracks, selected intervals, desired speed/timing, holds and contacts
unless the agent explicitly permits a change. Fit a loop with continuous pose and
velocity at the seam, and a one-shot with its actual start/end. Smooth tracking noise
without washing out genuine acceleration, asymmetry, impact or small body motion.
Provide bounded CPU solve budgets, deterministic settings, cheap sparse/key-pose
previews, and warm starts for fast iterative adjustment. Report infeasible/conflicting
targets, residuals and uncertainty rather than silently relaxing anatomical limits.
Write ordinary editable recipe tracks/corrections into a candidate, compatible with
try/keep/kept, existing contact repair and optional phase-9 refinement; do not replace
authored data or bake physics by default.

### 10.3 Review, performance and completion

Expose a focused fit command through the same capability index/CLI/MCP help. Return
landmark coverage, residuals in pixels or metres as appropriate, uncertainty and
constraint conflicts by joint/time, what changed, and practical next edits. Produce
optional synchronized reference/target overlays from the estimated camera plus a
normal-speed rendered motion preview from independent views, with checkpoints,
contact/trajectory markers and missing-observation indicators. A good fit to one
camera alone is not proof of good animation; compare held-out views/times where
available and judge naturalness independently. Never require a reference video or
a full fit in the ordinary build path.

Use small generated numerical controls with known 3D motion and projected 2D
observations (including moving camera, occlusion, noisy/outlier points, partial
tracks and different target proportions). Test true contact timing, a swing and
body transfer, independently moving chains, grounded and free-motion cases,
ambiguous depth and an intentionally infeasible rig. Verify the saved export against
the intended trajectories and actual joint/skin motion, including interpolation,
loops, contact and LOD behavior with the existing independent playback tools.
Compare a normal-speed reference-guided walk against the same rig's unfitted
walk, not a different animal or a hand-retuned showcase. Use at least one unlike
motion/body plan to establish generality. Report solve time, preview cost,
accuracy and limitations; the acceptance criterion is useful improvement in
motion and iteration effort, not merely a lower numerical score. Keep all real
reference media and creature demos outside the repository. No new mandatory checks
or model pins. This phase follows phase 9 and its workflow-optimization pass; it does not block their implementation.


## Phase 11: Optional rig-aware retopology and deformation-aligned edge flow

The Yoke Bearer wireframe prompted the question of whether better edge flow
could help. The reviewer's measurement showed that its limbs are rigid pieces
without cross-joint skin-weight blending at the shoulders, elbows, wrists and
fingers, so it is not suitable evidence that retopology improves bending.
Rigid pieces may be intentional for that design. The goal is better shape
retention and natural
deformation during fine, complex motion, not a predetermined quad-to-triangle
ratio or a prettier wireframe alone. Standard game GLBs remain triangulated;
quad-dominant editable topology is useful where it makes subsequent sculpting,
skinning or corrective work easier. Do not infer vertex weights from a
dominant-joint color render.

### 11.1 Diagnose and compare before choosing the implementation (investigation only)

First run a matched experiment after v0.2.1 is published. Do not build a
production tool yet. Use two unlike continuous, smoothly skinned articulated
creatures, with deep shoulder and elbow/knee bends and wrist/ankle-like twist.
Rule out pivot/weight and local resolution defects before attributing a problem
to edge flow. Keep the same joint transforms, authored motion, rest proportions
and triangle budgets (full and reduced) across three alternatives:

1. The current export, after the common rig/weight defects are corrected.
2. The best attainable result using existing `skin.rings`, `skinSpread`, local
   clay detail and `motion mend` controls.
3. A temporary experimental edge-loop mesh built around actual moving joints,
   with weights transferred from the same skin. Keep all prototypes and renders
   outside the repository.

Compare actual normal-speed playback, worst poses, local silhouette/volume,
edge pinch/stretch and cost. Check whether rings provide little benefit at a
14,000-triangle budget as suggested by the existing guide; do not assume it.
Post the before/after images and numerical results to the plan discussion.
If existing controls come close, improve their guidance rather than adding a
tool; if joint-aligned topology clearly improves deformation, propose the
smallest localized tool; if neither helps, investigate the actual cause. Nick
decides whether any production implementation proceeds.

- Inspect the current assembled mesh, actual joint axes and pivots, individual
  weight gradients, and rest/posed edge flow together. Distinguish a topology
  defect from a misplaced pivot, insufficient articulation, incorrect weights,
  an impossible authored pose or a rigid part that should remain rigid.
- Evaluate existing `skin.rings`, local clay resolution and mesh reduction
  against a bounded, rig-aware remeshing/retopology prototype. Assess whether
  improving the existing triangulated representation is sufficient, or whether
  an explicit quad-dominant editable representation provides an additional
  practical advantage. Avoid merely pairing arbitrary triangles into quads.
- Prioritize the bending and twisting zones of shoulders, hips, wrists, ankles,
  elbows, knees, digits, and other arbitrary articulated chains or membranes.
  Preserve loops or aligned edges around those zones and allow freer
  triangulation on rigid or low-deformation surfaces. Let the actual rig,
  weights and geometry guide the result; no fixed creature morphology or
  assumed human/quadruped joint hierarchy.

### 11.2 Optional mesh refinement tool

Only if the comparison supports a new tool and Nick approves implementation,
implement it as an opt-in Rust candidate
operation against the existing recipe/mesh and resolved rig. Keep the ordinary
clay authoring and quick preview path unchanged. No required Blender dependency,
new mandatory stage or aesthetic gate.

- Preserve the intended silhouette and proportions, actual joint transforms,
  hierarchy, named attachments and contacts. Do not alter the body shape to
  make difficult poses easier. Local remeshing must preserve region/material
  boundaries, intentional gaps, rigid surfaces and connected skin.
- Transfer and normalize skin weights using correspondence to the original
  surface, preserving seams and independent nearby parts; provide optional
  local weight refinement informed by actual articulated poses. Preserve
  authored morph targets, UVs and existing corrective/soft-tissue behavior
  where defined, or report a specific unsupported case rather than silently
  dropping channels. Keep the original mesh and editable recipe available;
  topology-dependent references and cached checks must be remapped or marked
  stale explicitly.
- Retain an editable quad-dominant result when useful for downstream modeling,
  with deterministic triangulation for standard GLB and ordinary game export.
  Inspect the actual exported triangulation and skinning, not just the editable
  mesh. If the cleanest quad representation belongs in the optional Blender
  handoff, keep the engine independent and document the exact transfer contract.
- Expose focused review commands, local controls, before/after render views and
  per-joint weight gradients through the existing discovery/help interfaces.
  Keep work bounded, deterministic and opt-in; a fast unchecked draft remains
  available. Take advantage of existing joint rings and region/weight tools
  rather than duplicating their functionality.

### 11.3 Evidence and completion

Compare the same rig, rest silhouette, weights/weight intent, named regions,
authored motion and output budget before versus after the candidate operation.
Use small procedural controls and varied articulated forms off-repository:
deep bends, multi-axis wrist/ankle-like rotations, independent narrow digits,
a broad attached limb and a rigid plate or thin membrane. Include an existing
well-behaved joint as a negative control. Exercise isolated rotations and
combined normal-speed clips from multiple views, including underside, and inspect
actual dense and applicable game exports.

Measure deformation quality (edge stretch/pinch distribution, local volume,
silhouette and weighted pose error, contact and attachment residuals), topology
quality (edge flow, poor-aspect/degenerate faces and manifoldness as appropriate),
and preview/refinement cost. Report retained and transferred channels, actual
triangulated export counts and editable topology when relevant, but do not use
a quad percentage or numerical pass as a proxy for natural-looking motion.
Confirm unchanged default preview/build behavior and independent GLB playback,
Khronos validation and the usual exact-kept checks. Demonstrate that the optional
operation makes real poses better or easier to revise; reject a prototype that
only makes the wireframe look cleaner, worsens motion or adds unnecessary agent
work.

This follows the v0.2.1 release and does not block its publication. Initially
perform only the investigation in 11.1; implement in focused separately
reviewed PRs only after it establishes the useful scope and Nick approves. No generated creature assets, reference media or binary
fixtures in the repository.
