# Inspect animated mesh deformation and clipping

To measure how two parts touch through a clip, see [touch](touch.md).

Run `globberator inspect RECIPE --out DIR [--clips walk,run] [--top 4]`.
The MCP tool is `inspect`. Omit the clip list to use the recipe's normal
selection. Choose 1–12 rows. This renders dense clay before game export.

For a single stride, try
`globberator inspect RECIPE.json --clips gallop --top 4 --out review`.
Open `inspect.png`. Each row shows the whole posed animal and a close-up
at the same time. A ring marks a sample on the affected surface,
even when another surface hides it. The close-up hides unrelated triangles.
Pink marks a patch of compressed or stretched triangles.
Orange marks the first bone's region. Blue marks the estimated exit
surface. A ray from a local fold can travel through the body and exit on
a distant bone. Check the posed patches before moving a limb based on
that attribution. The [Beagle measurements](../../docs/creature-evidence/README.md#checking-the-beagle-warnings)
show how to test for a gap. Red marks
the first region's vertices below the rest floor for ground events.
Colors follow dominant skin weights and can interpolate at triangle edges.

## Deformation

Both `inspect` and `check` scan every baked key for connected patches where
triangles shrink below half their rest area or stretch more than 1.7×
along any direction. The second measure can reveal distortion even when
area stays constant. The scan skips thin rest slivers and patches smaller
than four triangles or 0.005% of the retained rest surface. The patch
metric is the median weighted by rest area. At or below 0.3× area or at
or above 2.5× stretch the flag is a warning. These are review heuristics.
They do not reject a clip by default or determine anatomical correctness.

Look for `source: "deformation"` in the flags or read
`diagnostics.deformation.events` in the build report. The older aggregate
summaries use six poses. Each clip contributes at most one undeclared patch per kind,
prioritizing warnings, then distortion and affected area. The zero-based
`frame` and `peakTime` locate it. Compare `at` to `restAt` in recipe units
for inspect and metres for builds. The named bone dominates one sampled
vertex near the patch center. Inspect its neighbors and weight blends too.
The diagnostics cover the dense mesh at keys. Check interpolation and game
LODs separately. A fold under a tucked paw can be intentional.

## Declare intentional deformations

Use a measured finding from `inspect` to define a narrow exception in the
recipe. Example values only:

```json
{
  "expectations": {
    "deformations": [
      {"clip":"tuck","bone":"paw_L","kind":"fold",
       "region":{"center":[0.1,0.04,0.2],"radius":0.025},"limit":0.008}
    ]
  }
}
```

Match the **exact** clip and bone names and a rest-space sphere around the
finding's `restAt` in **assembled recipe units** (use the inspector, not
the scaled export coordinates). Use a positive radius. For strain, the
patch anchor must lie inside the sphere; for a fold, the median-depth
vertex must lie inside. Where rules overlap the lowest matching limit wins.
A rule permits a finding; it does not require one.

* `compression`: maximum fractional area loss, `1 - areaRatio`, from 0
  up to but not including 1. A limit of 0.30 permits 30% area loss.
* `stretch`: maximum principal stretch ratio, at least 1.
  For both strain kinds the area-weighted patch median and minimum
  patch size still apply. Tighter limits are checked separately even
  below the ordinary distortion thresholds.
* `fold`: maximum median **ray-exit depth in metres** (nonnegative),
  not a measurement of crease thickness. Only apparent collisions
  with proven patch separation at the sample qualify. The clipping
  cadence and minimum three vertices still apply, but a matched fold
  is checked even below the ordinary one-voxel cutoff. A true contact,
  inconclusive separation or ground penetration cannot be excused.

Within-limit peaks stay visible as `severity: "expected"`. Exceeding the
limit produces `severity: "error"`, `blocking: true` and fails the physical
gate in `check`, `build --check` and `run finish`. The original measurements
remain alongside `declaration` (rule index, kind, measured value, limit and
pass). See `declaredDeformations` in inspect JSON and
`diagnostics.declaredDeformations` in check JSON. In `check` the limits are
a gate of their own. They retain matched
peaks separately from other findings, even when the sheet's `--top`
budget or ordinary event cap would exclude them. The sheet spends its
rows on blocking findings first, ranked by how many times they exceed
their declared limit; over-zero measurements against a zero limit go
first. Only selected clips are measured; use a full check before delivery.

## Whole-mesh ground clearance

