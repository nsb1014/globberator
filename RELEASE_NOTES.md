# Migration notes

## Removed named limb tips (#300)

The legacy `limbs[].tip.part` names `cap`, `hoof`, `foot`, `pad`, `claw`,
`bird_foot` and `paw_digitigrade` are no longer supported. Loading an old
recipe identifies its retired tip path and refuses it; there is no automatic
conversion. This records the previous geometry for maintaining existing
assets, not anatomy presets, starter recipes or a recommended design.

### Historical normalized geometry

For the first six names, the retired implementation used
`u = last(limb.radii, default 0.03) × tip.params.size (default 1) × limb.scale (default 1)`.
The following are the former ordered shapes and contact coordinates in units
of u. The native `prims` representation expects explicit values in recipe
units: multiply every coordinate and radius by u. These values are relative
to the terminal joint, +Y up and +Z forward before the tip frame and mirroring.
E denotes an ellipsoid (center; radii), C a round cone (a; b; r). The historical
fallback blend is 0.03 in **recipe units**, not multiplied by u. If an old
preset supplied explicit compatible params (including shapes or contacts),
those fields replaced the generated defaults wholesale. Preserve those values
rather than applying the fallback. Remove the retired size factor after it has
been applied to the generated values. Retain any authored forward/up and
contactMode settings.

| Former name | Ordered primitive values | Heel ; toe |
| --- | --- | --- |
| cap | E([0,-0.2,0.1]; [1.05,1,1.15]) | [0,-1.2,-0.2] ; [0,-1.2,0.4] |
| hoof | C([0,0.2,0]; [0,-0.9,0.25]; [1,1.25]) | [0,-2,-0.35] ; [0,-2,0.85] |
| foot | E([0,-0.6,-0.3]; [0.9,0.6,0.9]), E([0,-0.6,1.2]; [1,0.6,2.2]) | [0,-1.2,-0.3] ; [0,-1.2,2.8] |
| pad | E([0,-0.4,0.15]; [1.15,0.55,1.2]), E([0.55,-0.6,1.05]; [0.3,0.25,0.25]), E([-0.55,-0.6,1.05]; [0.3,0.25,0.25]), E([0,-0.6,1.25]; [0.3,0.25,0.25]) | [0,-0.88,-0.45] ; [0,-0.84,1.2] |
| claw | C([0,0,0]; [0,-1.4,0.9]; [0.75,0.12]) | [0,-1.45,0.75] ; [0,-1.5,1] |
| bird_foot | C([0,0,0]; [-1.3,-0.8,3]; [0.5,0.2]), C([0,0,0]; [0,-0.8,3.4]; [0.5,0.2]), C([0,0,0]; [1.3,-0.8,3]; [0.5,0.2]), C([0,0,0]; [0,-0.8,-1.6]; [0.45,0.2]) | [0,-1,-1.5] ; [0,-1,3.4] |

The former `paw_digitigrade` used
`s = 1.15 × tip.params.size (default 1) × limb.scale (default 1)`, independent
of the last limb radius. Its ordered primitives were:

* One loft, across +X, with rows [x,y,z,width-radius,thickness-radius]:
  [0,0.022,-0.012,0.033,0.03], [0,-0.008,0.012,0.046,0.036],
  [0,-0.026,0.04,0.058,0.033], [0,-0.031,0.066,0.054,0.027]; blend 0.022.
* E([0,-0.047,0.036]; [0.04,0.013,0.026]), blend 0.012, tone 0.36.
* For each (x, reach, lift), in order:
  (-0.046,0.1,0), (-0.016,0.122,0.004), (0.016,0.122,0.004), (0.046,0.1,0),
  the following three shapes:
  * C([0.85x,-0.022,reach-0.07]; [0.95x,-0.012+lift,reach-0.038]; [0.022,0.021]), blend 0.016.
  * C([0.95x,-0.012+lift,reach-0.038]; [x,-0.043,reach-0.004]; [0.021,0.018]), blend 0.010.
  * E([x,-0.05,reach-0.01]; [0.016,0.01,0.017]), blend 0.008, tone 0.36.
* If the former dewclaw toggle was true or numeric ≥0.5, one extra
  C([-0.04,0.03,0]; [-0.048,0.006,0.026]; [0.013,0.01]), blend 0.010.

Multiply the paw coordinates, radii, contact points **and** shape blends by
s; leave tone unchanged. Its contacts were heel [0,-0.06,0.036] and
toe [0,-0.06,0.112] before scaling. The paw had no own tip bone: all these
shapes followed the limb's terminal bone. The default terminal-mesh contact
mode is unchanged. This history does not add a sole marker or create hinges.

For the paw only, custom skewed frames can differ: the old paw normalized
forward/up independently and mirrored its local lateral axis; ordinary
`prims` constructs an orthogonal tip frame and mirrors the world X
component. Very small radii or floating-point rounding may also differ
because of `prims` radius clamps and arithmetic. Old paw shape tags were
side-specific (`paw_L`, `paw_R`); a plain authored tip uses the tip UID
tag instead. A migrated asset using old tags in material/region selection
needs that metadata reconciled separately. No named design now infers stance;
explicit `limb.stance` remains optional metadata, not a motion solver or a
planting instruction. Measured contact and authored motion remain independent
of the retired names.
