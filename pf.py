"""Globberator command line entry point.

    python3 pf.py <command> ...            (pip install bpy numpy scipy pillow)
    blender -b -P pf.py -- <command> ...   (a regular Blender install)
    python3 pf.py glb ...                  (import or compare GLBs: see docs/glb-import.md)
"""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
args = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else sys.argv[1:]

if args[:1] == ["rust"]:
    from globberator import local_engine
    code = local_engine.main(args[1:])
elif args[:1] == ["glb"]:
    # `pf glb compare` and `verify` run without Blender; only `pf glb import` imports bpy.
    from globberator import glb_import  # noqa: E402
    code = glb_import.main(args[1:])
else:
    from globberator import cli  # noqa: E402
    code = cli.main(args)
if code:
    sys.exit(code)
