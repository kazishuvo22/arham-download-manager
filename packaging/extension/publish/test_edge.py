"""Hermetic unit & loopback integration tests for the Edge Add-ons publisher."""

from __future__ import annotations

import json
import os
import tempfile
import threading
import unittest
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import Any

from packaging.extension.publish import edge, env_util


class EnvUtilTests(unittest.TestCase):
    def test_load_dotenv_strips_quotes_comments_and_export(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            env_file = Path(tmp) / ".env"
            env_file.write_text(
                "\n".join(
                    [
                        "# comment line",
                        "",
                        'EDGE_PRODUCT_ID="prod-123"',
                        "export EDGE_CLIENT_ID='client-456'",
                        "EDGE_API_KEY=secret-7890",
                    ]
                ),
                encoding="utf-8",
            )
            keys = ("EDGE_PRODUCT_ID", "EDGE_CLIENT_ID", "EDGE_API_KEY")
            saved = {k: os.environ.pop(k, None) for k in keys}
            try:
                loaded = env_util.load_dotenv(env_file)
                self.assertEqual(loaded["EDGE_PRODUCT_ID"], "prod-123")
                self.assertEqual(os.environ["EDGE_CLIENT_ID"], "client-456")
                self.assertEqual(os.environ["EDGE_API_KEY"], "secret-7890")
            finally:
                for k, v in saved.items():
                    if v is None:
                        os.environ.pop(k, None)
                    else:
                        os.environ[k] = v

    def test_mask_secret_redacts_middle(self) -> None:
        self.assertEqual(env_util.mask_secret(""), "<empty>")
        self.assertEqual(env_util.mask_secret("12345678"), "********")
        self.assertEqual(env_util.mask_secret("abcd1234wxyz"), "abcd...wxyz")

    def test_require_env_rejects_placeholders(self) -> None:
        saved = os.environ.get("EDGE_TEST_PLACEHOLDER")
        os.environ["EDGE_TEST_PLACEHOLDER"] = "your-edge-api-key"
        try:
            with self.assertRaises(ValueError):
                env_util.require_env(["EDGE_TEST_PLACEHOLDER"])
        finally:
            if saved is None:
                os.environ.pop("EDGE_TEST_PLACEHOLDER", None)
            else:
                os.environ["EDGE_TEST_PLACEHOLDER"] = saved


class ExtractOperationIdTests(unittest.TestCase):
    def test_handles_bare_guid_and_full_url(self) -> None:
        self.assertEqual(
            edge.extract_operation_id("12345678-1234-1234-1234-123456789abc"),
            "12345678-1234-1234-1234-123456789abc",
        )
        self.assertEqual(
            edge.extract_operation_id(
                "https://api.addons.microsoftedge.microsoft.com/v1/products/p1/submissions/operations/op-42/"
            ),
            "op-42",
        )


def _start_mock_server(state: dict[str, Any]) -> tuple[ThreadingHTTPServer, threading.Thread, str]:
    class Handler(BaseHTTPRequestHandler):
        def log_message(self, format: str, *args: Any) -> None:  # noqa: A002
            return

        def _send_json(self, code: int, payload: dict[str, Any], headers: dict[str, str] | None = None) -> None:
            raw = json.dumps(payload).encode("utf-8")
            self.send_response(code)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(raw)))
            if headers:
                for k, v in headers.items():
                    self.send_header(k, v)
            self.end_headers()
            self.wfile.write(raw)

        def do_POST(self) -> None:  # noqa: N802
            length = int(self.headers.get("Content-Length", "0"))
            body = self.rfile.read(length)
            state["requests"].append(
                {
                    "method": "POST",
                    "path": self.path,
                    "auth": self.headers.get("Authorization"),
                    "client_id": self.headers.get("X-ClientID"),
                    "content_type": self.headers.get("Content-Type"),
                    "body": body,
                }
            )
            if self.path.endswith("/submissions/draft/package"):
                self._send_json(202, {}, {"Location": "upload-op-1"})
            elif self.path.endswith("/submissions"):
                self._send_json(
                    202,
                    {},
                    {
                        "Location": "https://api.addons.microsoftedge.microsoft.com/v1/products/p1/submissions/operations/pub-op-2"
                    },
                )
            else:
                self._send_json(404, {"message": "not found"})

        def do_GET(self) -> None:  # noqa: N802
            state["requests"].append(
                {
                    "method": "GET",
                    "path": self.path,
                    "auth": self.headers.get("Authorization"),
                    "client_id": self.headers.get("X-ClientID"),
                }
            )
            if "/draft/package/operations/upload-op-1" in self.path:
                state["upload_polls"] += 1
                if state["fail_upload"]:
                    self._send_json(
                        200,
                        {
                            "status": "Failed",
                            "errorCode": "BadManifest",
                            "message": "Invalid manifest",
                            "errors": [{"message": "Missing icon"}],
                        },
                    )
                elif state["upload_polls"] == 1:
                    self._send_json(200, {"status": "InProgress"})
                else:
                    self._send_json(200, {"status": "Succeeded"})
            elif "/submissions/operations/pub-op-2" in self.path:
                self._send_json(200, {"status": "Succeeded"})
            else:
                self._send_json(404, {"message": "not found"})

    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    port = server.server_address[1]
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    return server, thread, f"http://127.0.0.1:{port}"


