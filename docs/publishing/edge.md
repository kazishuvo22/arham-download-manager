# Microsoft Edge Add-ons Publish API (v1.1)

This guide covers automated package uploads and submissions for the **Microsoft Edge Add-ons Store** only, using the official [Microsoft Edge Add-ons Publish API v1.1](https://learn.microsoft.com/en-us/microsoft-edge/extensions/update/api/using-addons-api?tabs=v1-1).

Implementation: [packaging/extension/publish/edge.py](../../packaging/extension/publish/edge.py) (pure Python stdlib, zero external dependencies).

## 1. Prerequisites

1. Create your initial extension listing manually in [Microsoft Partner Center](https://partner.microsoft.com/dashboard/microsoftedge/overview).
2. In Partner Center, open **Publish API**, enable **API credentials** (v1.1 API Key experience), and copy:
   - **Product ID** (`EDGE_PRODUCT_ID`)
   - **Client ID** (`EDGE_CLIENT_ID`)
   - **API Key** (`EDGE_API_KEY`)

## 2. Configure `.env`

Copy `.env.example` to `.env` (`.env` is gitignored so secrets are never committed):

```powershell
# Windows (PowerShell)
Copy-Item .env.example .env
```

```bash
# macOS / Linux
cp .env.example .env
```

Fill in the `EDGE_*` variables in `.env`:

```dotenv
EDGE_PRODUCT_ID=xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx
EDGE_CLIENT_ID=xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx
EDGE_API_KEY=your-secret-api-key
EDGE_PUBLISH_NOTES=Updated extension package.
```

> Optional: `EDGE_API_BASE_URL` defaults to `https://api.addons.microsoftedge.microsoft.com`.

## 3. Commands

### Dry run (validate `.env` and build `.zip` without calling the API)
```powershell
python packaging/extension/publish/edge.py --dry-run
```

### Upload draft package only (do not publish yet)
```powershell
python packaging/extension/publish/edge.py --upload-only
```

### Build, upload, and publish update
```powershell
python packaging/extension/publish/edge.py --notes "Release v0.2.0: bug fixes and improvements."
```

If `--zip` is omitted, the script automatically builds a fresh Edge archive via:
```powershell
python packaging/extension/package-extension.py --target edge
```

To publish an existing archive instead:
```powershell
python packaging/extension/publish/edge.py --zip dist/arham-download-manager-0.2.0-extension-edge.zip
```

### Check status of an existing operation
```powershell
python packaging/extension/publish/edge.py --status-only --operation-id <OPERATION_ID> --kind upload
python packaging/extension/publish/edge.py --status-only --operation-id <OPERATION_ID> --kind publish
```

### Custom `.env` path or polling intervals
```powershell
python packaging/extension/publish/edge.py --env-file .env.edge --poll-interval 5 --timeout 300
```

## 4. API Workflow (v1.1)

Every request sends:
- `Authorization: ApiKey <EDGE_API_KEY>`
- `X-ClientID: <EDGE_CLIENT_ID>`

1. **Upload draft:** `POST /v1/products/{productID}/submissions/draft/package` (`Content-Type: application/zip`) → `202 Accepted` + `Location` operation ID.
2. **Poll upload:** `GET /v1/products/{productID}/submissions/draft/package/operations/{operationID}` until `status == "Succeeded"`.
3. **Publish draft:** `POST /v1/products/{productID}/submissions` (`{"notes": "..."}`) → `202 Accepted` + `Location` operation ID.
4. **Poll publish:** `GET /v1/products/{productID}/submissions/operations/{operationID}` until `status == "Succeeded"`.

## 5. Key Rotation & Security

- Never commit `.env` or share `EDGE_API_KEY`.
- If you click **Turn off API credentials** in Partner Center, the existing `EDGE_API_KEY` stops working immediately. Re-enable credentials and update `.env` before running the publisher again.
- Run the local unit tests anytime:
  ```powershell
  python -m unittest discover -s packaging/extension/publish -p "test_*.py" -v
  ```
