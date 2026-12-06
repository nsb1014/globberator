# Mounted limb poses

Read when changing a limb family's joints or rest poses.

The checks build all 15 limb families on solid neutral hosts. The torso is a separate finished surface. The family meshes keep their actual skin weights, armature modifiers, removable tips and wing guides. Each sheet uses the same orthographic camera for every pose of a family in one view.

| Sheet | Poses |
| --- | --- |
| [Legs](legs.jpg) | Front and side of the standing reference and authored joint stow. The quadruped uses a hindlimb family at both stations to exercise a four-footed assembly. |
| [Arms and pincers](arms.jpg) | Front, side and dorsal views show the hanging elbow, curled hydrostatic arm and segmented chela. The dorsal view separates the paired arms hidden by a side projection. |
| [Wings and flipper](wings.jpg) | The open reference and joint stow keep the shoulder frame fixed to show the elbow, wrist and digit bends. The flipper has a small authored change from its open 35.2°/3.4° elbow/wrist angles to 45°/10°. |
| [Grounded flight wings](grounded_wings.jpg) | A separate static sample of the existing grounded pose includes shoulder rotation against the flank. The dorsal view shows the change in lateral reach. Folded feather tips overlap in projection, so this view alone cannot resolve individual feather clearance. |
| [Tails](tails.jpg) | Each tail card maps the stowed state to rest. Side and dorsal views show the default caudal arch or ventral coil, which can be hidden behind the neutral trunk in front view. |

## Checks and measurement basis

- **Rest direction.** The front, side and dorsal directions use part coordinates, with +X lateral on the authored side, +Y up and +Z forward. The per-family direction clauses in the test express the part cards’ qualitative anatomy. For example, the digitigrade femur points forward and down, the crus back and down, and the metatarsus forward and down. Rigid bone heads on the assembled armature supply the landmarks. The skinned views show their relation to the outer contour.
- **Midline and clearance.** A single centered tail keeps a centered root. For each mirrored family, every exposed vertex of each limb and attached tip must stay on its own side in the default pose. Exposed vertices lie outside the evaluated torso by the nearest-surface normal. The numerical zero allowance is one hundred-thousandth of limb length. The upright arm and ipsilateral leg receive an additional surface intersection and separation check.
- **Seat.** Intersect the torso polygons with proximal limb polygons that have a vertex within two root radii of the pivot. Every copy must intersect the torso there in all four joint references. The pivot's signed distance to the torso is measured in root radii. It must agree with the catalog inset within 0.05 radii, allowing for the tessellated torso. The human shoulder pivot sits 0.25 radii outboard while its soft tissue crosses the host surface.
- **Reference bends.** The test sets both copies to rest, all listed minima, all maxima and the named stowed bends. It measures signed joint deflection from the resulting armature positions around the transported hinge axis. The 0.15° tolerance allows for part cards rounded to the nearest tenth of a degree. The evaluated surface must be finite and move when a nonrest reference changes the joint angles. The [measurements](measurements.json) include targets, maximum angle errors, peak surface displacement over limb length, per-copy seats and medial clearance.
- **Fixture corrections.** On a narrow quadruped, the former ventral mounts placed a small patch of upper-leg skin across the midline. The neutral test now uses the family's lateral girdle placement. The paired hydrostatic roots sit on the ventrolateral oral crown before it tapers to the tip. The straight terminal arthropod tarsus uses a hinge axis perpendicular to its span, keeping its full ±45° range in the bending plane. The mounted rig carries that axis into its local stow calculation. A rotated limb and its mirror exercise the runtime path.

Joint references exercise static articulation. Simultaneous range extremes are diagnostic configurations, and articulated anatomy can overlap in projection. These measurements do not establish dynamic collision-free locomotion or the likeness of a complete animal.

```sh
blender -b -t 2 --python-exit-code 1 -P tests/phase_e_pose.py -- /tmp/phase-e-poses
python3 research/phase_e/pose/sheets.py /tmp/phase-e-poses /tmp/pose-review
```

## Per-family results

Distances in the clearance column use recipe units. The final column measures the largest vertex displacement from the open/rest reference to the authored joint stow, divided by the limb chain length.

| Family | Minimum exposed distance to midline | Largest bend error over four poses | Joint-stow displacement / length |
| --- | ---: | ---: | ---: |
| [leg_plantigrade](../../../globberator/data/parts/leg_plantigrade.json) | 0.0251 | 0.003° | 1.072 |
| [leg_digitigrade](../../../globberator/data/parts/leg_digitigrade.json) | 0.0960 | 0.036° | 0.321 |
| [leg_bird](../../../globberator/data/parts/leg_bird.json) | 0.0051 | 0.013° | 0.217 |
| [leg_jumping](../../../globberator/data/parts/leg_jumping.json) | 0.1932 | 0.012° | 0.101 |
| [leg_sprawling](../../../globberator/data/parts/leg_sprawling.json) | 0.1486 | 0.024° | 0.600 |
| [leg_arthropod](../../../globberator/data/parts/leg_arthropod.json) | 0.2199 | 0.030° | 0.394 |
| [arm_grasping](../../../globberator/data/parts/arm_grasping.json) | 0.1624 | 0.007° | 1.261 |
| [arm_hydrostatic](../../../globberator/data/parts/arm_hydrostatic.json) | 0.0069 | 0.094° | 0.173 |
| [pincer_limb](../../../globberator/data/parts/pincer_limb.json) | 0.1087 | 0.042° | 0.403 |
| [wing_feathered](../../../globberator/data/parts/wing_feathered.json) | 0.0672 | 0.029° | 0.535 |
| [bat_flight_wing](../../../globberator/data/parts/bat_flight_wing.json) | 0.1094 | 0.012° | 0.482 |
| [avian_swim_flipper](../../../globberator/data/parts/avian_swim_flipper.json) | 0.1426 | 0.050° | 0.076 |
| [tail_flexible](../../../globberator/data/parts/tail_flexible.json) | Centered root | 0.042° | 0.000 |
| [tail_segmented](../../../globberator/data/parts/tail_segmented.json) | Centered root | 0.034° | 0.000 |
| [seahorse_grasping_tail](../../../globberator/data/parts/seahorse_grasping_tail.json) | Centered root | 0.048° | 0.000 |
