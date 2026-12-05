# Sensory, cranial and ventral fixtures

Historical family comparison. Read when adding or revising a family in this group.

Run from the checkout root with Blender and Pillow available.

```sh
LP_NUM_THREADS=2 blender -b -t 2 --python-exit-code 1 -P research/phase_d/sensory/fixtures.py
```

The script uses the same region meshes as the library exporter. All fixtures use recipe coordinates, with +Y up and +Z forward. Lengths and areas in [measurements.json](measurements.json) are in recipe units and square units. The JPGs show the named component at each setting. Cutaways remove the positive-X half of a mesh. Dark space inside a section may be the interior of the solid. The measurements distinguish the usable cavity from the interior of the shell.

## Cranial landmarks

- **Nautilus hood.** The hood and shell share the shell aperture origin at size 1. A 0.001-unit grid samples the projected inner lip of the finished shell. Parallel rays toward the chamber count the area the hood leaves exposed. Crease depth is the central dorsal surface relative to two points 0.015 units to either side at the mean fore–aft station.
- **Dwarf seahorse coronet.** In the 494 × 720 reference, approximate endpoints in pixels (origin upper left) are (467,330) and (230,164) for projected head length, (242,94) and (310,81) for the seat, and (300,32) for the highest visible crown point. The perpendicular crown height and fore–aft seat chord are about 0.17 and 0.24 head lengths. Design bands of ±0.04 and ±0.05 allow for landmark placement and the oblique specimen. These estimates characterize one skeleton. The neutral head length is 0.51. The mesh seat chord passes through the dorsal roof height at the mount. The tip height is measured perpendicular to this plane. The single view suggests an uneven bony crest. Its hidden side and the depth of the crown depression are inferred. [Dadriaen’s CC0 skeleton photograph](https://commons.wikimedia.org/wiki/File:Hippocampus_zosterae_skeleton.jpg)
- **Hammerhead headfoil.** A rostral ellipsoid intersects the center of the bar. The eyes are the part's own geometry. Two catalog slit nostrils attach to the front margin at mirrored positions, with rotation derived from the local surface tangent. Eye exposure is measured along X from the extremity of the headfoil skin to the extremity of the eye. The side clearance is positive at both tested widths.
- **Owl facial disc.** Two eye ellipsoids span 0.148 between outer margins. Rays along −Z sample the lateral depressions and nearby raised hem. Compare the oblique and frontal views for orbital clearance, radial texture and the uninterrupted perimeter. These surface depressions do not model the ear canal.
- **Fly eyestalk.** The capsule is 0.104 wide. Each side carries its own instance of the integrated eye, plus a separate anterior antenna stub. Projected root overlap measures the intersection of the stalk and capsule X extents. The distal close-up shows the smaller collar medial to the eye.
- **Loreal thermal pit.** Central axial rays measure the front and back of the membrane and the facing chamber floor. Four radial rays at the membrane midplane measure its edge relative to the chamber. Negative radial clearance is the overlap that anchors the edge. The front and back central surfaces remain free. The thin section distinguishes peripheral seating from a solid cavity plug.

## Ventral landmarks

- **Pouch.** A curved panel meets the back of the pouch. The throat area is the XZ polygon formed by the first inner-wall hit on 180 rays from its center at Y = −0.028. A separate axial ray hits the floor. An ellipsoid of radii (0.019, 0.008, 0.024) traverses 24 equally spaced positions from outside to inside. The mesh intersects it at four positions at minimum opening and at zero positions at default and maximum opening.
- **Brooding drape.** Two foot platforms support a horizontal ellipsoid with radii (0.021, 0.016, 0.029). The egg height is selected for transfer under the open edge. Dorsal rays test projected coverage. The gaps at X = ±0.055 measure free edge to foot top. Twenty-five sampled anterior translations of the egg test for intersections with the drape. A small skin–foot overlap at full cover is intentional. Changing egg dimensions or foot height changes these clearances.

The reference specimen image stays outside the repository. The remaining fixtures test static attachment or a control endpoint. None supplies a measured species-specific holdout or a simulation of soft tissue.

## Corrections after visual review

The baseline coronet height on this skull was 0.259 head lengths. The revised crown reaches 0.174 and its seat spans 0.217. A dorsal close-up shows the wavy, flared margin suggested by the reference. Low and high height settings preserve that rim. The facial disc retains the same shallow envelope, with more samples around the radial relief and a smooth interpolation between the front profile rings. The close-up shows the hem texture separately from the shadows cast by the proxy orbits.

The fixture asserts the two coronet ratio bands after rebuilding the meshes. The original 0.259 height ratio exceeds the 0.21 upper bound, so the height check distinguishes the baseline sculpt from the revised one.
