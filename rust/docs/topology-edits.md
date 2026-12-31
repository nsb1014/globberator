# Preview anatomy edits

`globberator rig resolve RECIPE`: revision (recipe+engine source), actions, instances, contacts. Same revision/source for preview/write; OPS array incl ordinary apply set/remove. MCP rig action resolve recipe/ops/revision.

```sh
globberator rig resolve RECIPE --ops OPS.json --revision SHA
globberator rig resolve RECIPE --ops OPS.json --revision SHA --out NEXT.json
```

swapTip: stock cap/hoof/foot/pad/claw/bird_foot, custom shapes or null. --limb fore --tip hoof/TIP.json shortcuts. Socket-seated part accepts custom shapes.

```json
[
  {"op":"swapTip","uid":"fore","tip":"hoof"}
]
```

addPair complete limb both sides:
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

swapCore body + direct mounts by UID; axial needs spine, optional rigSpine; compatible mounts. Scale diagnostic → set scale.measure/metersPerUnit.
```json
[
  {"op":"swapCore","body":{"part":"radial_body","params":{"arms":5,"shapes":[
      {"type":"ellipsoid","center":[0,0,0],"radii":[0.3,0.12,0.3]}]}},
    "mounts":{"appendage":{"socket":"arm_1"}}}
]
```

Preview applicable/diagnostics/added-removed-changed bones/available-lost actions/validatedClips; orphan JSON Pointers repair within edit, source revision. Write only resolved and selected clips baked. anatomy.instances: UID/side/export bone feature mapping/host/transform-owner.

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

keep=world (recompute at/rotate preserve rest/axes), local retains numbers/moves subtree. rig.restMoved unable to retain rest (e.g. mirror middle differs) → compatible parent or allowMove:true (report moved). reach all affected. Rename/remove references remap clips/pivots/links/glides/skin paint/parts/anchors/deformations:
```json
[{"op": "removeJoint", "joint": "fin_mid", "remap": {"fin_mid_L": "fin_L", "fin_mid_R": "fin_R"}}]
```

Missing remap refused with leftovers; overlapping destination track/pivot needs replace:true.
