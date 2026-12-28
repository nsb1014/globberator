# Preview anatomy edits

Run `globberator rig resolve RECIPE` to read the recipe revision, available
actions, resolved instances and fitted contacts. A revision binds the recipe
to the Rust engine source. Use the same source recipe
and revision for both the preview and the final write.

```sh
globberator rig resolve RECIPE --ops OPS.json --revision SHA
globberator rig resolve RECIPE --ops OPS.json --revision SHA --out NEXT.json
```

`OPS.json` contains an array of edits. The resolver also accepts the
ordinary `apply` operations, such as `set` and `remove`, in the same
transaction. MCP exposes this workflow through the `rig` tool with action
`resolve`, the source recipe path, the `ops` file path and `revision`.

Use `swapTip` to change the tip of a limb or pair. The tip is a stock id
(`cap`, `hoof`, `foot`, `pad`, `claw`, `bird_foot`), your own shapes, or
`null` for none. `--limb fore --tip hoof` and `--limb fore --tip TIP.json` are
shortcuts. A part seated on a joint's socket takes your own shapes.

```json
[
  {"op":"swapTip","uid":"fore","tip":"hoof"}
]
```

Use `addPair` with a complete limb item to add both sides. This example
uses existing spine stations from a four-legged recipe. Check the
target recipe's stations, existing mounts and side clearance first.

```json
[
  {"op":"addPair","item":{
    "uid":"middle","role":"foreleg","tip":{"part":"paw_digitigrade"},
    "mount":{"bind":["r1","r2",0.85],"theta":-27,"depth":0.8},
    "segments":[[0.01,-0.24,-0.12],[0,-0.25,0.05],[0,-0.17,0.03]],
    "radii":[0.085,0.062,0.046,0.036]
  }}
]
```

Use `swapCore` to replace the body and reassign direct mounts by UID.
This example moves a mirrored appendage from one trunkless body to
another with fewer arms.

```json
[
  {"op":"swapCore","body":{"part":"radial_body","params":{"arms":5,"shapes":[
      {"type":"ellipsoid","center":[0,0,0],"radii":[0.3,0.12,0.3]}]}},
    "mounts":{"appendage":{"socket":"arm_1"}}}
]
```

When moving to an axial core, include its `spine` stations and, if needed,
its `rigSpine` bone definitions in the edit. Supply compatible mounts
for items carried by the core. A core swap can also invalidate the scale
landmark, so use `set` to change `scale.measure` or `scale.metersPerUnit`
when the preview reports a scale diagnostic.

Inspect `applicable`, `diagnostics`, added, removed and changed bones,
available and lost actions, and `validatedClips`. The resolver reports
orphaned bindings with JSON Pointers into the candidate. Update an orphan
in the same edit and rerun from the source revision. The output file is
written only after the candidate resolves and its selected clips bake.

`anatomy.instances` gives each physical instance a UID and side. Its
feature keys map to exact exported bone names. Each instance also reports
its anatomical host and the bone that owns its transform. Use the
resolved contacts and fits to judge the new geometry; inspect affected authored clips.

## Edit the tree

Use the same revision/preview workflow for these operations:

| Op | Fields | Effect |
| --- | --- | --- |
| `insertJoint` | `item`, optional `adopt` | Add one joint; `adopt` lists children to move under it |
| `branch` | `from`, `joints` | Grow a chain from a joint or bone; each item defaults its parent to the previous one |
| `splitJoint` | `joint`, `id`, optional `fraction` (0.5) | Insert `id` part-way along the segment into `joint`. A mirror moves to the new top |
| `reparent` | `joint`, `parent`, optional `keep` | Move a joint and its subtree under another parent |
| `detachJoint` | `joint`, optional `to` (`root`), optional `keep` | Move a joint onto a generated bone |
| `mirrorJoint` | `joint`, optional `value` (true) | Turn the subtree's mirror on or off |
| `removeJoint` | `joint`, optional `subtree` | Remove a joint. Its children move to its parent, or go with it when `subtree` is true |

`keep` is `world` by default: `at` and `rotate` are recomputed from the placed
joint so it and its subtree keep their world rest position and authoring
axes. `keep: "local"` keeps the numbers and moves the subtree with its new
parent.

`rig.restMoved` means that a joint can't stay where it was, for example when a mirrored
tree moves to a parent with another middle. Choose a parent with the same one, or add
`"allowMove": true`. The preview then lists the joints under `moved`.

The preview's `reach` lists everything that an edit touches. When you remove or rename a
joint, say with `remap` which joint takes its place in clips, pivots, links, glides, skin
paint, parts, anchors and declared deformations:

```json
[{"op": "removeJoint", "joint": "fin_mid", "remap": {"fin_mid_L": "fin_L", "fin_mid_R": "fin_R"}}]
```

Without it the edit is refused, and the preview names what would be left over. If the new
name already has a track or pivot, add `"replace": true` to overwrite it.
