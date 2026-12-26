# Privacy Policy — Arham Download Manager

**Effective Date:** December 26, 2026  
**Developer:** Kamruzzman Shuvo ([https://github.com/kazishuvo22](https://github.com/kazishuvo22))

This Privacy Policy applies to the **Arham Download Manager** browser extension (for Microsoft Edge, Google Chrome, Brave, and Mozilla Firefox) and the **Arham Download Manager** desktop application.

## 1. No Data Collection

Arham Download Manager does **not** collect, sell, rent, share, or transmit any personal information, browsing history, analytics, crash reports, or telemetry to the developer or any third party.

There are no developer-operated servers, tracking scripts, advertisements, or user accounts.

## 2. Browser Extension — Local-Only Processing

Every permission requested by the browser extension is used solely to connect your browser to the locally installed Arham Download Manager desktop application on your own device:

- **Download Handoff (`downloads`, `contextMenus`, `nativeMessaging`):** When automatic interception is enabled (or when you click *"Download with Arham Download Manager"*), the extension sends the download URL, suggested filename, referrer URL, and browser user-agent directly to the local native messaging host (`com.arham.download_manager`) on your computer. The duplicate browser download is only canceled after the local desktop application confirms receipt.
- **Session Cookies (`cookies`):** At the moment a download is handed off, the extension reads cookies strictly for that specific download URL (`cookies.getAll({ url })`) so authenticated downloads can proceed in your local desktop application. Cookies are never stored by the extension, logged, or sent to any external server.
- **Passive Media Detection (`webRequest`):** The extension performs read-only, non-blocking observation of requests matching media streams (`.m3u8`, `.mpd`, `.mp4`, `.webm`) so you can choose to download them from the popup. Detected URLs are held solely in memory per tab and are automatically cleared when the tab navigates or closes.
- **Preferences (`storage`):** Your extension settings (whether download interception is enabled and the minimum file size threshold) are saved using the browser's built-in `storage.sync` API.
- **No Remote Code:** All JavaScript, HTML, and CSS files are bundled directly inside the extension package. The extension does not load external scripts or WebAssembly modules and does not use `eval()` or dynamic code execution.

Local communication between the native messaging host and the desktop application uses an authenticated `127.0.0.1` loopback IPC channel protected by a per-user 256-bit token (never exposed to the network).

## 3. Desktop Application

- **User-Initiated Downloads:** The desktop application connects only to the URLs you explicitly choose to download.
- **Optional Update Checks:** By default, the desktop application checks the public GitHub Releases page (`https://github.com/kazishuvo22/arham-download-manager/releases/latest`, with fallback to the public GitHub Releases API) on startup to notify you when a newer version is available. This check does not send any personal data or usage analytics and can be disabled at any time in **Settings → About**.
- **Local Storage:** Download history (`downloads.db`) and application preferences (`gui_settings.json`) are stored locally on your device.

## 4. Open Source & Transparency

The complete source code for both the browser extension and the desktop application is publicly available and auditable at:

- [https://github.com/kazishuvo22/arham-download-manager](https://github.com/kazishuvo22/arham-download-manager)

## 5. Changes to This Policy

If this Privacy Policy is updated in the future, the revised version will be posted in this repository with an updated effective date.

## 6. Contact

If you have any questions about this Privacy Policy, you can reach the developer at:

- **GitHub:** [https://github.com/kazishuvo22](https://github.com/kazishuvo22)
- **Email:** kazishuvomain@gmail.com
