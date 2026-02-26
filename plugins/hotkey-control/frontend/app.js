const pluginId = "hotkey-control";
const resultEl = document.getElementById("result");
const hotkeyInput = document.getElementById("hotkeyInput");

const sessionClient = window.PtbSessionClient;
if (!sessionClient) {
  throw new Error("PtbSessionClient 未加载");
}

function renderResult(v) {
  resultEl.textContent = JSON.stringify(v, null, 2);
}

async function callAction(action, payload = {}) {
  return sessionClient.callPluginAction(pluginId, action, payload, {
    clientIdPrefix: "plugin-ui",
    retryOnSessionInvalid: true,
  });
}

document.getElementById("registerBtn").addEventListener("click", async () => {
  try {
    const hotkey = hotkeyInput.value.trim();
    const data = await callAction("hotkey.register", { hotkey });
    renderResult(data);
  } catch (e) {
    renderResult(e);
  }
});

document.getElementById("unregisterBtn").addEventListener("click", async () => {
  try {
    const hotkey = hotkeyInput.value.trim();
    const data = await callAction("hotkey.unregister", { hotkey });
    renderResult(data);
  } catch (e) {
    renderResult(e);
  }
});
