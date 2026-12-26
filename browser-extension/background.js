const api = typeof browser !== "undefined" ? browser : chrome;
const NATIVE_HOST = "com.arham.download_manager";

const DEFAULT_SETTINGS = {
  enabled: true,
  minSizeBytes: 1024 * 1024, // 1 MiB
  connections: 8,
  ignoredExtensions: ["html", "htm", "mhtml", "txt", "svg"]
};

const MEDIA_REGEX = /\.(m3u8|mpd|mp4|webm)(\?|#|$)/i;
const tabMedia = new Map();

function getSettings() {
  return new Promise((resolve) => {
    api.storage.sync.get(DEFAULT_SETTINGS, (items) => {
      resolve({ ...DEFAULT_SETTINGS, ...(items || {}) });
    });
  });
}

function sendNative(payload) {
  return new Promise((resolve) => {
    try {
      api.runtime.sendNativeMessage(NATIVE_HOST, payload, (response) => {
        const err = api.runtime.lastError;
        if (err) {
          resolve({ ok: false, error: err.message });
        } else {
          resolve(response || { ok: false, error: "empty response" });
        }
      });
    } catch (e) {
      resolve({ ok: false, error: String(e) });
    }
  });
}

function getCookieHeader(url) {
  return new Promise((resolve) => {
    if (!api.cookies || !url) {
      resolve("");
      return;
    }
    try {
      api.cookies.getAll({ url }, (cookies) => {
        if (api.runtime.lastError || !Array.isArray(cookies)) {
          resolve("");
          return;
        }
        resolve(cookies.map((c) => `${c.name}=${c.value}`).join("; "));
      });
    } catch (_e) {
      resolve("");
    }
  });
}

function extensionOf(urlOrName) {
  if (!urlOrName) return "";
  const clean = String(urlOrName).split("?")[0].split("#")[0];
  const lastDot = clean.lastIndexOf(".");
  if (lastDot < 0) return "";
  return clean.slice(lastDot + 1).toLowerCase();
}

async function handoffDownload({ url, filename, referrer, connections }) {
  const cookies = await getCookieHeader(url);
  return sendNative({
    type: "download",
    url,
    filename: filename || undefined,
    referrer: referrer || undefined,
    userAgent: navigator.userAgent,
    cookies: cookies || undefined,
    connections: connections || DEFAULT_SETTINGS.connections
  });
}

api.runtime.onInstalled.addListener(() => {
  api.contextMenus.create({
    id: "adm-download-target",
    title: "Download with Arham Download Manager",
    contexts: ["link", "image", "audio", "video"]
  });
});

api.contextMenus.onClicked.addListener(async (info, tab) => {
  if (info.menuItemId !== "adm-download-target") return;
  const targetUrl = info.linkUrl || info.srcUrl;
  if (!targetUrl || !/^https?:\/\//i.test(targetUrl)) return;
  const settings = await getSettings();
  await handoffDownload({
    url: targetUrl,
    referrer: tab && tab.url ? tab.url : info.pageUrl,
    connections: settings.connections
  });
});

api.downloads.onCreated.addListener(async (item) => {
  const url = item.finalUrl || item.url;
  if (!url || !/^https?:\/\//i.test(url)) return;

  const settings = await getSettings();
  if (!settings.enabled) return;

  const ext = extensionOf(item.filename || url);
  if (ext && settings.ignoredExtensions.includes(ext)) return;

  if (
    settings.minSizeBytes > 0 &&
    typeof item.totalBytes === "number" &&
    item.totalBytes > 0 &&
    item.totalBytes < settings.minSizeBytes
  ) {
    return;
  }

  const res = await handoffDownload({
    url,
    filename: item.filename ? item.filename.split(/[\\/]/).pop() : undefined,
    referrer: item.referrer,
    connections: settings.connections
  });

  // Only cancel the browser download after Arham confirms successful handoff.
  if (res && res.ok) {
    api.downloads.cancel(item.id, () => {
      api.downloads.erase({ id: item.id });
    });
  }
});

if (api.webRequest && api.webRequest.onBeforeRequest) {
  api.webRequest.onBeforeRequest.addListener(
    (details) => {
      if (details.tabId < 0 || !MEDIA_REGEX.test(details.url)) return;
      let list = tabMedia.get(details.tabId);
      if (!list) {
        list = [];
        tabMedia.set(details.tabId, list);
      }
      if (!list.some((m) => m.url === details.url)) {
        list.unshift({
          url: details.url,
          kind: details.url.toLowerCase().includes(".m3u8")
            ? "HLS"
            : details.url.toLowerCase().includes(".mpd")
              ? "DASH"
              : "VIDEO",
          ts: Date.now()
        });
        if (list.length > 20) list.pop();
      }
    },
    { urls: ["http://*/*", "https://*/*"] }
  );
}

api.tabs.onRemoved.addListener((tabId) => {
  tabMedia.delete(tabId);
});

api.tabs.onUpdated.addListener((tabId, changeInfo) => {
  if (changeInfo.status === "loading" && changeInfo.url) {
    tabMedia.delete(tabId);
  }
});

api.runtime.onMessage.addListener((message, _sender, sendResponse) => {
  if (!message || !message.type) return false;

  if (message.type === "ping") {
    sendNative({ type: "ping" }).then(sendResponse);
    return true;
  }

  if (message.type === "get_media") {
    const list = tabMedia.get(message.tabId) || [];
    sendResponse({ ok: true, media: list });
    return false;
  }

  if (message.type === "download") {
    getSettings().then(async (settings) => {
      const res = await handoffDownload({
        url: message.url,
        filename: message.filename,
        referrer: message.referrer,
        connections: settings.connections
      });
      sendResponse(res);
    });
    return true;
  }

  return false;
});
