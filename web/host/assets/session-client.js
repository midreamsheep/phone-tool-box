(function (global) {
  const ACCESS_TOKEN_KEY = "ptb_access_token";
  const REFRESH_TOKEN_KEY = "ptb_refresh_token";
  const CLIENT_ID_KEY = "ptb_client_id";

  function resolveClientId(prefix) {
    const existing = localStorage.getItem(CLIENT_ID_KEY);
    if (existing) return existing;
    const generated = `${prefix}-${Date.now()}-${Math.random().toString(16).slice(2)}`;
    localStorage.setItem(CLIENT_ID_KEY, generated);
    return generated;
  }

  function saveSession(session) {
    if (session && session.access_token) {
      localStorage.setItem(ACCESS_TOKEN_KEY, session.access_token);
    }
    if (session && session.refresh_token) {
      localStorage.setItem(REFRESH_TOKEN_KEY, session.refresh_token);
    }
  }

  function clearSession() {
    localStorage.removeItem(ACCESS_TOKEN_KEY);
    localStorage.removeItem(REFRESH_TOKEN_KEY);
  }

  function readAccessTokenFromQuery() {
    const fromQuery = new URLSearchParams(location.search).get("access_token");
    if (fromQuery && fromQuery.trim() !== "") {
      localStorage.setItem(ACCESS_TOKEN_KEY, fromQuery);
      return fromQuery;
    }
    return "";
  }

  async function refreshSession(refreshToken) {
    const resp = await fetch("/api/session/refresh", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ refresh_token: refreshToken }),
    });
    const data = await resp.json();
    if (!resp.ok) throw data;
    saveSession(data);
    return data.access_token || "";
  }

  async function pairAndCreateSession(clientIdPrefix) {
    const pairResp = await fetch("/api/pair/request", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: "{}",
    });
    const pairData = await pairResp.json();
    if (!pairResp.ok) throw pairData;

    const confirmResp = await fetch("/api/pair/confirm", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        pair_id: pairData.pair_id,
        pair_code: pairData.pair_code,
        client_id: resolveClientId(clientIdPrefix),
      }),
    });
    const confirmData = await confirmResp.json();
    if (!confirmResp.ok) throw confirmData;
    saveSession(confirmData);
    return confirmData.access_token || "";
  }

  async function ensureAccessToken(options = {}) {
    const {
      preferQuery = true,
      reuseCachedAccess = true,
      clientIdPrefix = "web-client",
    } = options;

    if (preferQuery) {
      const fromQuery = readAccessTokenFromQuery();
      if (fromQuery) return fromQuery;
    }

    if (reuseCachedAccess) {
      const accessToken = localStorage.getItem(ACCESS_TOKEN_KEY) || "";
      if (accessToken) return accessToken;
    }

    const refreshToken = localStorage.getItem(REFRESH_TOKEN_KEY) || "";
    if (refreshToken) {
      try {
        return await refreshSession(refreshToken);
      } catch {
        clearSession();
      }
    }

    return pairAndCreateSession(clientIdPrefix);
  }

  function withAccessToken(route, accessToken) {
    if (!accessToken) return route;
    const url = new URL(route, location.origin);
    url.searchParams.set("access_token", accessToken);
    return `${url.pathname}${url.search}`;
  }

  async function callPluginAction(pluginId, action, payload = {}, options = {}) {
    const { clientIdPrefix = "plugin-ui", retryOnSessionInvalid = true } = options;

    let accessToken = await ensureAccessToken({
      preferQuery: true,
      reuseCachedAccess: true,
      clientIdPrefix,
    });

    const doRequest = async (token) => {
      const headers = { "content-type": "application/json" };
      if (token) headers.Authorization = `Bearer ${token}`;
      const resp = await fetch(`/api/plugins/${pluginId}/action/${action}`, {
        method: "POST",
        headers,
        body: JSON.stringify({ payload }),
      });
      const data = await resp.json();
      return { resp, data };
    };

    let { resp, data } = await doRequest(accessToken);
    if (
      retryOnSessionInvalid &&
      !resp.ok &&
      data &&
      data.code === "SESSION_INVALID"
    ) {
      clearSession();
      accessToken = await ensureAccessToken({
        preferQuery: true,
        reuseCachedAccess: false,
        clientIdPrefix,
      });
      ({ resp, data } = await doRequest(accessToken));
    }

    if (!resp.ok) throw data;
    return data;
  }

  global.PtbSessionClient = {
    ensureAccessToken,
    withAccessToken,
    callPluginAction,
    clearSession,
  };
})(window);
