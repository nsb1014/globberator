"""Part definitions. Each module exposes PARTS: a list of Part objects."""
from mathutils import Matrix, Vector
from .. import sockets
from ..kit import Piece


class Ctx:
    """Build context: several pieces (one per bone). `use(name)` switches piece,
    `slot(name)` sets the sculpt region; other calls forward to the current piece."""

    def __init__(self, bones, *, seated=False, detail_skin=False):
        self.detail_skin = detail_skin
        self.seated = seated
        self.pieces = {"self": Piece()}
        for b in bones:
            self.pieces[b["name"]] = Piece()
        self.current = self.pieces["self"]
        self.pivots = {b["name"]: Vector(b["pivot"]) for b in bones}

    def use(self, name):
        self.current = self.pieces[name]

    def slot(self, name):
        for p in self.pieces.values():
            p.cur = name

    def setup(self, finish=None, voxel=None, detail=None, smooth=None, slot_finish=None):
        """Finishing options for the current piece."""
        if slot_finish is not None:
            self.current.slot_finish.update(slot_finish)
        if finish is not None:
            self.current.finish = finish
        if voxel is not None:
            self.current.voxel = voxel
        if detail is not None:
            self.current.detail = detail
        if smooth is not None:
            self.current.smooth = smooth

    def __getattr__(self, k):
        return getattr(self.current, k)


# Older definitions name the anatomical group used for snapping and symmetry.
# The catalog presents those parts alongside families with the same function.
LIBRARY_CATEGORY = {
    "detail": "aesthetics", "horn": "aesthetics", "tail": "aesthetics",
    "hand": "manipulation", "foot": "locomotion", "wing": "locomotion",
    "mouth": "feeding", "head": "feeding",
}


class Part:
    def __init__(self, id, category, desc, tags, params, build, attach="surface", orient="surface", cap="",
                 mirror=False, hint=None, bones=None, preset=None, host=None, symmetry=None, discrete=(),
                 topology_changes=(), root_inset=.5, placement_group=None):
        self.id = id
        self.placement_group = placement_group or category
        self.category = LIBRARY_CATEGORY.get(category, category)
        self.desc = desc
        self.tags = tags
        self.params = params        # name -> (min, max, default)
        self.build_fn = build
        self.attach = attach
        self.surface_mount = sockets.SURFACE.get(id, {})
        self.mount = sockets.TIPS[id] if attach == "tip" else None
        self.socket = sockets.HOSTS.get(id) if attach == "limb" else None
        self.orient = "socket" if self.mount else orient
        self.cap = cap
        self.mirror = mirror
        self.hint = hint or {"u": 0.5, "theta": 90.0}
        self.bones = bones or []    # [{"name", "pivot": (x,y,z), "axis": (x,y,z), "angle": deg}]
        self.model_axes = Matrix(self.mount["model_axes"]) if self.mount and "model_axes" in self.mount else None
        if self.model_axes:
            self.bones = [{**b, "axis": tuple(self.model_axes @ Vector(b["axis"])),
                           "pivot": tuple(self.model_axes @ Vector(b["pivot"]))} for b in self.bones]
        self.root_inset = root_inset  # pivot depth below the host surface in root radii
        self.preset = preset
        self.host = host
        self.symmetry = symmetry
        self.discrete = frozenset(discrete)
        self.topology_changes = self.discrete.union(topology_changes)

    def defaults(self):
        return {k: v[2] for k, v in self.params.items()}

    def build(self, p, *, seated=False, detail_skin=False):
        ctx = Ctx(self.bones, seated=seated, detail_skin=detail_skin)
        if self.model_axes:
            # Builders may override a pivot in their profile coordinates.
            ctx.pivots = {key: self.model_axes.transposed() @ v for key, v in ctx.pivots.items()}
        ctx.slot("base")
        self.build_fn(ctx, p)
        if self.model_axes:
            for piece in ctx.pieces.values():
                for primitive in piece.prims:
                    primitive.v = [self.model_axes @ v for v in primitive.v]
            ctx.pivots = {key: self.model_axes @ v for key, v in ctx.pivots.items()}
        if seated and self.mount and p["size"] != 1:
            # Preserve the proximal seat as distal size varies. Work in the
            # unit sculpt so the transition occupies the same anatomical region.
            size, radius = p["size"], self.mount["radius"]
            def fit(point):
                unit = point / size
                distance = unit.length
                if distance <= radius:
                    return unit
                # Unit slope at the seat approaches the requested distal
                # slope monotonically, even at the smallest supported size.
                span = distance - radius
                fitted = radius + span * (size + (1. - size) * radius / distance)
                return unit * (fitted / distance)
            for piece in ctx.pieces.values():
                for primitive in piece.prims:
                    primitive.v = [fit(v) for v in primitive.v]
            ctx.pivots = {key: fit(v) for key, v in ctx.pivots.items()}
        return ctx
