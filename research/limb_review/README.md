# Phase C limb review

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
| [bat_flight_wing](bat_flight_wing.jpg) | Calibrated digit III against the forearm. The web and its finger spars now share five deformation guides that gather the membrane during flexion. | 9 | 19,136 |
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
- The per-family part files give landmark definitions, reference sources and tolerances. Fold limits reflect what the weighted surface supports. The hydrostatic arm shows mild faceting at maximum. In the grounded idle and walk checks, the bat and feathered wingtips stay within 0.26 and 0.56 wing lengths of the shoulder respectively, and the skinned meshes clear the floor. Dynamic deformation is scheduled for Phase F.

## Bat membrane fold

At full flexion the previous web had 1,906 intersecting pairs of nonadjacent triangles. The rebuilt web had zero at each of 21 steps from rest to maximum flexion on both wings. The regression also checks extension and two combinations of size, chord and thickness bounds on a rotated mount. It isolates the continuous membrane so contact with the embedded finger spars is excluded from the count. [Top, edge-on and oblique views through the fold](bat_membrane_fold.jpg)

The stowed state uses the same elbow, wrist and digit closure as the reviewed fold. The original joint limits and rest geometry are preserved. In a five-frame comparison after animated GLB reimport, the maximum vertex distance from the Blender surface was 0.012 mm at default scale.

## Reproduce

Run from the repository root with Blender 4.3.2. Append family IDs to either render command to select a subset.

```sh
blender -b --python-exit-code 1 -P tools/review_limbs.py -- /tmp/limb-hosts
blender -b --python-exit-code 1 -P tools/pose_limbs.py -- /tmp/limb-poses
blender -b --python-exit-code 1 -P pf.py -- test
```
