# Weigh the body

`globberator rig mass RECIPE`: rest per-bone/overall mass, center, torque.

| Field | Meaning |
|---|---|
| `kg`, `withAllBelowKg` | Own/descendant-inclusive mass (kg) |
| `centre` | COM, grounded recipe units |
| `inertia` | About COM (kg·m²): xx,yy,zz,xy,yz,zx |
| `volumeM3`, `density` | m³, kg/m³ |
| `weightTurnsNm` | Self+descendant gravitational torque magnitude at joint; N·m, no support/direction |

Torque for hanging parts, not planted legs; static COM within support ≠ balance ([motion balance](balance.md)). `spread`: halves' agreement; thin part >~0.05 → try `--columns 480`. `weighNothing`: bones lacking closed own skin.

## Say what it is made of

```json
"physics":{"density":1000,"parts":[{"on":"tail","density":700},{"on":"head","mass":4}]}
```

Default 1000 kg/m³; unsuffixed on both sides, mass total kg. Bone ~1900, fat ~900, feather/air lower. Double size = 8× mass; `scale.metersPerUnit` default 1. Affects [motion swing](swing.md), not export.

## What it counts

Closed clay/plates/eyes/objects, overlap once; weight-proportional blended mass. Open skin area `notCounted`; ambiguous shared edges without identity → approximate, `unreliable` bones/locations; touching OK. Solid assumption: lower effective density for hollow bone/lung/shell.
