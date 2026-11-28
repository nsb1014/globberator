"""Protocol tests for the model adapter interface (no Blender, no model).

    python3 -m unittest tests/ai/test_model_protocol.py
"""
import os
import shlex
import sys
import tempfile
import unittest
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "ai"))
sys.path.insert(0, str(ROOT))
import model  # noqa: E402

STUB = f"{shlex.quote(sys.executable)} {shlex.quote(str(Path(__file__).with_name('stub_adapter.py')))}"


class ModelProtocolTests(unittest.TestCase):
    def setUp(self):
        self.env = dict(os.environ)
        self.dir = tempfile.TemporaryDirectory()
        self.image = Path(self.dir.name, "reference.png")
        Image.new("RGB", (1600, 900), "white").save(self.image)
        os.environ[model.COMMAND_ENV] = STUB
        os.environ.pop("STUB_ADAPTER_MODE", None)

    def tearDown(self):
        os.environ.clear()
        os.environ.update(self.env)
        self.dir.cleanup()

    def test_no_default_model(self):
        os.environ.pop(model.COMMAND_ENV)
        self.assertFalse(model.configured())
        with self.assertRaisesRegex(RuntimeError, "No model is configured"):
            model.character_brief(self.image)

    def test_character_brief_round_trip(self):
        from globberator.character_brief import validate
        brief, usage = model.character_brief(self.image)
        validate(brief)
        self.assertEqual(usage, {"input_tokens": 11, "output_tokens": 7})
        self.assertEqual(model.last_model, "stub")

    def test_draft_and_critique_requests(self):
        catalog = {"parts": [{"id": "eye_camera", "category": "sensory"}], "ops": {}}
        draft, _ = model.draft(self.image, catalog)
        self.assertIn("recipe_json", draft)
        critique, _ = model.critique(self.image, [("view", self.image)], {"features": []}, {"spine": [], "parts": [], "limbs": []},
                                     {}, [], catalog)
        self.assertTrue(critique["done"])

    def test_adapter_errors_are_reported(self):
        for mode, pattern in (("invalid", "missing"), ("fail", "stub adapter failure"), ("text", "did not return JSON")):
            os.environ["STUB_ADAPTER_MODE"] = mode
            with self.subTest(mode=mode), self.assertRaisesRegex(RuntimeError, pattern):
                model.character_brief(self.image)


if __name__ == "__main__":
    unittest.main()
