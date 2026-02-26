const pluginId = "media-control";
const resultEl = document.getElementById("result");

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

document.getElementById("prevBtn").addEventListener("click", async () => {
  try {
    const data = await callAction("media.previous");
    renderResult(data);
  } catch (e) {
    renderResult(e);
  }
});

document.getElementById("playPauseBtn").addEventListener("click", async () => {
  try {
    const data = await callAction("media.play_pause");
    renderResult(data);
  } catch (e) {
    renderResult(e);
  }
});

document.getElementById("nextBtn").addEventListener("click", async () => {
  try {
    const data = await callAction("media.next");
    renderResult(data);
  } catch (e) {
    renderResult(e);
  }
});
