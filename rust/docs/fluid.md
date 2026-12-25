# Estimate the loads of water and air

Use this optional diagnosis on an already authored free-motion clip. It shows
where the chosen motion pushes against a uniform medium, whether the rest
volume would float or sink, and the additional force that the clip may still
need. It does not make a new gait, change a pose, or bake animation.

```sh
globberator motion fluid RECIPE --clip swim --medium water --in-place --velocity 0,0,1 --out fluid.json
globberator motion fluid RECIPE --clip fly --medium air --in-place --velocity 0,0,3
globberator motion fluid RECIPE --clip swim --medium water --in-place --flow 0,0,-0.3 --from 0.4 --to 0.8
```

The medium is uniform and the whole selected body is immersed in it. Grounded
intervals (including a declared ground span between keys) are not supported in
this first estimate. That does not mean the action is physically invalid.
Choose a genuinely free interval. There is no waterline, partial immersion,
shore, wake, shelter behind another part, added mass, aerodynamic circulation,
or interaction of the fluid with itself.

## Set the medium and the journey

| Option | Default | Meaning |
| --- | --- | --- |
| `--medium water\|air` | required | illustrative densities of 1000 or 1.225 kg/m³ |
| `--density` | by medium | kg/m³; zero disables the fluid loads for a control |
| `--normal` | 1 | dimensionless local pressure coefficient |
| `--tangent` | 0.01 | dimensionless tangential resistance coefficient |
| `--flow X,Y,Z` | 0,0,0 | world medium velocity, m/s |
| `--in-place` | off | replace recorded external journey, not the clip's own local pose tracks |
| `--velocity X,Y,Z` | 0,0,0 | with in-place, explicit external body velocity, m/s |
| `--columns` | 120 | columns for the existing rest-volume measurement (20–400) |

These coefficients are starting values, not measured material properties of an
animal. The recipe's scale determines metres. A recorded clip journey includes
its actual direction and turns. If the clip has only a nominal speed and not a
recorded path, say explicitly how the in-place motion travels. A nominal speed
is never added twice or silently treated as a measured world trajectory. Authored
local bone tracks, including pelvis translations, always play.

Each selected key interval (and the exact requested start/end) is evaluated
at its midpoint. The panel geometry is the finished posed clay with skin and
morph motion; panel centroid velocity comes from the actual posed endpoints.
For a triangle of area (A), unit normal (n), and velocity relative to the
medium (v), the normal and tangential terms are
`-.5*density*normal*A*dot(v,n)*abs(dot(v,n))*n` and
`-.5*density*tangent*A*length(v_t)*v_t` where `v_t` is the tangential
velocity. This signed pressure works from either side, including membranes,
and does not depend on triangle winding. It can overestimate loads on
overlapping panels and the back of a solid. The transverse component is the
part of local pressure not parallel to local relative velocity, **not a measured
airfoil lift**. The dense clay's finite triangulation can create small
lateral forces even on a nominally symmetric body; treat small side forces
as numerical noise, not physical sideways thrust, and check convergence
with a refined clay size before interpreting them. A moving fin can impart horizontal force; the prescribed motion
supplies its energy. Increase authored clip fps to resolve very rapid motion.

Archimedes' buoyancy is density × 9.81 × the disjoint closed **rest** volume
from [rig mass](mass.md), applied at each bone's moving volume centre.
The rest mass and volume approximation does not measure changing displaced
volume during deformation; animated bone scale, open skin or ambiguous volume
make the overall buoyancy unavailable. Open surfaces can still have panel loads.
An absent buoyancy or residual is not zero buoyancy or perfect balance.

## Read it

- `pressure`, `buoyancy`: time-weighted signed mean force (N) and torque (Nm)
  as world vectors, separate maximum magnitudes, the vector and time where
  each happens, and mean/peak power in watts. Pressure also gives the local
  drag and transverse contributions. Relative pressure power is dissipative;
  power on the body can be positive when the current carries it.
- `bones` shares each triangle among its skin influences, and receives the
  bone's rest-volume buoyancy. `regions` shares the same panel loads by the
  triangle's vertex regions. These are two views of the same loads, not added
  together. Use the largest loads and times to inspect the corresponding pose.
- `mass`: kg and closed rest-volume estimate, its column width/spread, and
  reasons when a complete buoyancy estimate isn't available.
- `meanUpwardWeightShare`: upward fluid force divided by weight, only if
  reliable. Negative means the fluid pushes down.
- `unaccounted`: additional signed force required by the authored translational
  COM acceleration after gravity and estimated fluid force. It uses a central
  difference of neighboring interval-average COM velocities at midpoint
  times; uncertain mass/volume, short clips and the first/last intervals have
  no estimate. This is not inverse dynamics or torque balance. Compare with
  [motion balance](balance.md) for the loads that a clip otherwise needs.
- A named `--out FILE` contains every interval and all region/bone summaries;
  the normal response shows the largest groups. Torque uses the instantaneous
  estimated COM, or a labeled posed vertex-average point if mass is incomplete.

The work is bounded by the number of triangles, vertices and intervals. For a
crowded asset, shorten the selected interval or use coarser `--voxel` clay.
The ordinary `try`, build and exported GLB are unchanged. This is one-way
analysis of the prescribed movement, not a force coupled back into a solver.
