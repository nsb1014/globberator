"""Rest frames in recipe space (+Y up, +Z forward), authored on the +X side."""
import json
import math
from pathlib import Path

from mathutils import Matrix, Vector

with (Path(__file__).parent / "data" / "sockets.json").open(encoding="utf-8") as stream:
    _library = json.load(stream)
HOSTS = _library["limbs"]
TIPS = _library["tips"]
SURFACE = _library["surface"]


def basis(normal, forward):
    """Columns are across, inward and distal. Reject an ambiguous toe direction."""
    y = -Vector(normal).normalized()
    z = Vector(forward)
    z -= y * y.dot(z)
    if not all(math.isfinite(v) for v in (*y, *z)) or y.length_squared < .99 or z.length_squared < 1e-10:
        raise ValueError("socket requires a normal and a nonparallel forward direction")
    z.normalize()
    return Matrix((y.cross(z), y, z)).transposed()


def rest_frame(host, kind, segment):
    if host:
        frame = basis(host["normal"], host["forward"])
        if host.get("follow_segment"):
            distal = Vector(segment).normalized()
            normal = frame.col[0].cross(distal)
            if normal.length_squared > 1e-8:
                return basis(normal, distal)
        return frame
    if kind == "foot":
        return basis((0, -1, 0), (0, 0, 1))
    # Free chains follow their last span. Project the inward palm direction
    # off that span, choosing a frontal palm for a purely transverse span.
    distal = Vector(segment).normalized()
    palm = Vector((-1, 0, .35))
    normal = palm - distal * distal.dot(palm)
    if normal.length_squared < 1e-8:
        normal = Vector((0, 1, 0))
    return basis(normal, distal)
