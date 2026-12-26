#!/usr/bin/env python3
"""Deterministic cross-platform packager for the Manifest V3 browser extension."""

from __future__ import annotations

import argparse
import hashlib
import json
import sys
import zipfile
from pathlib import Path

FIXED_ZIP_TIME = (2026, 1, 1, 0, 0, 0)
REGULAR_FILE_ATTR = 0o100644 << 16
EXCLUDED_SUFFIXES = {".zip", ".xpi"}
EXCLUDED_NAMES = {"Thumbs.db"}


def validate_manifest(ext_dir: Path, manifest: dict) -> list[str]:
    errors: list[str] = []
    if manifest.get("manifest_version") != 3:
        errors.append(f"Expected manifest_version 3, got {manifest.get('manifest_version')!r}")

    for field in ("name", "version", "description"):
        value = manifest.get(field)
        if not isinstance(value, str) or not value.strip():
            errors.append(f"Manifest field '{field}' must be a non-empty string")

    referenced_paths: list[tuple[str, str]] = []
    bg = manifest.get("background")
    if isinstance(bg, dict) and isinstance(bg.get("service_worker"), str):
        referenced_paths.append(("background.service_worker", bg["service_worker"]))

    action = manifest.get("action")
    if isinstance(action, dict):
        if isinstance(action.get("default_popup"), str):
            referenced_paths.append(("action.default_popup", action["default_popup"]))
        default_icon = action.get("default_icon")
        if isinstance(default_icon, str):
            referenced_paths.append(("action.default_icon", default_icon))
        elif isinstance(default_icon, dict):
            for size, rel in default_icon.items():
                if isinstance(rel, str):
                    referenced_paths.append((f"action.default_icon.{size}", rel))

    icons = manifest.get("icons")
    if isinstance(icons, dict):
        for size, rel in icons.items():
            if isinstance(rel, str):
                referenced_paths.append((f"icons.{size}", rel))

    for label, rel in referenced_paths:
        if not (ext_dir / rel).is_file():
            errors.append(f"Referenced file missing for {label}: {rel}")

    return errors


def should_include(rel_path: Path) -> bool:
    if any(part.startswith(".") for part in rel_path.parts):
        return False
    if rel_path.name in EXCLUDED_NAMES:
        return False
    if rel_path.suffix.lower() in EXCLUDED_SUFFIXES:
        return False
    return True


def build_archive(
    ext_dir: Path,
    out_path: Path,
    strip_gecko: bool = False,
) -> tuple[int, str]:
    files = sorted(
        (
            p
            for p in ext_dir.rglob("*")
            if p.is_file() and should_include(p.relative_to(ext_dir))
        ),
        key=lambda p: p.relative_to(ext_dir).as_posix(),
    )
    out_path.parent.mkdir(parents=True, exist_ok=True)
    if out_path.exists():
        out_path.unlink()

    with zipfile.ZipFile(
        out_path,
        "w",
        compression=zipfile.ZIP_DEFLATED,
        compresslevel=9,
    ) as zf:
        for file_path in files:
            rel = file_path.relative_to(ext_dir).as_posix()
            if rel == "manifest.json" and strip_gecko:
                manifest_data = json.loads(file_path.read_text(encoding="utf-8"))
                manifest_data.pop("browser_specific_settings", None)
                payload = (json.dumps(manifest_data, indent=2) + "\n").encode("utf-8")
            else:
                payload = file_path.read_bytes()

            info = zipfile.ZipInfo(filename=rel, date_time=FIXED_ZIP_TIME)
            info.compress_type = zipfile.ZIP_DEFLATED
            info.external_attr = REGULAR_FILE_ATTR
            zf.writestr(info, payload)

    raw = out_path.read_bytes()
    return len(raw), hashlib.sha256(raw).hexdigest()


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Deterministic packager for the Manifest V3 browser extension."
    )
    parser.add_argument(
        "--target",
        choices=("all", "edge", "chromium", "firefox"),
        default="all",
        help="Archive target to build (default: all).",
    )
    parser.add_argument(
        "--output",
        type=Path,
        default=None,
        help="Optional output archive path (only valid with a single --target).",
    )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(argv)
    if args.output is not None and args.target == "all":
        print("--output can only be used with a single --target (edge, chromium, or firefox)", file=sys.stderr)
        return 1

    repo_root = Path(__file__).resolve().parents[2]
    ext_dir = repo_root / "browser-extension"
    manifest_path = ext_dir / "manifest.json"
    if not manifest_path.is_file():
        print(f"Missing manifest: {manifest_path}", file=sys.stderr)
        return 1

    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    errors = validate_manifest(ext_dir, manifest)
    if errors:
        for err in errors:
            print(f"Manifest validation error: {err}", file=sys.stderr)
        return 1

    version = manifest.get("version", "0.1.0")
    out_dir = repo_root / "dist"

    target_map = {
        "chromium": (out_dir / f"arham-download-manager-{version}-extension-chromium.zip", True),
        "edge": (out_dir / f"arham-download-manager-{version}-extension-edge.zip", True),
        "firefox": (out_dir / f"arham-download-manager-{version}-extension-firefox.xpi", False),
    }

    if args.target == "all":
        selected = [target_map["chromium"], target_map["firefox"]]
    else:
        default_out, strip_gecko = target_map[args.target]
        selected = [(args.output if args.output is not None else default_out, strip_gecko)]

    for target, strip_gecko in selected:
        size, digest = build_archive(ext_dir, target, strip_gecko=strip_gecko)
        try:
            display_path = target.resolve().relative_to(repo_root)
        except ValueError:
            display_path = target
        print(f"Packaged: {display_path} ({size} bytes) sha256={digest}")

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
