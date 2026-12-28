# Weigh the body

```sh
globberator rig mass RECIPE
```

Estimate rest mass, center and turning loads per bone and overall.

| Field | Meaning |
| --- | --- |
| `kg`, `withAllBelowKg` | Own mass, and mass including descendants (kg) |
| `centre` | Center of mass, grounded recipe units |
| `inertia` | Inertia about center (kg·m²): xx, yy, zz, xy, yz, zx |
| `volumeM3`, `density` | m³, kg/m³ |
| `weightTurnsNm` | Magnitude of descendant/self gravitational torque at joint (N·m), without support or direction |

A static center within the support area is not proof of balance. Read
`weightTurnsNm` for hanging parts (raised arm, neck, tail), not planted
legs bearing weight from above. For actual clips see [motion balance](balance.md).

`spread` compares halves of the measurement; for a thin part above ~0.05,
try `--columns 480`. `weighNothing` lists bones without closed skin of their own.

## Say what it is made of

Default density 1000 kg/m³; override globally or by limb/bone:

```json
"physics": {"density": 1000, "parts": [{"on": "tail", "density": 700}, {"on": "head", "mass": 4}]}
```

Without `_L`/`_R`, `on` includes both sides; `mass` gives kg for all named
parts together. Bone density is about 1900 kg/m³, fat 900; feather/air mixtures
much lower. Double size means eight times the mass. Set
`"scale": {"metersPerUnit": 0.5}` (default 1 m/unit).
The mass and density declarations change nothing in the built file;
[motion swing](swing.md) uses them.

## What it counts

- Closed skins (clay, plates, eyes, objects), overlapping space once.
- Open skins excluded: `notCounted` lists their area.
- Ambiguous shared edges without skin identity give approximate masses:
  `unreliable` names bones and locations. Mere touching is fine.
- Blended skin divides mass by its weights.
- Geometry is assumed solid: lower effective density for hollow bones,
  lungs or shells.
