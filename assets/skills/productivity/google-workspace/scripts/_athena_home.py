"""Resolve the Athena data folder for the google-workspace scripts.

``ATHENA_HOME`` when it is set, else ``%APPDATA%\athena`` on Windows and
``~/.athena`` elsewhere. All scripts in this folder import from here instead
of repeating the lookup.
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


def display_athena_home() -> str:
    """Return a user-friendly ``~/``-shortened display string."""
    home = get_athena_home()
    try:
        return "~/" + home.relative_to(Path.home()).as_posix()
    except ValueError:
        return str(home)
