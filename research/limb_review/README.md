# Phase C limb review

Historical review of limb families. Read when changing one of these families.

Each sheet shows the default family on a neutral host from the front, side, three-quarter and top. The middle row shows an isolated, skinned limb with its fixture tip where fitted at the simultaneous minimum, maximum and named stowed pose. The bottom row shows the same joint chain at rest and in those three poses, looking along the first bend axis. The host and surface panels are framed independently.

| Family and review sheet | Reviewed change | Control cases | Peak triangles |
| --- | --- | ---: | ---: |
| [arm_grasping](arm_grasping.jpg) | Moved the shoulder pivot outboard, narrowed the upper arm and aligned elbow flexion with the forward plane. The default palm faces the thigh. | 3 | 7,040 |
| [leg_plantigrade](leg_plantigrade.jpg) | Placed the knee under the hip, restored the thigh and calf taper, and narrowed the ankle and mounted forefoot. | 9 | 5,170 |
| [leg_digitigrade](leg_digitigrade.jpg) | Raised the standing hock, restored the crus-to-femur ratio, and preserved metatarsal length through the hock-lift control. Limited the compound fold to keep the paw visible. | 7 | 3,630 |
| [leg_arthropod](leg_arthropod.jpg) | Shortened the coxa relative to the femur and checked the paired lateral stance and distinct hinges. | 10 | 3,630 |
| [leg_sprawling](leg_sprawling.jpg) | Matched the crus and femur spans on a low, splayed leg with an outboard foot. | 7 | 3,630 |
| [leg_bird](leg_bird.jpg) | Rebalanced the femur, tibiotarsus and tarsometatarsus. Narrowed the distal shaft and seated the toes on their pads. | 8 | 4,840 |
| [leg_jumping](leg_jumping.jpg) | Set the tibiofibula and tarsal spans from the frog reference. Lowered the webbed toes toward a common support plane. | 7 | 3,630 |
| [wing_feathered](wing_feathered.jpg) | Set the forearm and manus spans from the pigeon reference. Bound each flight feather at its follicle so the vane stays intact through the fold. | 10 | 15,496 |
| [bat_flight_wing](bat_flight_wing.jpg) | Four fingers pivot from the wrist. The skin has a continuous mesh row along each finger and gathers between adjacent supports. | 9 | 15,728 |
| [avian_swim_flipper](avian_swim_flipper.jpg) | Set the blade thickness relative to its chord and checked the foil on a paired host. | 9 | 7,360 |
| [arm_hydrostatic](arm_hydrostatic.jpg) | Set shaft taper from the octopus reference and distributed curl across the nine bends. | 9 | 4,620 |
| [pincer_limb](pincer_limb.jpg) | Lengthened the dactylus relative to the palm and rotated the chela and its hinge together. | 8 | 10,040 |
| [tail_flexible](tail_flexible.jpg) | Retained the existing soft-tail geometry after reviewing its taper, caudal seat and compound bends. Its length relative to the body depends on the host. | 9 | 5,952 |
| [tail_segmented](tail_segmented.jpg) | Graded the five article lengths, aligned the stinger socket to the distal article and lowered the default arch for telson clearance. | 9 | 7,870 |
| [seahorse_grasping_tail](seahorse_grasping_tail.jpg) | Placed the armored coil below the trunk and bounded extension and compression across the seven rig joints. | 7 | 12,352 |

Across the 15 limbs and the three revised feet, all 130 default and control-bound builds passed mesh integrity and the 20,000-triangle budget. Each family's default also passed deterministic rebuild and GLB round-trip checks. The [records](../part_records.json) include per-family counts of intersecting torso and proximal limb triangles at 80% and 120% fixture width. These counts check the mount. They do not measure distal self-intersection.

## Measured landmarks

- The humanoid forearm is 0.79 upper-arm lengths and the shank is 1.04 thigh lengths. Equivalent section radii as fractions of hip-to-ankle chain length are 0.118–0.121 at the thigh, 0.077 at the calf and 0.046 above the ankle. The mounted foot spans 0.339 leg lengths. The tests measure skin sections and mirrored knee clearance at both pelvis widths.
- The canine standing stifle and hock included angles are 143° and 133°. In the same pawed quadruped run fixture, mean hub height over a cycle after three warm-up cycles rose from 0.884 to 1.087 leg lengths. The anatomical reference is a hindlimb. The quadruped uses this family at both ends.
- At maximum curl the seahorse tip overlaps the lower bend in projection. The distal 8% of mesh-ring depth had zero triangle intersections with the proximal 80%. Its nearest sampled vertex lay 4.9 mm from that surface at default scale.
- The per-family part files give landmark definitions, reference sources and tolerances. Fold limits reflect what the weighted surface supports. The hydrostatic arm shows mild faceting at maximum. In the grounded idle and walk checks, the bat and feathered wingtips stay within 0.44 and 0.56 wing lengths of the shoulder respectively, and the skinned meshes clear the floor. Dynamic deformation is scheduled for Phase F.

## Bat membrane fold

The previous grounded pose turned the whole membrane upright. In the revised pose the elbow bends back, the wrist returns toward the flank, and four fingers close together like a fan. Each finger carries the adjoining web along a shared wrist-to-tip seam. The front web spans shoulder to wrist, the inner edge stays on the flank, and the thumb remains free. [Mounted before and after, upstroke, downstroke and glide](bat_wing_motion.jpg)

The stowed elbow, wrist and digit bends are 148°, 125° and 68°. At full closure the angle between the outer and inner finger measures about 36% of its open angle. The surface stayed within 0.31% of extended wing length of the corresponding finger transform at 12 sampled landmarks on each wing, across the default and two combinations of control bounds. [Animated finger fold](bat_finger_fold.gif) · [Top, edge-on and oblique views](bat_membrane_fold.jpg)

Neither membrane intersected itself at any of 21 flexion samples on a rotated mount or in eight samples each of idle, walk, run, hop, flight and glide on the mounted bat. In idle and walk, the wrist sat 0.116 extended wing lengths outboard of the shoulder. A small triangular pleat remains immediately inboard of the wrist in the oblique view. The grounded clips cleared the floor. After animated GLB reimport, the maximum surface difference across five frames was 0.004 mm at default scale.

## Reproduce

Run from the repository root with Blender 4.3.2. Append family IDs to either render command to select a subset.

```sh
blender -b --python-exit-code 1 -P tools/review_limbs.py -- /tmp/limb-hosts
blender -b --python-exit-code 1 -P tools/pose_limbs.py -- /tmp/limb-poses
blender -b --python-exit-code 1 -P pf.py -- test
```
