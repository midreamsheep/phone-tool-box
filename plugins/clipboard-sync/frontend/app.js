const pluginId = "clipboard-sync";
const resultEl = document.getElementById("result");
const clipText = document.getElementById("clipText");
const sourceId = `android-web-${Math.random().toString(36).slice(2, 8)}`;
let sourceRevision = 0;
let lastHash = "";

const sessionClient = window.PtbSessionClient;
if (!sessionClient) {
  throw new Error("PtbSessionClient 未加载");
}

function renderResult(v) {
  resultEl.textContent = JSON.stringify(v, null, 2);
}

function textHash(text) {
  // 轻量 FNV-1a，用于客户端侧去重标记，不用于安全场景。
  let h = 0x811c9dc5;
  for (let i = 0; i < text.length; i += 1) {
    h ^= text.charCodeAt(i);
    h = Math.imul(h, 0x01000193);
  }
  return (h >>> 0).toString(16).padStart(8, "0");
}

async function callAction(action, payload = {}) {
  return sessionClient.callPluginAction(pluginId, action, payload, {
    clientIdPrefix: "plugin-ui",
    retryOnSessionInvalid: true,
  });
}

document.getElementById("getBtn").addEventListener("click", async () => {
  try {
    const data = await callAction("clipboard.get");
    const payload = data && data.payload ? data.payload : {};
    if (typeof payload.text === "string") {
      clipText.value = payload.text;
    }
    if (typeof payload.content_hash === "string") {
      lastHash = payload.content_hash;
    }
    renderResult(data);
  } catch (e) {
    renderResult(e);
  }
});

document.getElementById("setBtn").addEventListener("click", async () => {
  try {
    const text = clipText.value;
    sourceRevision += 1;
    const data = await callAction("clipboard.set", {
      text,
      source_id: sourceId,
      revision: sourceRevision,
      content_hash: textHash(text),
    });
    const payload = data && data.payload ? data.payload : {};
    if (typeof payload.content_hash === "string") {
      lastHash = payload.content_hash;
    }
    renderResult(data);
  } catch (e) {
    renderResult(e);
  }
});

document.getElementById("subBtn").addEventListener("click", async () => {
  try {
    const data = await callAction("clipboard.subscribe", { last_hash: lastHash });
    const payload = data && data.payload ? data.payload : {};
    const snapshot = payload.snapshot || {};
    if (typeof snapshot.text === "string" && payload.changed) {
      clipText.value = snapshot.text;
    }
    if (typeof snapshot.content_hash === "string") {
      lastHash = snapshot.content_hash;
    }
    renderResult(data);
  } catch (e) {
    renderResult(e);
  }
});