Gate 3 includes `detail.wholeMeshGround` alongside the socket check.
For every grounded animation, replay the actual GLB at the union of
sampler keys and at each adjacent midpoint, including the final key.
Check every mesh LOD, even without feet or sockets. Use world Y = 0 in
metres with the same travel correction as the foot check. A sample fails
when at least three distinct posed vertex positions are **more than
0.003 m** below the floor at the same time on one LOD. This tolerates
millimetre-scale sole and simplification noise; duplicated seam vertices
do not constitute a patch by themselves. Report the worst third-deepest
penetration (`thirdDepthM`), time, below-floor count and deepest depth
at that time per clip/LOD. Clips that swim or fly are skipped, and a clip's [`ground`](motion-controls.md#say-when-a-clip-is-on-the-ground)
times limit where it is checked. A hand-made clip that doesn't say gets a warning instead of a failure.
This is a sampled check, not proof of continuous clearance. The dense
inspector's existing ground heuristic is a separate review aid.

## Measurements on the shipped GLB

`check` includes `gates.behavior.clips` in the build report. It samples the
reimported poses at approximately 60 Hz, including both ends of each clip.
Frame numbers are zero-based positions in that sample grid, with seconds
and phase supplied for findings. Position, acceleration, loop seams and
chain motion are measured relative to the root. Torso travel uses the mean
fitted leg length when legs exist. Pelvis-local spine measures remove the
pelvis transform, so whole-body sway does not hide a frozen spine. A frozen
trunk finding requires an explicit flexible-trunk declaration.

`ground.feet` measures horizontal stance drift relative to a mid-stance
anchor, depth below the export floor, and the lowest and highest swing
clearance. The values come from exported sole, heel and toe markers.
Rolling feet use the heel or toe with the smaller stance drift. The
in-place clips use recorded travel and yaw, or forward speed when the
clip has no travel curve. Root-motion clips use their exported positions.
Slip excludes two percent of a cycle around changes in contact, with
separate anchors for stance runs split by the clip boundary. Feet without
events in a traveling clip have unknown phase. The legacy foot gate keeps
its original tolerance and stance/slip calculation.

`ground.support.samples` includes each walk frame's scheduled support
contacts, horizontal hull and signed margin. The centre comes from the
authored mass centre when supplied, otherwise from a uniform-density rest
LOD0 volume estimate carried by the pelvis. This proxy does not integrate
segment masses in each posed frame. On a coordinated walk with a dynamic
stability criterion, the margin uses the measured centre's capture point
and observed footfalls within the capture horizon. For a closed straight walk, upcoming
landings can wrap once into the next cycle with the measured travel
offset. A partial horizon on a non-repeating clip has no reported margin. Point and line supports
have zero area, so their margins are zero on the point or line and
negative away from it.

Loop position, orientation and scale closure are structural gate checks.
The joint location allowance is 0.1% of the asset's gate height and the
basis-direction allowance is 0.1 degrees. World basis lengths may change
by at most 0.001 across a looping seam. Velocity seams and foot mechanics
remain review findings alongside the hard gates. Slip and penetration
screening uses 0.08 leg lengths, with no anatomy-specific reference
range. A seam is flagged when its sampled velocity gap exceeds four
times the mean interior velocity change and 0.04 normalization lengths
per cycle. These screens do not override the existing delivery gates.
Use the exact clip, frame and view in each finding to review it.
The GLB validity gate reports missing or ambiguous declared sockets and
socket nodes parented to a different bone than their exported metadata
specifies.

The exported-Beagle regression bakes the example's stock walk and changes
one set of tracks at a time before reimporting each variant. Its sample
grid has 46 intervals across 0.7632 seconds. The clean and seeded values
below are fixture evidence. No cross-species reference range is assumed.

| Measurement | Clean | Seeded | Location |
| --- | ---: | ---: | --- |
| Fore-left horizontal slip | 0.000031 leg lengths | 0.741092 leg lengths (0.156594 m) | Toe, frame 0 |
| Fore-left ground penetration | 0 | 0.447774 leg lengths (0.094615 m) | Toe, frame 12 |
| Tail-tip velocity gap | 0.125732 m/s | 3.548607 m/s | Frame 46, closure below 0.000001 m |
| Tail excursion | 0.177998 chain lengths | 1.900853 chain lengths | Tail tip, frame 22 |
| Pelvis-local trunk angular excursion | 0.649859° | 0° | Entire walk, feet displaced at most 0.000000027 m |

