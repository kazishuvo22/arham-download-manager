const api = typeof browser !== "undefined" ? browser : chrome;

const statusBadge = document.getElementById("statusBadge");
const enabledToggle = document.getElementById("enabledToggle");
const minSizeSelect = document.getElementById("minSizeSelect");
const manualUrl = document.getElementById("manualUrl");
const manualBtn = document.getElementById("manualBtn");
const feedback = document.getElementById("feedback");
const mediaList = document.getElementById("mediaList");

function setFeedback(text, isError = false) {
  feedback.textContent = text;
  feedback.style.color = isError ? "#f43f5e" : "#94a3b8";
}

function loadSettings() {
  api.storage.sync.get(
    { enabled: true, minSizeBytes: 1024 * 1024 },
    (items) => {
      enabledToggle.checked = Boolean(items.enabled);
      minSizeSelect.value = String(items.minSizeBytes);
    }
  );
}

function checkHost() {
  api.runtime.sendMessage({ type: "ping" }, (res) => {
    if (res && res.ok) {
      statusBadge.textContent = `Connected v${res.version || "0.1"}`;
      statusBadge.className = "badge online";
    } else {
      statusBadge.textContent = "Offline";
      statusBadge.className = "badge offline";
    }
  });
}

function loadMediaForActiveTab() {
  api.tabs.query({ active: true, currentWindow: true }, (tabs) => {
    const active = tabs && tabs[0];
    if (!active) return;
    api.runtime.sendMessage({ type: "get_media", tabId: active.id }, (res) => {
      const items = res && Array.isArray(res.media) ? res.media : [];
      mediaList.innerHTML = "";
      if (items.length === 0) {
        const li = document.createElement("li");
        li.className = "empty";
        li.textContent = "No streams detected on this tab.";
        mediaList.appendChild(li);
        return;
      }
      for (const m of items) {
        const li = document.createElement("li");
        li.className = "media-item";

        const label = document.createElement("div");
        label.className = "media-label";
        label.title = m.url;

        const kind = document.createElement("span");
        kind.className = "media-kind";
        kind.textContent = m.kind;

        const name = m.url.split("?")[0].split("/").pop() || m.url;
        label.appendChild(kind);
        label.appendChild(document.createTextNode(name));

        const btn = document.createElement("button");
        btn.textContent = "Get";
        btn.addEventListener("click", () => {
          api.runtime.sendMessage(
            { type: "download", url: m.url, referrer: active.url },
            (resp) => {
              if (resp && resp.ok) {
                setFeedback(`Sent ${name} to Arham DM.`);
              } else {
                setFeedback((resp && resp.error) || "Failed to send.", true);
              }
            }
          );
        });

        li.appendChild(label);
        li.appendChild(btn);
        mediaList.appendChild(li);
      }
    });
  });
}

enabledToggle.addEventListener("change", () => {
  api.storage.sync.set({ enabled: enabledToggle.checked });
});

minSizeSelect.addEventListener("change", () => {
  api.storage.sync.set({ minSizeBytes: Number(minSizeSelect.value) });
});

manualBtn.addEventListener("click", () => {
  const url = manualUrl.value.trim();
  if (!/^https?:\/\//i.test(url)) {
    setFeedback("Enter a valid http:// or https:// URL.", true);
    return;
  }
  api.runtime.sendMessage({ type: "download", url }, (resp) => {
    if (resp && resp.ok) {
      manualUrl.value = "";
      setFeedback("Queued in Arham Download Manager.");
    } else {
      setFeedback((resp && resp.error) || "Host unavailable.", true);
    }
  });
});

loadSettings();
checkHost();
loadMediaForActiveTab();
