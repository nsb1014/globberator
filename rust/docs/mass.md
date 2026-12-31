# Weigh the body

`globberator rig mass RECIPE` reports rest mass, center and torque per bone and overall.

| Field | Meaning |
|---|---|
| `kg`, `withAllBelowKg` | Own mass and mass including descendants (kg) |
| `centre` | Center of mass, grounded recipe units |
| `inertia` | About the center of mass (kg·m²): xx,yy,zz,xy,yz,zx |
| `volumeM3`, `density` | m³, kg/m³ |
| `weightTurnsNm` | Gravitational torque magnitude at the joint for self and descendants (N·m), without support or direction |

Torque describes hanging parts, not planted legs. A static center of mass within the support area does not prove balance ([motion balance](balance.md)). `spread` compares the two halves. For a thin part with `spread` above about 0.05, try `--columns 480`. `weighNothing` lists bones without closed skin of their own.

## Say what it is made of

```json
"physics":{"density":1000,"parts":[{"on":"tail","density":700},{"on":"head","mass":4}]}
```

Default density is 1000 kg/m³. Unsuffixed `on` names both sides; `mass` gives total kilograms. Bone is about 1900 kg/m³, fat 900, feathers and air lower. Doubling size gives eight times the mass. `scale.metersPerUnit` defaults to 1. These settings affect [motion swing](swing.md), not export.

## What it counts

Counts closed clay, plates, eyes and objects, with overlap counted once. Blended mass follows skin weights. `notCounted` reports open skin area. Shared edges without clear skin identity make mass approximate; `unreliable` names bones and locations. Touching is fine. Geometry is assumed solid; use lower effective density for hollow bones, lungs or shells.
