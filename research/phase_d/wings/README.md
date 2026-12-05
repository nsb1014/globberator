# Wing and spring contact fixtures

Historical family comparison. Read when adding or revising a family in this group.

The sheets show static finished meshes at their default size in the part frame. Measurements use recipe units. Run the fixture from the checkout root to regenerate individual clay views, the lock section masks and the measurement file.

```sh
blender -b -t 2 --python-exit-code 1 -P research/phase_d/wings/fixture.py -- /tmp/wing-fit
```

The two contact crops isolate the pick and ridges on the feather pair and the file and scraper on the paired tegmina. Their adjacent whole-part views show the location on the wing. The triggerfish section cuts the engaged and released shapes at the same plane and scale. The orange area is common to both section interiors.

| Measurement | Interpretation |
| --- | --- |
| Polygon pairs | Pairs of intersecting source mesh faces in the two finished surfaces. |
| Sample gap | Smallest distance from a vertex on either surface to the opposite surface. Intersecting surfaces have zero gap. For disjoint surfaces this sample is an upper bound on the exact minimum. |
| Sample depth | Largest sampled vertex depth across intersecting surfaces, using nearest-face distance and a ray-parity inside test. This describes the static overlap used to mark contact. |
| Trough clearance | Vertical distance from each shaft to the upper trough surface, excluding a 0.012-radius zone around its pivot. A separate intersection check verifies contact with each pivot seat. |
| Thickness | Distance between the upper and lower surfaces at the center of the transverse section, at 30% and 80% of root-to-tip reach. |
| Anchor distances | Shortest distance from each stationary seat center to the membrane. Seat radius is 0.012. The order is left and right forelimb, left and right hindlimb, then tail. |

The bat-wing comparison uses the same ellipsoid and lateral shoulder. Each part uses its own catalog attachment frame and root inset. The narrow-wing forewing pair uses a 24° inward hinge orientation and a 0.034 height difference for the overlapping margin. The fixture positions are authored fits. The part cards distinguish those results from specimen measurements.