The same frozen clip produces no stiffness warning under a rigid-trunk
declaration. The [four-walker calibration](../../docs/creature-evidence/README.md#controls-and-faults)
also varies the two contact axes separately. Only five of the eight
10% input pulses produced measured errors above the 8% screen. Run the fixture and fault checks with
`cargo test --release --locked -p gb-tools --test behavior -- --nocapture`
from `rust/`.

## Clipping

Treat these as leads. The detector estimates penetration from ray exits
on the posed mesh and assigns a bone from the exit triangle. A fold inside
a larger connected surface can send a ray out through a different region.
For each collision shown on the sheet, the dense inspector takes every
triangle with at least one vertex dominated by the named bone. If the two
patches have a positive gap along any axis at the peak, the sheet says
"distant ray exit". In the event JSON, `depthInterpretation` is then
`distantRayExit` and `patchSeparation` gives the axis, time and a lower
bound on that gap in recipe units. Check the source patch for a local
fold before changing the motion. Overlapping boxes are inconclusive.

For undeclared findings, the original severity, `depth` and `depthOfHeight` remain for
compatibility. These values describe the sampled ray exit and its
fraction of rest height. The annotation applies only to the indicated
frame and patches. It does not prove continuous clearance.

Read `inspect.json` for the full names, clip, `peakTime` in seconds, one-based
row and `at` location in recipe units. Compare against neighboring frames
before changing a contact, limb mount or trajectory. A sheet showing only
the rest pose means no sampled event met both thresholds.

The clipping sampler checks 15 poses per second, at least six per clip. A bone pair
qualifies when a single frame has at least three affected vertices and a
median penetration of at least one clay voxel. `peakTime`, `peakVertices`
and `depth` describe the qualifying frame with greatest median depth. Ties
favor more affected vertices. `from` and `to` bound qualifying frames and
can include gaps. Each clip retains up to 12 ordinary events plus declared peaks.
`eventCount` counts those retained events across clips before the top-row
selection. In the full clipping diagnostics, each collision or ground
summary's `maxDepthOfHeight` uses all qualifying pairs before that cap.

Check rest fusion and joint range separately with `check` and `rom`.
A continuous surface intentionally shares the host's skin. For appendages
with a clay join, the fusion check uses the same root axis and `rootReach`
in recipe and export units. ROM collision warnings at a limited joint
apply only to its bend limits. Side and twist probes are informational.

### Inspect exported bends and simplified feet

For explicit `limbs[i].bendLimits[j]` pairs, `behavior.clips[clip].jointLimits`
measures the angle between consecutive spans at the reimport samples.
The rest plane travels with the incoming bone. A straight rest chain
without a usable bend plane allows either sign. A sampled excursion more
than 0.1 degree beyond both applicable bounds fails the clip gate and
reports the bone, path and worst instant. This numerical allowance covers
serialization and reconstruction noise. Family suggestions and individual
gait tuning fields are separate from these authored constraints. Between
samples and for axial twist, review the deformation directly.

`check` includes the behavior report and `deformedContacts` in its JSON.
In a build report look under `gates.behavior` and `game.deformedContacts`.
The latter compares the lowest dominant skin vertices on each simplified
LOD with the animated marker height. Compare the worst separation and the
minimum surface height with the fitted leg length. A missing patch is
reported separately. These surface observations are advisory.

### Skin boundaries in an exported clip

The GLB playback report includes `playback[].skinBoundaries`. At LOD 0,
the inspector groups triangle edges by the two dominant skin joints at
their endpoints, counts each indexed edge once and compares 17 poses
(including both endpoints) with the unanimated mesh.

For each region, `maxLengthWeightedAbsoluteStrain` is the largest sampled
sum of absolute length changes divided by the sum of rest lengths.
`peak` identifies the single largest absolute change in metres with its
signed change, time in seconds, primitive-local edge indices and length
ratio. Review that pose alongside rest in the same view. The two maxima
can occur at different times. Zero-length edges are counted separately.
These are observations without a calibrated cutoff. Empty regions can
mean a rigid asset or disconnected pieces. A shared dominant joint,
duplicated UV vertices or separate shells can hide a join from this
measurement.

## Body transfer on exported gaits

`inspect RECIPE --glb GAME.glb` also writes `body-N.png` per clip. It shows front and side views with the pelvis and chest paths, and one timeline of the support intervals and those paths' offsets. See [motion ops](motion-ops.md#body-transfer-on-a-gait). For one deformation fault with matched crops and a measured edit, use `motion deform --diagnose`, described in [motion ops](motion-ops.md#diagnose-one-fault-and-measure-one-edit).
