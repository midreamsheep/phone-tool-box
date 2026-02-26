const pluginId = "volume-control";
const resultEl = document.getElementById("result");
const volumeInput = document.getElementById("volumeInput");
const volumeValue = document.getElementById("volumeValue");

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

volumeInput.addEventListener("input", () => {
  volumeValue.textContent = volumeInput.value;
});

document.getElementById("getVolumeBtn").addEventListener("click", async () => {
  try {
    const data = await callAction("audio.get_volume");
    renderResult(data);
    const next = data && data.payload && data.payload.value;
    if (typeof next === "number") {
      volumeInput.value = String(next);
      volumeValue.textContent = String(next);
    }
  } catch (e) {
    renderResult(e);
  }
});

document.getElementById("setVolumeBtn").addEventListener("click", async () => {
  try {
    const value = Number(volumeInput.value);
    const data = await callAction("audio.set_volume", { value });
    renderResult(data);
  } catch (e) {
    renderResult(e);
  }
});

document.getElementById("toggleMuteBtn").addEventListener("click", async () => {
  try {
    const data = await callAction("audio.toggle_mute");
    renderResult(data);
  } catch (e) {
    renderResult(e);
  }
});
