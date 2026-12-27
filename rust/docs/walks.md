# Design and refine locomotion

One action can be fast to author without accepting an unsuitable canned motion.
Build the action for the rig's actual proportions, contacts and joint ranges.

- Decide the target travel, support sequence and body transfer from the brief
  and available reference. For an aquatic or aerial action, set `ground:false`.
- Use direct [joint tracks and ops](motion-controls.md) when exact poses or
  distinctive choreography matter. A traveling wave of local rotations can
  drive a tail or fins without a default swim.
- For a periodic ground action, a [support schedule](gaits.md) coordinates
  actual supports. Declare groups, touchdown phases, duty, cycle period or rate,
  and stride. No gait is selected from the clip name. The scheduler is optional,
  and a numerical feasibility result does not establish an animal's natural gait.

## Coordinate a walk to the body

The explicit schedule invokes the shared contact solver. On three or more
supports it coordinates body transfer. `motion.massCenter` may specify a
recipe-space center of mass when appropriate. Review the plan's support
intervals, requested/attainable travel and feasibility. If a joint cannot
reach the next plant, inspect its declared axis, allowed range and actual
reach rather than widening it arbitrarily.

```sh
globberator motion plan RECIPE --clips ACTION
globberator try RECIPE --clip ACTION --views side,front --paths leg,body
globberator motion balance RECIPE --clip ACTION --out balance.json
```

The report can show `wholeBodyCorrection` and the measured
`behavior.clips.ACTION.ground.support`. These are diagnostic observations,
not required pose targets. The body should move deliberately as weight shifts;
watch the actual result at normal speed.

## Secondary motion

Explicit `dynamics` on a chain can add bounded follow-through; no tail or
other limb moves by default. Use [swing](swing.md) for optional physics-assisted
motion refinement. Key the main arc first, then examine the actual skin during
extreme bends and the transition between supports.

## Review a stride or stroke

Use a fast preview to improve the silhouette, momentum and timing; check scene
travel and local pose closure separately. Compare each intended action with
its reference, not another animal's preset. Run the full checks on the final
export and inspect any physical diagnostics. Correct the pose, anatomy or skin
as needed before delivery.
