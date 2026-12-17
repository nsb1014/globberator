# Horned cat: expected clips, motion sources and unknowns

## Expected clips (standard animated creature GLB)
| Clip | Kind | Source |
| --- | --- | --- |
| idle | loop | library `pawed_quadruped.standing` (ready, native) |
| walk | loop | library `pawed_quadruped.walk` (ready, native) |
| trot | loop | quadruped gait engine (provisional; inspect bake) |
| gallop | loop | library `pawed_quadruped.canter`/`gallop` (ready, rust): felids use a rotary gallop |
| sniff | loop | quadruped fallback (provisional) |
| eat | loop | authored with direct bone controls; pose reference `pawed_quadruped.eat` |
| lie | loop | authored; the reference image's crouched "sphinx" rest pose; pose reference `pawed_quadruped.lie` |
| pounce | one-shot | authored; pose reference `pawed_quadruped.pounce` |
| headbutt | one-shot | authored; goat-kid butt with the horns, suited to the brief |

Feeding: a cat eats by lowering its head to food on the ground; no grasping transfer (the forepaws are not
used to bring food to the mouth). So `eat` = lower head and neck to ground, chew/jaw-less head bob, recover.
No articulated jaw in this rig, so chewing is shown by head/neck motion only (flagged).

## Sources
- Reference (user image, design only): near-front view of a crouching juvenile. Supports: head, ears,
  horns, face, forepaws, tail spikes, and the rest pose for `lie` (forelegs extended forward, chest low,
  tail curled around the front).
- Motion proxy: domestic cat / kitten locomotion (walk = lateral-sequence, trot = diagonal, gallop = rotary).
  Library studies above supply timing; no species-specific footage was available offline.
- Headbutt proxy: goat kids rearing slightly and driving the forehead down and forward.

## Unknowns / inferred
- Trunk length, hind legs and full tail length are hidden in the reference: inferred from kitten proportions.
- Horn back-sweep (side view) is inferred; the reference only shows the front.
- Scale is a design choice: 0.30 m at the withers (juvenile).
