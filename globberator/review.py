"""Visual review identity for a normalized creature recipe."""
import hashlib
import os

from . import local_parts, recipe


def signature(src):
    normalized, _ = recipe.normalize(src)
    text = recipe.to_json(normalized)
    local = local_parts.digest(normalized)
    if local:     # editing a local part a recipe uses makes its review stale
        text += "local_parts:" + local
    return hashlib.sha256(text.encode()).hexdigest()


def record(src, decision):
    return {"recipe_hash": signature(src), "accepted": decision}


def require(src, review):
    if not review.get("accepted") or review.get("recipe_hash") != signature(src):
        raise ValueError("Run pf review on this recipe, fix any failed check, then accept it with --accept.")
    if review.get("checks", {}).get("summary", {}).get("status") != "passed":
        raise ValueError("The accepted review has no passing coded checks (it predates them or was edited).")


def checks_file_current(record, review_dir, read=None):
    """True when the review's checks file is unchanged (or the review used none).
    ``checks_file`` is stored relative to the review directory. ``read(path)`` returns the file's
    bytes; workspaces pass a reader that stays inside the project."""
    path, digest = record.get("checks_file"), record.get("checks_sha256")
    if path is None:
        return digest is None
    full = os.path.normpath(os.path.join(review_dir, path))
    try:
        data = read(full) if read else open(full, "rb").read()
    except (OSError, ValueError):
        return False
    return hashlib.sha256(data).hexdigest() == digest
