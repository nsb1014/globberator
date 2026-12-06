# Wrist and ankle fit matrix

Read when changing a socket, tip or limb end, or diagnosing a tip-fit finding.

The matrix covers all 312 declared family/tip pairings. Six foot families accept 37 tips each. Five hand families accept 18 tips each. Seven tips accept both kinds. The inventory includes all 48 tip definitions available to recipes, including the eight legacy tips that do not appear in the palette.

| Check | Coverage |
| --- | --- |
| Normal placement | Each combination builds through the solid builder on a neutral trunk, rotated 11°, −17°, 8° in recipe space. Solids preserve the two independently measurable surfaces at the joint. |
| Pose and reflection | Rest, flexion and extension on all emitted sides give 1,710 evaluated side/pose samples. Eight families produce reflected twins. The three center tails produce one copy as declared. |
| Tip integrity | Intersecting or contained component shells form a single physical assembly on each mounted tip at default controls. The four separate claw sheaths share a small pad on a single socket. |
| Negative controls | A backwards foot still touches the shank but fails the anatomical direction check. Translating the foot away, adding a broad proximal sleeve and adding a separate distal shaft crossing each fail their corresponding test. |
| Build paths | The occupied seahorse profile builds in solid, metaball and fused previews. Removing the tip or requesting an unknown or incompatible tip restores the bare profile. Repeated recipe normalization preserves the selected profile. |

Run `blender -b -t 2 --python-exit-code 1 -P tests/phase_e_fit.py -- --out /tmp/fit` from the checkout root. The optional `--limb` and `--tip` arguments select focused reruns. [Regression script](../../../tests/phase_e_fit.py) · [Per-pair measurements](matrix.csv) · [Negative controls](controls.json)

## Measurement definitions

All quantities ending in `_r` are multiples of the mounted socket radius. The position and orientation checks use Blender's evaluated armature mesh. The terminal bone rotates ±12° about its transverse axis while the adjacent joint travels halfway toward each published limit, capped at 18° from rest.

- **Seat and distal clearance.** A triangle BVH identifies overlapping triangles. Edge/triangle intersections locate their physical crossing points. A crossing must occur within one socket diameter of the joint. The blend can extend at most 1.25 diameters forward and 1.75 diameters in any direction, allowing for broad heels, webs and the setback of the annelid sucker. These library fit tolerances distinguish the attachment region from a second intersection farther down the shaft.
- **Cuff.** Across six planes along the incoming shaft, twelve radial rays sample the combined skin envelope. An outward jump exceeding half a socket radius over a quarter-radius station interval on at least eight rays identifies a circumferential lip. Localized malleoli and heels can flare on one side.
- **Orientation and reflection.** A least-squares fit recovers the axes of the actual posed tip from its corresponding original surface points. Both the forward and sole/palm directions must lie within 10° of the anatomical targets. Feet face forward with soles down, grasping hands hang with palms inward, and terminal extensions follow their shaft. On the coiled seahorse the area-weighted normal of the emitted terminal cap determines the expected exit direction. Every corresponding surface vertex must follow the terminal bone to within 0.001 socket radii. Mirrored copies are independently measured.
- **Connected surfaces.** Mesh connectivity gives each tip's individual shells. Triangle intersections and enclosed-shell checks link their physical contacts. Exposed, disconnected toe leaflets or claw beds fail even if another part of the tip reaches the host.

## Corrections and inspected joints

The hydrostatic arm's original fixed forward vector pointed into the curled shaft. Its socket and the flexible tail socket now follow their terminal span. The seahorse's final chord averages four curved armor rings. Its socket uses the direction and half-width of the actual terminal rim. When it carries a tip, the last turn gradually rises out of the plane of the preceding loop to leave room for the tip. The prescribed curl and armor ring count remain available. [Hydrostatic arm and stinger](arm_hydrostatic-stinger.jpg) · [Flexible tail and hand](tail_flexible-hand_basic.jpg) · [Seahorse tail and heterocercal fin](seahorse_grasping_tail-tail_fin_heterocercal.jpg)

The inward-claw forefoot and elongate hindfoot used nominal radii considerably smaller than their upper cuffs. Their revised reference radii are 0.029 and 0.032, respectively. A mounted specimen tapers its proximal rim into the shank. The original rim remains on the isolated sculpt. The outer claw beds now have a shared base when mounted, and the two distal sand-fringe leaflets anchor deeper in the toe shaft. [Inward-claw forefoot](leg_plantigrade-inward_claw_bearing_forefoot.jpg) · [Elongate hindfoot](leg_bird-elongate_lagomorph_hindfoot.jpg) · [Mounted claw sheaths](arm_grasping-claws.jpg) · [Sand-fringe digit](leg_sprawling-sand_fringe_digit.jpg)

The seahorse fin and hydrostatic barb overlap the shaft in some camera projections. Their diagnostic sections pass through the closest points between the free tip and the earlier shaft in flexion. Earlier-shaft triangles have all three vertices predominantly bound to bones preceding the last two. Free tip triangles have every vertex more than 3.5 socket radii from the mount. The minimum distance includes vertex-to-face and interior edge-to-edge candidates. The fin retained at least 0.01045 library units of clearance in all three poses. The barb retained at least 0.02027. Against the earlier shaft alone, the respective minima were 0.07142 and 0.04053. [Section views](distal-sections.png) · [Distances](distal-clearances.json)

The fit matrix exercises default part controls and representative static joint bends. Extreme simultaneous limb, tip and animation settings are outside this matrix. The controls above check the finished solid surfaces. Fused production exports can alter small details during voxel remeshing.
