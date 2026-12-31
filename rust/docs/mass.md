# Weigh the body

```sh
globberator rig mass RECIPE
```

Rest mass, center and torque per bone and overall.

| Field | Meaning |
| --- | --- |
| `kg`, `withAllBelowKg` | Own mass, and mass including descendants (kg) |
| `centre` | Center of mass, grounded recipe units |
| `inertia` | Inertia about center (kg·m²): xx, yy, zz, xy, yz, zx |
| `volumeM3`, `density` | m³, kg/m³ |
| `weightTurnsNm` | Magnitude of descendant/self gravitational torque at joint (N·m), without support or direction |

Static center within support area does not prove balance. `weightTurnsNm` applies to hanging parts, not planted load-bearing legs. Clips: [motion balance](balance.md).

`spread` compares halves of the measurement; for a thin part above ~0.05,
try `--columns 480`. `weighNothing` lists bones without closed skin of their own.

## Say what it is made of

Default density 1000 kg/m³; override globally or by limb/bone:

```json
"physics": {"density": 1000, "parts": [{"on": "tail", "density": 700}, {"on": "head", "mass": 4}]}
```

Unsuffixed `on` includes both sides; `mass` totals kg for named parts. Bone ~1900, fat ~900 kg/m³; feather/air much lower. Double size = 8× mass. `"scale":{"metersPerUnit":0.5}` (default 1). Declarations affect [motion swing](swing.md), not export.

## What it counts

- Closed skins (clay, plates, eyes, objects), overlapping space once.
- Open skins excluded: `notCounted` lists their area.
- Ambiguous shared edges without skin identity give approximate masses:
  `unreliable` names bones and locations. Mere touching is fine.
- Blended skin divides mass by its weights.
- Geometry is assumed solid: lower effective density for hollow bones,
  lungs or shells.
