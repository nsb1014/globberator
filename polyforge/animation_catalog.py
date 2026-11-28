"""Load the creature motion reference library without importing Blender."""

import json
import math
import re
from pathlib import Path
from urllib.parse import urlsplit

ARCHETYPES = (
    "biped", "hoofed_quadruped", "pawed_quadruped", "hopper", "hexapod",
    "bird", "bat", "flying_insect", "glider", "climber", "fish", "cetacean",
    "paddler", "serpentine", "radial",
)
CATEGORIES = ("locomotion", "transition", "idle", "feeding", "combat", "reaction")
PATTERNS = frozenset("""
walk trot run gallop hop crawl climb fly glide swim paddle undulate pulse
idle look rest feed drink display attack dodge hit fall rise turn stop takeoff land
""".split())
STYLE_KEYS = frozenset(("stride", "lift", "pitch", "tilt", "reach"))
SLUG = re.compile(r"[a-z][a-z0-9]*(?:_[a-z0-9]+)*\Z")


def load_catalog(root=None):
    """Read a library directory and return validated entries ordered by creature and action."""
    root = Path(root) if root is not None else Path(__file__).resolve().parents[1] / "animation_library"
    entries = {}
    paths = sorted((root / "decks").glob("*.json"))
    if not paths:
        raise ValueError(f"No animation decks in {root / 'decks'}")
    for path in paths:
        try:
            deck = json.loads(path.read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError) as error:
            raise ValueError(f"Could not load {path}: {error}") from error
        if not isinstance(deck, list):
            raise ValueError(f"{path}: expected an array of entries")
        for i, item in enumerate(deck, 1):
            if not isinstance(item, dict):
                raise ValueError(f"{path} entry {i}: expected an object")
            archetype = item.get("archetype")
            action = item.get("action")
            if archetype not in ARCHETYPES or not isinstance(action, str) or not SLUG.fullmatch(action):
                raise ValueError(f"{path} entry {i}: invalid archetype or action")
            key = f"{archetype}.{action}"
            if key in entries:
                raise ValueError(f"Duplicate animation ID {key}")
            if item.get("category") not in CATEGORIES or item.get("pattern") not in PATTERNS:
                raise ValueError(f"{key}: invalid category or pattern")
            for field in ("title", "notes"):
                if not isinstance(item.get(field), str) or not item[field].strip():
                    raise ValueError(f"{key}: {field} must contain text")
            seconds = item.get("seconds")
            if type(seconds) not in (int, float) or not math.isfinite(seconds) or not .1 <= seconds <= 60:
                raise ValueError(f"{key}: seconds must be finite and between 0.1 and 60")
            if type(item.get("loop")) is not bool:
                raise ValueError(f"{key}: loop must be true or false")
            phases = item.get("phases")
            if "phases" in item and (not isinstance(phases, list) or len(phases) != 8 or
                                     any(not isinstance(phase, str) or not phase.strip() for phase in phases)):
                raise ValueError(f"{key}: phases must contain eight pose labels")
            style = item.get("style", {})
            if not isinstance(style, dict) or any(
                k not in STYLE_KEYS or type(v) not in (int, float) or not 0 <= v <= 2 for k, v in style.items()
            ):
                raise ValueError(f"{key}: style must contain known controls from 0 to 2")
            native = item.get("native_clip")
            if native is not None and (not isinstance(native, str) or not SLUG.fullmatch(native)):
                raise ValueError(f"{key}: invalid native clip")
            source = item.get("source")
            if source is not None:
                if not isinstance(source, dict) or any(
                    not isinstance(source.get(k), str) or not source[k].strip()
                    for k in ("url", "title", "observation")
                ):
                    raise ValueError(f"{key}: source requires URL, title and observation")
                url = urlsplit(source["url"])
                if url.scheme not in ("http", "https") or not url.netloc:
                    raise ValueError(f"{key}: source must be a public HTTP(S) URL")
            entries[key] = {**item, "id": key, "provenance": "reference-informed" if source else "authored"}
    return sorted(entries.values(), key=lambda entry: (ARCHETYPES.index(entry["archetype"]), entry["action"]))
