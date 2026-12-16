# Rust creature generation implementation plan

Revision 1 • [PR #55](https://github.com/nsb1014/globberator/pull/55) • Ready for review

An agent should be able to swap a foot, add another pair of legs or change
a core and get a compatible rig, an explanation of available actions and
a reviewable game asset without opening Blender. This plan adapts the
[composition proposal](https://github.com/nsb1014/globberator/pull/54)
to the [Rust-first workflow](architecture.md). The existing Rust engine
owns the build through game export. Blender editing remains optional.

## Review and delivery

Keep the plan, revisions, implementation commits and verification reports
on PR #55. Announce this revision in a separate comment. Wait for substantive
feedback in the conversation, submitted reviews or inline threads before
implementing. Record the disposition of each finding in the next revision,
publish it and begin implementation. CI status, silence and the announcement
itself do not trigger implementation. Leave the PR open for final review.

Reviewers should check the ownership boundary between catalog and rig,
the evidence required to advertise an action, and the distinction between
mechanical failures and movement that needs visual review.

## 1. Inventory the entire library

Extend the [catalog audit](../rust/docs/catalog-audit.md) across all 328
locked families (269 surface, 40 tip, 15 limb and four core). Derive a
machine-readable matrix from catalog declarations and actual test results.
Track geometry, attachment, skin and skeleton binding, articulation,
behavior and exported verification separately. Include host, variant,
tested control range, evidence and missing requirements. Distinguish
unsupported, untested and inapplicable stages. A static ornament does not
need a hinge. A neutral geometry pass cannot certify a walking leg.

Reuse existing cards, controls and [native tip behavior](../rust/docs/native-tip-rig.md).
Preserve intentional slot rejection until a constructor passes its tests.
Change the catalog regression that expects rejection as each slot becomes
supported. The audit must fail on missing families or unsupported claims.

## 2. Resolve anatomy once for all consumers

Keep the recipe authoritative. Derive a versioned graph for each build.

| Owner | Responsibility |
| --- | --- |
| gb-core | Stable instance, side and feature IDs, frame conventions, typed diagnostics |
| gb-parts | Evaluate geometry, joints, limits, skin regions, sockets and landmarks together from the selected controls |
| gb-rig | Resolve placement, ownership, mirroring and secondary supports, construct the skeleton and measure fitted contacts |
| gb-motion | Derive available behaviors and solve clips using the resolved rig |
| gb-tools | Expose the same evidence, edit previews and diagnostics to CLI and MCP |
| gb-gltf | Export standard skinned assets, socket data and animation metadata |

Before meshing, expand each mirror once and resolve host sockets before
children. Keep single-parent transforms separate from shared deformation
supports and behavioral dependencies. Preserve anatomical axes separately
from world-aligned rest bones. Reject cycles, ambiguous IDs, incompatible
sockets and invalid bases. Reflect hinge directions as well as positions.

After skinning, verify seam ownership and ground support. Preserve the
selected terminal, tipMesh or anatomical contact source. Report landmark
disagreement with the fitted mesh. Recheck contacts after deformation.

Use the instance UID, side and local feature key for identity. Retain a map
to exported bone names. A paired tip edit succeeds on both sides or neither.
Changing support geometry recomputes the full gait. Report orphaned tracks
after topology changes before baking. Start with full rebuilds. Require
equivalence to a clean build before caching a partial result.

## 3. Deliver all 15 native limb constructors

Start with leg_digitigrade and its default paw. Verify an alternative foot
using measured fit and support, then apply the same contract to every row.
A family hint on a generic chain does not count as a constructor.

| Families | Required behavior and evidence |
| --- | --- |
| leg_digitigrade, leg_plantigrade, leg_bird, leg_jumping, leg_sprawling, leg_arthropod | Synchronize segment count, joint centers, stance, bend axes and end frames. Test interchangeable feet, mirrored motion, loaded stance and recovery. |
| arm_grasping, pincer_limb | Resolve independent digits or an integrated jaw hinge. Test grip, asymmetric size, release and removal of unavailable actions after a swap. |
| avian_swim_flipper, bat_flight_wing, wing_feathered | Weight blades, membranes or feathers across moving supports. Exercise swim strokes, fold extremes and complete wingbeats. |
| arm_hydrostatic, seahorse_grasping_tail, tail_flexible, tail_segmented | Keep skin, centerline and child sockets together through curl, arch and segment changes. Preserve rigid segments where declared. |

For each family verify placement, binding, motion and reimport at default
and boundary controls, each topology choice, and mirrored or asymmetric
placements where applicable. Test invalid combinations explicitly.

## 4. Deliver all four native core constructors

| Core | Required behavior and evidence |
| --- | --- |
| bell_radial | Rim supports and radial attachment frames follow a complete pulse. |
| sea_star_rayed_core | Independent rays retain attachment ownership during coordinated motion. |
| urchin_test | Radial socket orientation remains stable on a rigid core. |
| ray_continuous_pectoral_disc | The centerline stays continuous through opposing pectoral strokes. |

Support non-axial ownership directly. Test attachment direction, deformation
continuity and compatible action discovery without synthesizing a spine.

## 5. Coordinate movement across the body

Extend the existing animator and limb IK. The current swing-dependent
lateral shift in the ground pose applies to two legs. Test the new solver
on four and six supports while retaining existing biped behavior.

1. Collect active supports by role. Exclude free arms and folded wings.
   Measure effective reach and estimate mass from fitted volumes with
   explicit overrides. Mark inferred values in the report.
2. Choose footfall order, duty and stride from placement, reach and speed.
   Score support continuity and interference. Report infeasible schedules
   with the limiting limb. Use the support region for slow walks and
   separate criteria for dynamic phases.
3. Plan lateral transfer, loading and propulsion before IK. Coordinate the
   pelvis, thorax, girdles, spine and stabilized head within permitted
   ranges. Allow rigid and flexible trunks to respond differently.
4. Solve feet in travel space with contact-specific roll and toe motion.
   Bound correction iterations and report remaining slip or reach errors.
5. Coordinate independent appendages through explicit channel ownership
   and blend rules. Bound secondary motion by length, joint speed, cumulative
   excursion and clearance. Recheck planted feet and loop velocities.

Preserve existing authored tracks and overlays. Explain dispatch between
stock, authored and fallback clips. Report resolved timing, physical speed,
defaults, clamps, overrides and unused input paths. In particular, flag a
walk period ignored by stock dispatch. Preserve old recipes with warnings
and offer strict rejection before bake. Opt in to the new solver until
regressions and visual comparisons support changing defaults.

## 6. Make the workflow discoverable

Expose these operations through one Rust implementation shared by CLI
and MCP. The additions below are proposed interfaces.

| Operation | Agent-visible result |
| --- | --- |
| search, describe | Filter by role, socket and evidence. Explain constraints and unsupported combinations. |
| anatomy resolve | Preview a recipe edit, changed joints, pending measurements, lost actions and invalidated bindings. |
| rig inspect | Show resolved ownership, skin regions, contacts and joint limits. |
| animations list | Explain available, provisional and blocked behaviors alongside study readiness. |
| motion plan | Report engine selection, support schedule and control consumption before baking. |
| inspect, check | Locate structural and behavioral findings by clip, phase, component and affected surface. |

Include a stable diagnostic code, affected ID, recipe path, severity and
corrective suggestion where applicable. Update agent instructions and
exercise a complete tip swap through CLI and MCP without reading source.

## 7. Validate behavior on exported motion

Extend [inspection](../rust/docs/inspect.md) with support and mass overlays,
phase plots, multiview sheets and normal-speed side and oblique playback.
Measure root-compensated slip, penetration, torso motion relative to leg
length, pelvic and chest rotation, shoulder travel, spine flexion, joint
limits, velocity and acceleration discontinuities, chain amplification,
self-intersection, clearance and loop closure in pose and velocity.

Keep the existing five delivery gates. Report behavioral findings alongside
them with frame, units, reference bounds and evidence. Calibrate mechanical
failures on regression fixtures before making them blocking. Art direction
requires visual review. Missing reference ranges must remain visible.

| Regression | Expected outcome |
| --- | --- |
| Freeze a flexible walker's trunk while retaining planted feet | Flag stiffness despite passing foot contacts. A rigid-shell control does not receive that warning. |
| Lengthen one pair on four- and six-legged walkers | Recompute timing and support and maintain feasible contact. |
| Reverse a hinge, remove a required marker or change segment count under an overlay | Identify the exact broken dependency before export. |
| Exaggerate tail motion or break velocity continuity at a loop seam | Identify the offending time and chain even if endpoints coincide. |
| Rebuild Beagle, moth and ray | Preserve compatible rigs, clips and delivery checks. Compare old and new walking playback at matched speed. |

## 8. Integrate and verify delivery

Run the locked release workspace tests, catalog sweep, CLI/MCP parity tests
and Rust-only delivery flow without Blender. Verify deterministic rebuilds,
GLB reimport, expected clips, skinning, LODs, UVs, baked maps and review
outputs. Compare rendered results at rest, contact changes and extremes.

Keep the [verified Blender handoff](local-handoff.md) separate from game
export. Preserve the untouched baseline. Map stable IDs, joint axes, units,
poles and contact events through optional rig metadata bound to the GLB
digest. A mismatch blocks control generation while plain import remains
available. Generate optional controls in an editable copy and compare
neutral poses and rebaked clips against baseline transforms and deformed
landmarks. Document which outputs include Blender-only edits.

## Coordination and completion

After review, six GPT-6.2 Sol agents own catalog evidence, anatomy contracts,
jointed limbs and tips, flexible appendages and cores, coordinated motion,
and independent behavioral validation respectively. The lead coordinates
shared interfaces, CLI/MCP integration, documentation and GitHub updates.
Agree on the graph and evidence contracts before parallel changes to
consumers. Cross-review each workstream before integration.

Publish a progress comment per stage with commits, tests and remaining
findings. Final review requires the complete 328-family report, all 19
native constructors, negative controls, comparison footage, Rust-only
delivery evidence and Blender round-trip results. Report any unmet
criterion explicitly and leave the PR open.
