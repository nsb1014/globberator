"""Visual review identity for a normalized creature recipe."""
import hashlib

from . import recipe


def signature(src):
    normalized, _ = recipe.normalize(src)
    return hashlib.sha256(recipe.to_json(normalized).encode()).hexdigest()


def record(src, decision):
    return {"recipe_hash": signature(src), "accepted": decision}


def require(src, review):
    if not review.get("accepted") or review.get("recipe_hash") != signature(src):
        raise ValueError("Run pf review on this recipe, fix any failed check, then accept it with --accept.")
    if review.get("checks", {}).get("summary", {}).get("status") != "passed":
        raise ValueError("The accepted review has no passing coded checks (it predates them or was edited).")
