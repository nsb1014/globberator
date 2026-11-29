"""Stable identifiers stored in recipes, .blend files and exported assets.

They keep the project's original "polyforge" prefix on purpose: renaming them
would stop existing recipes, Blender files and exports from loading. Change
them only together with a migration.
"""
RECIPE_FORMAT = "polyforge.recipe"   # recipe JSON "format" field

# Custom properties on the generated armature.
ARMATURE_RECIPE = "polyforge_recipe"
ARMATURE_RIG = "polyforge_rig"
ARMATURE_REPORT = "polyforge_report"

# Custom properties on baked clip actions.
ACTION_LOOP = "polyforge_loop"
ACTION_LENGTH = "polyforge_length"
ACTION_ROOT_TRAVEL = "polyforge_root_travel"

LEGACY_COLLECTION = "PolyForge"      # scene collection name in older .blend files
