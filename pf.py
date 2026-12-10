"""Globberator command line entry point.

    python3 pf.py <command> ...            (pip install bpy numpy scipy pillow)
    blender -b -P pf.py -- <command> ...   (a regular Blender install)
    python3 pf.py rust ...                 (globberator-rs GLBs: see docs/rust.md)
"""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
args = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else sys.argv[1:]

if args[:1] == ["rust"]:
    # `pf rust compare` and `verify` run without Blender; only `pf rust handoff` imports bpy.
    from globberator import rust  # noqa: E402
    code = rust.main(args[1:])
else:
    from globberator import cli  # noqa: E402
    code = cli.main(args)
if code:
    sys.exit(code)
