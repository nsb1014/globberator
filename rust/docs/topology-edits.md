# Preview anatomy edits

`globberator rig resolve RECIPE` reports the revision (recipe and engine source), actions, instances and contacts. Preview and write require the same revision and source. OPS is an array including ordinary apply set/remove operations. The MCP rig action resolve takes recipe, ops and revision.

```sh
globberator rig resolve RECIPE --ops OPS.json --revision SHA
globberator rig resolve RECIPE --ops OPS.json --revision SHA --out NEXT.json
```

swapTip accepts stock cap, hoof, foot, pad, claw or bird_foot, custom shapes or null. Use `--limb fore --tip hoof` or `--tip TIP.json` as shortcuts. A socket-seated part accepts custom shapes.

```json
[
  {"op":"swapTip","uid":"fore","tip":"hoof"}
]
```

addPair adds a complete limb on both sides:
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

swapCore replaces the body and direct mounts by UID. An axial core needs spine, optional rigSpine and compatible mounts. A scale diagnostic can be resolved by setting scale.measure or scale.metersPerUnit.
```json
[
  {"op":"swapCore","body":{"part":"radial_body","params":{"arms":5,"shapes":[
      {"type":"ellipsoid","center":[0,0,0],"radii":[0.3,0.12,0.3]}]}},
    "mounts":{"appendage":{"socket":"arm_1"}}}
]
```

Preview reports applicable, diagnostics, added/removed/changed bones, available/lost actions and validatedClips. Repair orphan JSON Pointers in the same edit using the source revision. Output is written only after resolution and baking selected clips. anatomy.instances gives UID, side, exported bone feature mapping, host and transform owner.

## Edit the tree

| op | fields/effect |
| --- | --- |
| insertJoint | item, adopt? child list |
| branch | from joint/bone, joints (default parent previous) |
| splitJoint | joint,id,fraction=.5; insert along segment, mirror moves new top |
| reparent | joint,parent,keep? subtree |
| detachJoint | joint,to=root,keep? generated bone |
| mirrorJoint | joint,value=true subtree toggle |
| removeJoint | joint,subtree? true deletes descendants else children reparent |

keep defaults to world: recompute at and rotate to preserve rest position and axes. local retains their values and moves the subtree. rig.restMoved means the rest pose cannot be retained (for example, different mirror middles). Use a compatible parent or allowMove:true; the report lists moved joints. reach lists affected items. When renaming or removing, remap references in clips, pivots, links, glides, skin paint, parts, anchors and deformations:
```json
[{"op": "removeJoint", "joint": "fin_mid", "remap": {"fin_mid_L": "fin_L", "fin_mid_R": "fin_R"}}]
```

Missing remap is refused with a list of leftover references. An overlapping destination track or pivot requires replace:true.
