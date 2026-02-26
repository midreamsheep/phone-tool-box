const summary = document.getElementById("summary");
const pagerMeta = document.getElementById("pagerMeta");
const grid = document.getElementById("grid");
const empty = document.getElementById("empty");
const prevBtn = document.getElementById("prevBtn");
const nextBtn = document.getElementById("nextBtn");

const query = new URLSearchParams(location.search);
let currentPage = Number(query.get("page") || "1");
const pageSize = 6;
let activeAccessToken = "";

const sessionClient = window.PtbSessionClient;
if (!sessionClient) {
  throw new Error("PtbSessionClient 未加载");
}

function pageUrl(page) {
  const next = new URL(location.href);
  next.searchParams.set("page", String(page));
  return next.toString();
}

function setPage(page) {
  history.replaceState(null, "", pageUrl(page));
  currentPage = page;
  load();
}

function render(data) {
  const pages = data.pages || [];
  const meta = data.meta || {};
  summary.textContent = `共 ${meta.total || 0} 个页面`;
  pagerMeta.textContent = `第 ${meta.page || 1} / ${meta.total_pages || 0} 页`;
  prevBtn.disabled = !meta.has_prev;
  nextBtn.disabled = !meta.has_next;

  if (pages.length === 0) {
    grid.innerHTML = "";
    empty.style.display = "block";
    return;
  }

  empty.style.display = "none";
  grid.innerHTML = pages
    .map(
      (item) => `
        <article class="card">
          <h3>${item.title}</h3>
          <p class="hint">${item.plugin_name} · ${item.plugin_id}</p>
          <p class="desc">${item.description || ""}</p>
          <div class="actions">
            <a class="link-btn" href="${sessionClient.withAccessToken(item.route, activeAccessToken)}">打开页面</a>
          </div>
        </article>
      `,
    )
    .join("");
}

async function load() {
  try {
    activeAccessToken = await sessionClient.ensureAccessToken({
      preferQuery: false,
      reuseCachedAccess: false,
      clientIdPrefix: "web-host",
    });

    const resp = await fetch(`/api/home?page=${currentPage}&page_size=${pageSize}`);
    if (!resp.ok) throw new Error(`HTTP ${resp.status}`);
    const data = await resp.json();
    render(data);
  } catch (e) {
    summary.textContent = "加载失败";
    grid.innerHTML = "";
    empty.style.display = "block";
    const msg =
      e && typeof e === "object" && "message" in e ? e.message : String(e);
    empty.textContent = `主页加载失败：${msg}`;
  }
}

prevBtn.addEventListener("click", () => setPage(Math.max(1, currentPage - 1)));
nextBtn.addEventListener("click", () => setPage(currentPage + 1));
load();