class EdgePublishIntegrationTests(unittest.TestCase):
    def setUp(self) -> None:
        self._env_backup = {
            k: os.environ.pop(k, None)
            for k in (
                "EDGE_PRODUCT_ID",
                "EDGE_CLIENT_ID",
                "EDGE_API_KEY",
                "EDGE_API_BASE_URL",
                "EDGE_PUBLISH_NOTES",
            )
        }
        self._tmp = tempfile.TemporaryDirectory()
        self.zip_path = Path(self._tmp.name) / "ext.zip"
        self.zip_path.write_bytes(b"PK\x03\x04fakezip")
        self.env_file = Path(self._tmp.name) / ".env"

    def tearDown(self) -> None:
        self._tmp.cleanup()
        for k, v in self._env_backup.items():
            if v is None:
                os.environ.pop(k, None)
            else:
                os.environ[k] = v

    def _write_env(self, base_url: str) -> None:
        self.env_file.write_text(
            "\n".join(
                [
                    "EDGE_PRODUCT_ID=prod-abc",
                    "EDGE_CLIENT_ID=client-xyz",
                    "EDGE_API_KEY=apikey-secret-1234",
                    f"EDGE_API_BASE_URL={base_url}",
                ]
            ),
            encoding="utf-8",
        )

    def test_full_upload_poll_and_publish_flow(self) -> None:
        state: dict[str, Any] = {"requests": [], "upload_polls": 0, "fail_upload": False}
        server, thread, base_url = _start_mock_server(state)
        try:
            self._write_env(base_url)
            code = edge.main(
                [
                    "--env-file",
                    str(self.env_file),
                    "--zip",
                    str(self.zip_path),
                    "--notes",
                    "Release v0.2.0",
                    "--poll-interval",
                    "0.01",
                ]
            )
            self.assertEqual(code, 0)
            posts = [r for r in state["requests"] if r["method"] == "POST"]
            self.assertEqual(len(posts), 2)
            self.assertEqual(posts[0]["path"], "/v1/products/prod-abc/submissions/draft/package")
            self.assertEqual(posts[0]["auth"], "ApiKey apikey-secret-1234")
            self.assertEqual(posts[0]["client_id"], "client-xyz")
            self.assertEqual(posts[0]["content_type"], "application/zip")
            self.assertEqual(posts[0]["body"], b"PK\x03\x04fakezip")

            self.assertEqual(posts[1]["path"], "/v1/products/prod-abc/submissions")
            self.assertEqual(posts[1]["content_type"], "application/json")
            self.assertEqual(json.loads(posts[1]["body"].decode("utf-8")), {"notes": "Release v0.2.0"})
            self.assertEqual(state["upload_polls"], 2)
        finally:
            server.shutdown()
            server.server_close()
            thread.join(timeout=2)

    def test_upload_only_skips_publish_post(self) -> None:
        state: dict[str, Any] = {"requests": [], "upload_polls": 0, "fail_upload": False}
        server, thread, base_url = _start_mock_server(state)
        try:
            self._write_env(base_url)
            code = edge.main(
                [
                    "--env-file",
                    str(self.env_file),
                    "--zip",
                    str(self.zip_path),
                    "--upload-only",
                    "--poll-interval",
                    "0.01",
                ]
            )
            self.assertEqual(code, 0)
            posts = [r for r in state["requests"] if r["method"] == "POST"]
            self.assertEqual(len(posts), 1)
            self.assertTrue(posts[0]["path"].endswith("/submissions/draft/package"))
        finally:
            server.shutdown()
            server.server_close()
            thread.join(timeout=2)

    def test_failed_upload_returns_nonzero(self) -> None:
        state: dict[str, Any] = {"requests": [], "upload_polls": 0, "fail_upload": True}
        server, thread, base_url = _start_mock_server(state)
        try:
            self._write_env(base_url)
            code = edge.main(
                [
                    "--env-file",
                    str(self.env_file),
                    "--zip",
                    str(self.zip_path),
                    "--poll-interval",
                    "0.01",
                ]
            )
            self.assertEqual(code, 1)
        finally:
            server.shutdown()
            server.server_close()
            thread.join(timeout=2)


if __name__ == "__main__":
    unittest.main()
