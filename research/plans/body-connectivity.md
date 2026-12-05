# Body connectivity plan

Status: proposed, not implemented. `separate`, `connectivity` and `--drop-degenerate` do not exist yet.

Make the fused body mesh one connected piece unless the recipe declares otherwise. Report every exception with enough detail to trace it to a part, limb or fusion step. Keep removal of geometry opt-in.

## Evidence

The measurements below come from test rigs built with `tests/rigs.py` (`_trunk` plus `_leg_pairs` with `leg_digitigrade` legs) at `final` quality on Blender 5.2 with the framework at `70a5bf2`.

- **Skin mode, legs with `foot_hoof`, plus `muzzle`, `bulge`, `cheek` and `brow_ridge`.** The skin mesh had 11 connected pieces: the body, 4 hoof cuffs of about 2,400 vertices each and 6 slivers of 3 to 5 vertices near the hooves.
- **Isolation.** The trunk alone gave 1 piece. Trunk and legs without a tip gave 1 piece, because library legs go to the details mesh. Adding `foot_hoof` gave 5 pieces: the body and 4 cuffs. All pieces and slivers were present directly after the voxel remesh, before smoothing and decimation.
- **Slivers.** They appeared when the `muzzle` lowered the fusion voxel size and thin cuff geometry broke into sub-voxel fragments.
- **Bend.** With `fore_2` bent 35° and `fore_3` bent −35°, the cuff stays a separate ring around the ankle. A visible step at rest becomes a bulge at the bend, with streaking on the leg above it.
- **Metaball mode, same legs and hooves.** The skin is 1 piece, but its lowest point is at 0.069 against 0.025 in skin mode. `MetaballBuilder.fuse` builds the skin from field elements only when there is no core, so the cuff added to `skin_prims` is dropped without a warning.
- **Scope.** 20 of the 40 catalog tips have a `skin` region, including `foot_hoof`, `paw_padded`, `foot_grasping` and `hand_basic`.
- **Shipped example.** The Beagle example built with its pinned runtime on Blender 4.3 gives a 1-piece `Beagle_skin`. Its 15 detail pieces (paws, nose, ears, eyes) are intentional rigid details.
- **Joining comparison.** With parts placed 0.10 outside their hint offset, attached parts were 1 of 4 in skin mode, 1 of 4 in metaball mode, 2 of 4 in solid mode and 4 of 4 with a prototype that seats skin parts against the body. Seating parts that were already attached over-buried them, so the rule must leave attached parts alone.

## 1. Route a tip's skin region to the leg that carries it

In `Builder.place_tips`, a tip region with slot `skin` goes to `skin_prims` unless the builder uses rigid surfaces. When the limb itself is a library leg that is emitted as a detail, the region has nothing to fuse with. Send it to the details mesh with the tip's end bone instead, and keep current behavior for limbs that are fused into the body.

The same change fixes metaball mode, because the cuff no longer depends on `skin_prims`. Confirm that the cuff in the details mesh keeps its blended weights across the ankle, or replace them with weights that follow the leg's last two bones. Check that the cuff still covers the leg-to-tip join at rest and at the bend.

## 2. Report connectivity in the build report

Add a `connectivity` entry to the build report:

- **Body pieces.** For each connected piece of the fused skin after the main body: vertex count, centre, size, dominant bone, nearest part or limb UID, and a label.
  - `degenerate`: smaller than one fusion voxel in every direction or with no enclosed volume.
  - `detached`: any other piece.
- **Part joins.** For each attached part: the smallest distance from its placed geometry to the main body piece, and whether it touches. This covers solid mode and rigid details, where a piece count cannot distinguish a floating part from a seated one.

Count pieces by welded position, as the joining comparison harness did, so seams do not split pieces.

## 3. Declare intentional separation

Accept `"separate": true` on a recipe part or limb in `recipe.normalize`, and allow it through `pf apply` ops. A body piece or join gap traced to a declared entry is reported as `declared` rather than as a finding. Step 6 skips declared parts.

## 4. Add opt-in removal of degenerate pieces

Add `pf build --drop-degenerate` and an equivalent recipe setting. When enabled, remove only pieces labelled `degenerate` after fusion, and list what was removed in the report. Never remove `detached` pieces. Off by default.

## 5. Surface findings in review and the audit

Add undeclared `detached` pieces, floating parts and kept `degenerate` pieces to `pf review` findings. Require no undeclared connectivity findings for an asset audit to report `measured`. Show the counts in the build warnings so a build without review still shows them.

## 6. Seat skin parts that sit off the body

At placement, for a skin-mode part without an explicit mount, measure the signed distance from its base to the body. If the base is outside the body, move the part inward along the surface normal just far enough for the base to sit a small margin inside. Leave parts that already touch the body unchanged, cap the move at half the part's depth, and skip parts declared `separate`. Record each move in the report so an agent can see that an offset was corrected.

## 7. Tests

- Hoof, padded-paw and hand rigs in skin and metaball mode: one body piece, and the tip's cuff present and covering the ankle at rest and with the last two leg bones bent.
- A recipe with a part declared `separate` placed off the body: reported as declared, not seated, and the audit still passes.
- A recipe that produces slivers: reported as `degenerate` by default, removed only with `--drop-degenerate`.
- A skin part offset 0.10 outward is seated and touching. A part already touching is not moved.
- The full suite on Blender 4.3, 4.5 and 5.2.

## Open questions

- Whether the cuff should keep its blended weights in the details mesh or take rigid weights from the leg's bones. Decide from the bend renders.
- The sliver size threshold relative to the fusion voxel. Calibrate on the test rigs and the shipped examples.
- Whether seating should also apply in metaball mode, where soft parts are field elements and already blend.
