# Phase B socket pilots

Historical socket pilot results. Read when changing the wrist or ankle socket system.

The fixtures use meters, +Y up and +Z forward. Each pair is authored on anatomical left (+X). The two neutral hosts are the suite's upright tube and its four-legged raised-hock rig. The views below come from exported and reimported GLBs. Reference measurements and tolerances are in the Phase A spec cards.

| Pilot | Measurement on the default mesh | Result |
| --- | --- | --- |
| Grasping wrist | Wrist to extended middle fingertip along local +Z | 0.176 m, about 59% of upper-arm length (target 54–62%) |
| Metacarpals | Transverse breadth near the metacarpal heads, excluding the thumb | 0.079 m, about 45% of extended length (target 40–48%) |
| Knuckle support | Maximum distal extent of the backs of index, middle and ring middle phalanges | All three within 0.002 m of one plane at full knuckle flexion. The thumb and tucked fingertips clear it. |
| Digitigrade paw | Vertical spread of central pad and two middle digital pads | Under 1 mm at default scale. The foot is level below the raised hock. |
| Sculpted padded paw | Same three support regions | Under 1 mm at default scale following adjustment to digital pad thickness. |

The first wrist pilot left a projecting hand stump where the forearm entered from the side. The revised arm approaches the wrist from above, the overlapping wrist tapers, the palms face the thighs, and the thumbs point forward. A narrow crease remains visible in the palm views. The initial bare-foot view showed a projection at the back of the ankle. The tendon now enters the distal shank closer to the socket.

![Neutral wrist and ankle pilot from eight directions](hand-foot.jpg)

![Isolated left and right hands, palm and back](wrists.jpg)

![Raised hocks and forward-facing paws from eight directions](paw.jpg)

![Joint-limit poses of the two hosts](joint-limits.jpg)

The six extracted tips and `hand_basic` passed the qualification tool’s control-boundary mesh, deterministic rebuild, triangle-budget and GLB reimport checks.

The limit views set each inner joint to its published minimum or maximum. The tips stay on their terminal joints. At the simultaneous maxima the shanks and thighs overlap in silhouette, particularly on the digitigrade rig. These extremes remain relevant to the limb and motion work in Phases C and F.

## Pincer decision

Keep the cheliped integrated. Its carpus, propodus and moving finger share a chain with a pivot inside the claw. Its asymmetry control changes the bulk of the opposing claws. The portable pincers carry a self-contained hinge parented directly to the wrist. A static comparison showed crossed tips on the compact pincer at rest. Reducing the curvature keeps the opposing finger clear as it opens. The crescent pincer retains its broader jaw and recurved tips.

![Integrated and portable pincers at rest, partly open and fully open](pincers.jpg)

## Defaults

| Family | Tip |
| --- | --- |
| Grasping arm | `hand_basic` |
| Plantigrade leg | `foot_plantigrade` |
| Digitigrade leg | `paw_digitigrade`, with an optional medial dewclaw |
| Sprawling leg | `foot_sprawling`, with three to five digits |
| Jumping leg | `foot_anuran` |
| Bird leg | `foot_avian` |
| Arthropod leg | `tarsal_hook` |

The hydrostatic arm and flexible tail families retain bare ends by default. The authored socket and each tip's accepted kinds and nominal radius are discoverable through `pf.py describe`. The library matrix exercises every compatible family and tip on a rotated host. The regression suite checks mirroring, pivot motion, radius scaling, migration, hand proportions and pad contact.
