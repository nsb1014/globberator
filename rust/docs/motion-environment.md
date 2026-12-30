# Review motion in a scene

Paste this field into an authored clip with an explicit length:

```json
"scene": {
  "objects": {
    "ramp": {
      "shape": {"type":"box","size":[1,0.1,2]},
      "keys":[{"time":0,"position":[0,-0.2,0],"rotation":[10,0,0]}]
    }
  }
}
```

1. Look: `try RECIPE --clip walk` or `render RECIPE --clip walk --out DIR`.
   For the exact export, `render --glb FILE --scene-recipe RECIPE --clip walk --out DIR`.
   Film at normal speed: `video RECIPE --clips walk --out review.mp4`,
   or `video --glb FILE --scene-recipe RECIPE --clips walk --out review.mp4`.
   A scene clip has a fixed camera per clip, framed from up to 33 samples along
   the motion; a one-shot holds its final pose rather than repeating.
   `try RECIPE --clip walk --paths leg,head` shows all ghosts in one
   world frame. The scene is solid only at the first drawn time; subsequent
   moving or turning references have numbered local-axis markers matching the
   creature's poses. Each object is named once where its label fits.
   `--hold-still` is unsupported. If only one version in a before/after
   comparison has a scene, only the new paths are drawn and a note explains
   why; leave out `--paths` to compare the two versions in ordinary strips.
2. Find a point: `motion scene-query RECIPE --clip walk --object ramp --face +y --point 0,0 --time 0`.
   Returns world metres, grounded recipe point, unit normal and tangent.
3. Measure: `motion scene-audit FILE --recipe RECIPE --clip walk --out audit.json`.
   The compact summary shows the most interior triangles per object/LOD and
   sampled first/last positive times; the file keeps all sampled rows.

Positions and dimensions are metres, +Y up, +Z forward, after grounding.
Rotation is [x,y,z] degrees (same YXZ turn order as clip tracks);
omit it for no turn. Keys start at 0 seconds; interpolate position linearly
and orientation by shortest arc, then hold. Looping object poses must close.
Boxes are centered; a cylinder's `{"type":"cylinder","radius":0.05,"height":0.8}`
is capped on local Y. Add keys for moving objects.

Box face coordinates run cyclically (±x: y,z; ±y: z,x; ±z: x,y).
Cylinder caps ±y use x,z; `side` uses angle radians and local height metres.

The scene stays world-fixed with baked travel, or moves by inverse travel
for in-place motion. It is only a review reference: no scene enters the GLB.
Pictures hide the flat grid. For scene-only motion author `ground:false`;
keep `ground:[[0,1]]` for the flat portion of a transition.

Optional scene `"probes":[{"joint":"contact_fore_L","object":"ramp","face":"+y","point":[0,0],"start":0,"end":1}]`
associate exported joint markers with fixed local points, in seconds.
Audit measures the actual posed triangles and probe signed normal gap
(positive outside), tangent displacement between samples, and facing.
Keys, midpoints and interval boundaries are sampled on every LOD: advisory,
not continuous collision detection or a gate. It does not alter the animation.

## Hold directly onto an object

For a timed authored clip, use the same face and local coordinates as
`scene-query`:

```json
{"op":"hold","limb":"arm_L","to":"scene:ramp",
 "at":{"face":"+y","point":[0,0]},"start":0.2,"end":0.8,"ramp":0.1,"turn":true}
```

The existing hold solver follows the material point in metres as the object
moves and turns. `turn:true` preserves relative grip orientation at attachment. For a leg, `turn:"sole"` aligns the rest sole to the named face at attachment, preserving its projected heading; the hold then follows that face. This is the default for a finite-scene leg hold without either `turn` or `point`; explicit `turn:true`, `turn:false` or a custom point alone keeps authored orientation intent. If limits prevent alignment, the final facing report shows the miss.
`point:[x,y,z]` on the operation selects the grip in grounded rest recipe
units (default: the sole for a leg, otherwise the end joint). Specify a point
for another grip, such as the palm.
The normal hold strength, ramp and reach limits still apply. The final hold
report measures position and facing after refinements. Use a scene probe to
measure signed surface gap and slip in exported playback.

Use a scene object instead of a helper joint when a perch or platform is
only an external movement reference. A helper joint remains useful for a
prop that belongs to the exported rig. The scene does not become skin, a
bone, or a GLB mesh. No collision avoidance or motion is invented.

Copy, mirror, blend, and retime of a scene clip are unsupported: author the
destination scene and hold directly.


## Balance on finite terrain

`motion balance RECIPE --clip CLIP --friction 0.5` measures the authored
movement against the scene, even when `ground:false` excludes the infinite
floor. Feet do not need holds: posed skin within 1% of body height of a
finite surface is inferred as possible support. This is not exact contact:
check the reported gap, especially for a large creature. The solver uses
actual surface heights and outward normals in the
friction-limited, push-only force solve; explicit reached non-leg holds
can grip. Strongly intersecting limb patches are not standing contacts.
The uppermost possible support is not inferred beyond a finite edge.
Unlike flat-ground footing, mixed heights and normals don't have a single
level support polygon; inspect the missing force/twist instead. For a
common normal, gripNeeded describes the friction needed along it. The
sceneSupport report measures selected skin samples' signed-gap magnitude
and tangent slip in the object's local frame, only where the same
selected vertex is present in adjacent samples. It does not model dynamic
sliding, frictional reaction during a solve, or every intervening instant.
A finite scene is evaluated over its authored clip, not a translated
repeat on an invented duplicate scene. The agent chooses the body pose,
swing and contact timing; neither balance nor sole alignment moves the
pelvis for you.
