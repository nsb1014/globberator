"""Globberator identifiers stored in recipes, .blend files and exported assets.

Use the same names in producers and consumers. These identifiers have no
legacy serialization aliases or migration path.
"""
RECIPE_FORMAT = "globberator.recipe"   # recipe JSON "format" field

# Custom properties on the generated armature.
ARMATURE_RECIPE = "globberator_recipe"
ARMATURE_RIG = "globberator_rig"
ARMATURE_REPORT = "globberator_report"

# Custom properties on baked clip actions.
ACTION_LOOP = "globberator_loop"
ACTION_LENGTH = "globberator_length"
ACTION_ROOT_TRAVEL = "globberator_root_travel"
