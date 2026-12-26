"""Minimal zero-dependency .env loader and validation helpers."""

from __future__ import annotations

import os
from pathlib import Path

_PLACEHOLDER_PREFIXES = ("your-", "replace-", "changeme", "<")


def load_dotenv(path: Path, override: bool = False) -> dict[str, str]:
    """Loads KEY=VALUE pairs from a `.env` file into `os.environ`.

    Blank lines and `#` comments are ignored. Optional leading `export ` and
    matching surrounding single/double quotes are stripped.
    """
    loaded: dict[str, str] = {}
    if not path.is_file():
        return loaded

    for raw_line in path.read_text(encoding="utf-8").splitlines():
        line = raw_line.strip()
        if not line or line.startswith("#"):
            continue
        if line.startswith("export "):
            line = line[len("export ") :].strip()
        if "=" not in line:
            continue

        key, value = line.split("=", 1)
        key = key.strip()
        value = value.strip()
        if not key:
            continue

        if len(value) >= 2 and value[0] == value[-1] and value[0] in ("'", '"'):
            value = value[1:-1]

        loaded[key] = value
        if override or key not in os.environ:
            os.environ[key] = value

    return loaded


def require_env(keys: list[str]) -> dict[str, str]:
    """Returns values for required env vars, raising ValueError if missing or placeholder."""
    missing: list[str] = []
    values: dict[str, str] = {}

    for key in keys:
        val = os.environ.get(key, "").strip()
        lower = val.lower()
        if not val or any(lower.startswith(prefix) for prefix in _PLACEHOLDER_PREFIXES):
            missing.append(key)
        else:
            values[key] = val

    if missing:
        joined = ", ".join(missing)
        raise ValueError(
            f"Missing or placeholder environment variable(s): {joined}. "
            "Copy .env.example to .env and populate real credentials."
        )

    return values


def mask_secret(value: str) -> str:
    """Redacts a secret value for safe display in logs or dry-run output."""
    if not value:
        return "<empty>"
    if len(value) <= 8:
        return "*" * len(value)
    return f"{value[:4]}...{value[-4:]}"
