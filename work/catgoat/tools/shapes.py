"""Shape builders for the horned cat's locally built parts (horn loft, tail spikes)."""
import math, json

def catmull(pts, n):
    out = []
    P = [pts[0]] + pts + [pts[-1]]
    segs = len(pts) - 1
    for i in range(n):
        t = i / (n - 1) * segs; k = min(int(t), segs - 1); u = t - k
        p0, p1, p2, p3 = P[k], P[k + 1], P[k + 2], P[k + 3]
        out.append([0.5 * ((2 * p1[j]) + (-p0[j] + p2[j]) * u + (2 * p0[j] - 5 * p1[j] + 4 * p2[j] - p3[j]) * u * u
                     + (-p0[j] + 3 * p1[j] - 3 * p2[j] + p3[j]) * u ** 3) for j in range(3)])
    return out

def horn(center, radius, rings=26, ridges=7, depth=0.12, flat=0.85):
    """Loft rings [x,y,z,width,thickness] along a spline with annular ridges."""
    cs = catmull(center, rings); rs = catmull([[r, 0, 0] for r in radius], rings)
    out = []
    for i, (c, r) in enumerate(zip(cs, rs)):
        t = i / (rings - 1)
        k = 1 + depth * math.cos(2 * math.pi * ridges * t) * (1 - t) if 0 < i < rings - 1 else 1
        rr = max(r[0] * k, 0.003)
        out.append([round(c[0], 4), round(c[1], 4), round(c[2], 4), round(rr * flat, 4), round(rr, 4)])
    return {"type": "loft", "rings": out}

HORN_CENTER = [[0, -0.02, 0.01], [0, 0.02, 0], [0.035, 0.065, -0.012], [0.075, 0.11, -0.028], [0.1, 0.155, -0.045],
               [0.106, 0.2, -0.06], [0.092, 0.238, -0.07], [0.066, 0.262, -0.074]]
HORN_RADIUS = [0.034, 0.032, 0.029, 0.025, 0.021, 0.016, 0.011, 0.004]

def horn_part(offset=(0.082, 0.115, 0.0), scale=1.0):
    c = [[v * scale for v in p] for p in HORN_CENTER]; r = [v * scale for v in HORN_RADIUS]
    return {"uid": "horn", "part": "prims", "on": "head",
            "params": {"offset": list(offset), "blend": 0.012, "tag": "horn", "shapes": [horn(c, r)]}}

def spike(h=0.05, r=0.014, lean=-0.6):
    """Cone pointing up and back toward the tail tip (-z in the tail frame is unknown; lean is along z)."""
    return {"type": "cone", "a": [0, -0.004, 0], "b": [0, h, lean * h], "r": [r, 0.0025]}

if __name__ == "__main__":
    print(json.dumps(horn_part())[:400])
