"""Offline checks for the local engine launcher."""
import unittest
from unittest.mock import patch

from globberator import local_engine


class LocalEngineTests(unittest.TestCase):
    def test_launcher_propagates_cargo_failure_without_fallback(self):
        with patch.object(local_engine.shutil, "which", return_value="cargo"), \
                patch.object(local_engine.subprocess, "run") as run:
            run.return_value.returncode = 101
            self.assertEqual(local_engine.main(["build", "recipe.json"]), 101)
            run.assert_called_once_with(["cargo", "run", "--locked", "--release",
                                         "--manifest-path", local_engine.ROOT / "rust/Cargo.toml",
                                         "--bin", "globberator", "--", "build", "recipe.json"])


if __name__ == "__main__":
    unittest.main()
