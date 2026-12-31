# Preview anatomy edits

`globberator rig resolve RECIPE` returns revision, actions, instances and fitted contacts. Revision binds the recipe to engine source; preview and final write require the same source/revision.

```sh
globberator rig resolve RECIPE --ops OPS.json --revision SHA
globberator rig resolve RECIPE --ops OPS.json --revision SHA --out NEXT.json
```

`OPS.json` is an edit array, including ordinary `apply` operations (`set`, `remove`). MCP `rig` action `resolve` takes recipe, ops and revision.

Use `swapTip` to change the tip of a limb or pair. The tip is a stock id
(`cap`, `hoof`, `foot`, `pad`, `claw`, `bird_foot`), your own shapes, or
`null` for none. `--limb fore --tip hoof` and `--limb fore --tip TIP.json` are
shortcuts. A part seated on a joint's socket takes your own shapes.

```json
[
  {"op":"swapTip","uid":"fore","tip":"hoof"}
]
```

`addPair` adds both sides from a complete limb item; this example uses existing quadruped spine stations.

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

`swapCore` replaces the body and reassigns direct mounts by UID (here a mirrored appendage to a core with fewer arms).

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

Preview reports `applicable`, `diagnostics`, added/removed/changed bones, available/lost actions, `validatedClips`, and orphan bindings by JSON Pointer. Repair orphans in the same edit from the source revision. Output requires successful resolution and selected clip baking.

`anatomy.instances`: instance UID, side, feature keys mapped to exported bones, anatomical host and transform-owning bone.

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
