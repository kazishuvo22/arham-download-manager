#!/usr/bin/env python3
"""Microsoft Edge Add-ons Publish API (v1.1) uploader and publisher.

Reference:
  https://learn.microsoft.com/en-us/microsoft-edge/extensions/update/api/using-addons-api?tabs=v1-1

Zero external dependencies (Python standard library only).
Reads credentials from `.env` (or process environment):
  - EDGE_PRODUCT_ID
  - EDGE_CLIENT_ID
  - EDGE_API_KEY
  - EDGE_PUBLISH_NOTES (optional)
  - EDGE_API_BASE_URL  (optional, default https://api.addons.microsoftedge.microsoft.com)
"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path
from typing import Any

# Support running either as a script (`python packaging/extension/publish/edge.py`)
# or as a module (`python -m packaging.extension.publish.edge`).
if __package__ in (None, ""):
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    from env_util import load_dotenv, mask_secret, require_env  # type: ignore[import-not-found]
else:
    from .env_util import load_dotenv, mask_secret, require_env

DEFAULT_BASE_URL = "https://api.addons.microsoftedge.microsoft.com"
REPO_ROOT = Path(__file__).resolve().parents[3]
PACKAGER_SCRIPT = REPO_ROOT / "packaging" / "extension" / "package-extension.py"
MANIFEST_PATH = REPO_ROOT / "browser-extension" / "manifest.json"


class EdgePublishError(RuntimeError):
    """Raised when an Edge Publish API call or polling operation fails."""


def extract_operation_id(location: str) -> str:
    """Extracts the operation ID from either a bare GUID or full URL header value."""
    raw = location.strip()
    if not raw:
        raise EdgePublishError("Empty Location / Operation-Location header.")
    if "://" not in raw and "/" not in raw:
        return raw
    parsed = urllib.parse.urlparse(raw)
    tail = parsed.path.rstrip("/").rsplit("/", 1)[-1]
    if not tail:
        raise EdgePublishError(f"Could not extract operation ID from header: {location!r}")
    return tail


def read_extension_version() -> str:
    if not MANIFEST_PATH.is_file():
        return "0.1.0"
    manifest = json.loads(MANIFEST_PATH.read_text(encoding="utf-8"))
    return str(manifest.get("version", "0.1.0"))


def build_edge_zip() -> Path:
    """Invokes package-extension.py --target edge and returns the output archive path."""
    version = read_extension_version()
    out_zip = REPO_ROOT / "dist" / f"arham-download-manager-{version}-extension-edge.zip"
    proc = subprocess.run(
        [sys.executable, str(PACKAGER_SCRIPT), "--target", "edge", "--output", str(out_zip)],
        check=False,
        capture_output=True,
        text=True,
    )
    if proc.returncode != 0:
        detail = (proc.stderr or proc.stdout).strip()
        raise EdgePublishError(f"Failed to build Edge extension zip: {detail}")
    if not out_zip.is_file():
        raise EdgePublishError(f"Expected Edge zip was not created: {out_zip}")
    return out_zip


class EdgeAddonsClient:
    """Minimal REST client for Microsoft Edge Add-ons Publish API v1.1."""

    def __init__(
        self,
        product_id: str,
        client_id: str,
        api_key: str,
        base_url: str = DEFAULT_BASE_URL,
    ) -> None:
        self.product_id = product_id
        self.client_id = client_id
        self.api_key = api_key
        self.base_url = base_url.rstrip("/")

    def _auth_headers(self) -> dict[str, str]:
        return {
            "Authorization": f"ApiKey {self.api_key}",
            "X-ClientID": self.client_id,
        }

    def _request(
        self,
        method: str,
        path: str,
        body: bytes | None = None,
        content_type: str | None = None,
    ) -> tuple[int, dict[str, str], bytes]:
        url = f"{self.base_url}{path}"
        headers = self._auth_headers()
        if content_type:
            headers["Content-Type"] = content_type

        req = urllib.request.Request(url, data=body, headers=headers, method=method)
        try:
            with urllib.request.urlopen(req, timeout=60) as resp:
                resp_headers = {k.lower(): v for k, v in resp.headers.items()}
                return resp.status, resp_headers, resp.read()
        except urllib.error.HTTPError as err:
            err_body = err.read().decode("utf-8", errors="replace").strip()
            raise EdgePublishError(
                f"HTTP {err.code} on {method} {path}: {err_body or err.reason}"
            ) from err
        except urllib.error.URLError as err:
            raise EdgePublishError(f"Network error on {method} {path}: {err.reason}") from err

    def upload_package(self, zip_path: Path) -> str:
        """Uploads a `.zip` package to the draft submission and returns the operation ID."""
        if not zip_path.is_file():
            raise EdgePublishError(f"Extension zip not found: {zip_path}")
        path = f"/v1/products/{self.product_id}/submissions/draft/package"
        payload = zip_path.read_bytes()
        status, headers, raw = self._request(
            "POST", path, body=payload, content_type="application/zip"
        )
        if status not in (200, 202):
            detail = raw.decode("utf-8", errors="replace").strip()
            raise EdgePublishError(f"Unexpected upload status HTTP {status}: {detail}")

        location = headers.get("location") or headers.get("operation-location") or ""
        return extract_operation_id(location)

    def get_operation_status(self, operation_id: str, kind: str = "upload") -> dict[str, Any]:
        """Queries status of either an `upload` or `publish` operation."""
        if kind == "upload":
            path = (
                f"/v1/products/{self.product_id}/submissions/draft/package/operations/{operation_id}"
            )
        elif kind == "publish":
            path = f"/v1/products/{self.product_id}/submissions/operations/{operation_id}"
        else:
            raise EdgePublishError(f"Unknown operation kind: {kind!r}")

        status, _, raw = self._request("GET", path)
        if status != 200:
            detail = raw.decode("utf-8", errors="replace").strip()
            raise EdgePublishError(f"Unexpected status check HTTP {status}: {detail}")
        try:
            data = json.loads(raw.decode("utf-8"))
        except (UnicodeDecodeError, json.JSONDecodeError) as err:
            raise EdgePublishError(f"Invalid JSON in operation status response: {err}") from err
        return data

    def publish_submission(self, notes: str) -> str:
        """Submits the current draft for certification and publishing."""
        path = f"/v1/products/{self.product_id}/submissions"
        body = json.dumps({"notes": notes}).encode("utf-8")
        status, headers, raw = self._request(
            "POST", path, body=body, content_type="application/json"
        )
        if status not in (200, 202):
            detail = raw.decode("utf-8", errors="replace").strip()
            raise EdgePublishError(f"Unexpected publish status HTTP {status}: {detail}")

        location = headers.get("location") or headers.get("operation-location") or ""
        return extract_operation_id(location)

    def poll_until_done(
        self,
        operation_id: str,
        kind: str,
        poll_interval: float = 5.0,
        timeout: float = 300.0,
    ) -> dict[str, Any]:
        """Polls an Edge operation until it returns `Succeeded` or fails/times out."""
        deadline = time.monotonic() + timeout
        while True:
            result = self.get_operation_status(operation_id, kind=kind)
            state = str(result.get("status", ""))
            print(f"[{kind}] operation={operation_id} status={state}")

            if state == "Succeeded":
                return result
            if state == "Failed":
                error_code = result.get("errorCode") or "UnknownError"
                message = result.get("message") or ""
                errors = result.get("errors") or []
                raise EdgePublishError(
                    f"Edge {kind} failed ({error_code}): {message} errors={json.dumps(errors)}"
                )
            if time.monotonic() >= deadline:
                raise EdgePublishError(
                    f"Timed out after {timeout:.0f}s waiting for Edge {kind} operation {operation_id}."
                )
            time.sleep(poll_interval)


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Upload and publish updates via Microsoft Edge Add-ons Publish API (v1.1)."
    )
    parser.add_argument(
        "--env-file",
        type=Path,
        default=REPO_ROOT / ".env",
        help="Path to .env file containing EDGE_* credentials (default: <repo>/.env).",
    )
    parser.add_argument(
        "--zip",
        type=Path,
        default=None,
        help="Path to a pre-built Edge extension .zip (builds automatically if omitted).",
    )
    parser.add_argument(
        "--notes",
        type=str,
        default=None,
        help="Notes for certification (overrides EDGE_PUBLISH_NOTES).",
    )
    parser.add_argument(
        "--upload-only",
        action="store_true",
        help="Upload and verify the draft package without submitting it to publish.",
    )
    parser.add_argument(
        "--status-only",
        action="store_true",
        help="Check status of an existing operation ID and exit.",
    )
    parser.add_argument(
        "--operation-id",
        type=str,
        default=None,
        help="Operation ID to query when using --status-only.",
    )
    parser.add_argument(
        "--kind",
        choices=("upload", "publish"),
        default="upload",
        help="Operation kind for --status-only (default: upload).",
    )
    parser.add_argument(
        "--poll-interval",
        type=float,
        default=5.0,
        help="Seconds between operation status polls (default: 5).",
    )
    parser.add_argument(
        "--timeout",
        type=float,
        default=300.0,
        help="Maximum seconds to wait for each operation (default: 300).",
    )
    parser.add_argument(
        "--dry-run",
        action="store_true",
        help="Validate .env, build/check zip, and print masked target info without calling the API.",
    )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(argv)
    load_dotenv(args.env_file)

    try:
        creds = require_env(["EDGE_PRODUCT_ID", "EDGE_CLIENT_ID", "EDGE_API_KEY"])
    except ValueError as err:
        print(f"Error: {err}", file=sys.stderr)
        return 1

    base_url = os.environ.get("EDGE_API_BASE_URL", DEFAULT_BASE_URL).strip() or DEFAULT_BASE_URL
    client = EdgeAddonsClient(
        product_id=creds["EDGE_PRODUCT_ID"],
        client_id=creds["EDGE_CLIENT_ID"],
        api_key=creds["EDGE_API_KEY"],
        base_url=base_url,
    )

    version = read_extension_version()
    notes = (
        args.notes
        if args.notes is not None
        else os.environ.get("EDGE_PUBLISH_NOTES", "").strip()
        or f"Update Arham Download Manager extension to v{version}."
    )

    try:
        if args.status_only:
            if not args.operation_id:
                print("Error: --operation-id is required with --status-only.", file=sys.stderr)
                return 1
            result = client.get_operation_status(args.operation_id, kind=args.kind)
            print(json.dumps(result, indent=2))
            return 0 if result.get("status") != "Failed" else 1

        zip_path = args.zip if args.zip is not None else build_edge_zip()
        if not zip_path.is_file():
            print(f"Error: Zip file not found: {zip_path}", file=sys.stderr)
            return 1

        if args.dry_run:
            size = zip_path.stat().st_size
            print("Dry run — Microsoft Edge Add-ons Publish API (v1.1)")
            print(f"  Base URL   : {client.base_url}")
            print(f"  Product ID : {client.product_id}")
            print(f"  Client ID  : {mask_secret(client.client_id)}")
            print(f"  API Key    : {mask_secret(client.api_key)}")
            print(f"  Package    : {zip_path} ({size} bytes)")
            print(f"  Upload URL : POST {client.base_url}/v1/products/{client.product_id}/submissions/draft/package")
            if args.upload_only:
                print("  Mode       : upload-only (will not publish)")
            else:
                print(f"  Publish URL: POST {client.base_url}/v1/products/{client.product_id}/submissions")
                print(f"  Notes      : {notes}")
            return 0

        print(f"Uploading {zip_path} ({zip_path.stat().st_size} bytes) to Edge Add-ons...")
        upload_op = client.upload_package(zip_path)
        print(f"Upload accepted. Operation ID: {upload_op}")
        client.poll_until_done(
            upload_op,
            kind="upload",
            poll_interval=args.poll_interval,
            timeout=args.timeout,
        )
        print("Draft package uploaded and verified.")

        if args.upload_only:
            return 0

        print("Submitting draft for publishing...")
        publish_op = client.publish_submission(notes)
        print(f"Publish accepted. Operation ID: {publish_op}")
        client.poll_until_done(
            publish_op,
            kind="publish",
            poll_interval=args.poll_interval,
            timeout=args.timeout,
        )
        print("Extension submission published successfully.")
        return 0
    except EdgePublishError as err:
        print(f"Error: {err}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
