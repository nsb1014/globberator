# Design a creature from a brief

Start with the features someone would recognise in silhouette. Use the
brief and any supplied views to decide how the animal carries its weight
or propels itself. For a text-only brief, make reasonable assumptions and
revise them when you see the blockout.

A four-legged burrower might need wide shoulders, short forearms and a low
head. Examine the available mounts and author digging claws. A generic
limb chain can work if the joints reach the ground in the intended stance.
Changing the feet alone would leave the shoulder height and stride unresolved.
Start from `blank` and build the anatomy the brief calls for.

## The blank template

Every creature starts from `new`. It writes a short trunk with two stations, `r0` at the rear and
`r1` at the front, and the bones `pelvis` and `chest`. You can rename or replace them. There are no
limbs, parts or clips. Optionally select clips with `motion.include`. If omitted, as below, the recipe exports only the clips named in `motion.clips`; if neither is given, it exports no animation.

Stations can bend the trunk sideways, roll its section or give each side its
own extent, as [trunk frames](trunk-frames.md) describes. For a standing biped,
see [upright mount directions](trunk-frames.md#an-upright-body) before placing
limbs and the face. A recipe can also
declare its own branched, mirrored or station-bound joints with limits, as
[joint trees](skeleton.md) describes.

For a body with no trunk, such as a star or a jelly, preview `swapCore` with
`rig resolve --ops OPS.json --revision SHA`, as
[topology edits](topology-edits.md) describes. The swap removes the
stations and the `pelvis` and `chest` bones.

## Worked example — a reed swimmer

The brief asks for a limbless swimmer with a broad, flat prow that slips
under reeds and a thin tail that sweeps sideways. Give the front most of
the width and leave several joints behind it for the travelling bend.
A continuous body can carry this design without separate feet or fins.

```sh
globberator new --template blank --name Reed --out reed.json
```

Save the following as `shape.json`. The geometry stations and spine hierarchy run from nose to tail so the
tail can bend behind the front of the body.
The widest station sits just behind the nose, where its width is four
times its height. These proportions are design choices for this brief.

```json
[
  {"op":"set","path":"spine","value":[
    {"id":"s4","y":0.5,"z":0.45,"w":0.18,"h":0.055},
    {"id":"s3","y":0.5,"z":0.25,"w":0.28,"h":0.07},
    {"id":"s2","y":0.5,"z":-0.1,"w":0.09,"h":0.08},
    {"id":"s1","y":0.5,"z":-0.5,"w":0.045,"h":0.06},
    {"id":"s0","y":0.5,"z":-0.9,"w":0.025,"h":0.045}
  ]},
  {"op":"set","path":"rig.spine","value":[
    {"name":"head","station":"s4"},
    {"name":"chest","station":"s3"},
    {"name":"pelvis","station":"s2"},
    {"name":"tail","station":"s1"},
    {"name":"tail_tip","station":"s0"}
  ]},
  {"op":"set","path":"rig.constraints","value":{
    "pelvis":{"type":"hinge","axis":[0,1,0],"min":-15,"max":15},
    "tail":{"type":"hinge","axis":[0,1,0],"min":-25,"max":25},
    "tail_tip":{"type":"hinge","axis":[0,1,0],"min":-25,"max":25}
  }},
  {"op":"set","path":"motion","value":{"clips":{"swim":{
    "ground":false,"length":1.2,"loop":true,"tracks":{
      "bone:pelvis.rotation":[[0,0,0,0],[0.3,0,8,0],[0.6,0,0,0],[0.9,0,-8,0],[1.2,0,0,0]],
      "bone:tail.rotation":[[0,0,-12,0],[0.3,0,0,0],[0.6,0,12,0],[0.9,0,0,0],[1.2,0,-12,0]],
      "bone:tail_tip.rotation":[[0,0,0,0],[0.3,0,-18,0],[0.6,0,0,0],[0.9,0,18,0],[1.2,0,0,0]]
    }
  }}}}
]
```

```sh
globberator apply reed.json shape.json --out swimmer.json
globberator render swimmer.json --views side,top --out views
```

Check the top view for the taper and the side view for clearance under
the reeds. If the front looks bulbous, reduce the height of the front
stations while preserving their width. Reapply the revised operations
to the original recipe and render again before continuing.

```sh
globberator motion plan swimmer.json --clips swim
globberator build swimmer.json --out game
```

Play the GLB from above. Check that the tail sweeps sideways and the wide
front stays steady enough to enter a gap. If the bend starts too far
forward, revisit joint placement and [motion controls](motion-controls.md).
For a full delivery, see [review and deliver](review.md).

### Remove a field without removing its part

`apply` can delete a field with `{"op":"remove","uid":"skull","path":"mount.frame"}`
or a root path such as `{"op":"remove","path":"/parts/0/mount/frame"}`.
Use only `uid` (no path) to remove an entire part, limb or spine station.
A path must already exist; an array element is removed, not replaced with null.
For `set`, supply `value` explicitly, including null if that is what you mean.

A part mounted `on` another part now honors its top-level `offset` in
the host mount frame, even without an explicit orientation. Recipes that
previously contained an ignored offset may move on rebuild; remove that
offset if the original placement was intentional. Existing `params.offset`
still works independently.
