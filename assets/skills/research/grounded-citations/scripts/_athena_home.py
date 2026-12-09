"""Resolve the Athena data folder for standalone skill scripts.

``ATHENA_HOME`` when it is set, else ``%APPDATA%\athena`` on Windows and
``~/.athena`` elsewhere.
"""

from __future__ import annotations

import os
from pathlib import Path


def get_athena_home() -> Path:
    """Return the Athena data folder."""
    val = os.environ.get("ATHENA_HOME", "").strip()
    if val:
        return Path(val)
    if os.name == "nt":
        return Path(os.environ.get("APPDATA") or Path.home() / "AppData" / "Roaming") / "athena"
    return Path.home() / ".athena"
