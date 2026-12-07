const invoke = window.__TAURI__ && window.__TAURI__.core ? window.__TAURI__.core.invoke : null;

const state = {
  range: "today",
  sel: null,
  data: null,
  sys: null,
  expanded: null,
  detail: null,
  icons: new Map(),
  iconTries: new Map(),
  settings: null,
};

const $ = (id) => document.getElementById(id);

function fmtDur(secs) {
  const s = Math.max(0, Math.round(secs || 0));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  if (h > 0) return `${h} 小时 ${m} 分`;
  if (m > 0) return `${m} 分钟`;
  if (s > 0) return `${s} 秒`;
  return "0 分钟";
}

function fmtHero(secs) {
  const s = Math.max(0, Math.round(secs || 0));
  if (s === 0) return "0 分钟";
  if (s < 60) return `${s} 秒`;
  const m = Math.floor(s / 60);
  if (m < 60) return `${m} 分钟`;
  const h = Math.floor(m / 60);
  const mm = m % 60;
  return mm > 0 ? `${h} 小时 ${mm} 分` : `${h} 小时`;
}

function gb(bytes) {
  return (bytes / 1024 / 1024 / 1024).toFixed(1);
}

function toast(msg) {
  const el = $("toast");
  el.textContent = msg;
  el.classList.add("show");
  clearTimeout(toast._t);
  toast._t = setTimeout(() => el.classList.remove("show"), 2200);
}

function initials(name) {
  const s = (name || "?").trim();
  return s ? s.slice(0, 1).toUpperCase() : "?";
}

async function refresh() {
  if (document.hidden) return;
  if (!invoke) {
    $("statusLine").textContent = "请在应用窗口中使用（未检测到 Tauri 接口）";
    return;
  }
  try {
    const data = await invoke("dashboard", {
      range: state.range,
      sel: state.sel || null,
    });
    state.data = data;
    renderDashboard(data);
    renderIcons(data.apps);
    if (state.expanded) {
      await loadDetail(state.expanded);
    }
  } catch (e) {
    $("statusLine").textContent = "读取失败：" + String(e).slice(0, 80);
  }
}

async function refreshSystem() {
  if (document.hidden) return;
  if (!invoke) return;
  try {
    const sys = await invoke("system");
    state.sys = sys;
    renderSystem(sys);
  } catch (e) {
    /* ignore */
  }
}

function renderDashboard(d) {
  const sel = d.sel;
  const label = d.range === "week" ? "本周使用" : d.range === "month" ? "本月使用" : "今日使用";
  $("rangeLabel").textContent = label;
  $("heroValue").textContent = fmtHero(d.total);
  $("heroUnit").textContent = "";
  $("heroSub").textContent =
    `在电脑前 ${d.active_text || "0 分钟"} · 后台 ${d.total_bg_text || "0 分钟"}`;

  const todayTotal = d.today_fg != null ? d.today_fg : d.total;
  $("statusLine").textContent =
    `${d.paused ? "采集已暂停" : "正在采集"} · 今日 ${fmtDur(todayTotal)} · 有效记录 ${d.advice ? d.advice.days : 0} 天`;

  renderBars(d);
  renderMetrics(d);
  renderApps(d);
  renderNotifSources(d);
  renderAdvice(d);

  $("appsHint").textContent = sel
    ? `仅显示 ${sel} 的数据 · 共 ${d.apps.length} 个`
    : `${d.apps.length} 个应用 · 前台时长按比例显示`;

  $("timelineHint").textContent = sel
    ? `已选中 ${sel}，再次点击该柱子取消`
    : "点击柱子查看该时段，再点一次取消";
}

function renderBars(d) {
  const bars = $("bars");
  const max = Math.max(1, ...d.buckets.map((b) => b.total));
  bars.innerHTML = "";
  d.buckets.forEach((b) => {
    const btn = document.createElement("button");
    btn.className = "bar";
    if (b.future) btn.classList.add("future");
    if (b.current) btn.classList.add("current");
    if (b.total <= 0 && !b.future) btn.classList.add("zero");
    if (d.sel === b.key) btn.classList.add("selected");
    btn.title = `${b.key} · 前台 ${fmtDur(b.fg)} · 后台 ${fmtDur(b.bg)} · 打开 ${b.opens} 次 · 通知 ${b.notif} 条`;
    const fill = document.createElement("div");
    fill.className = "fill";
    const h = b.total > 0 ? Math.max(3, Math.round((b.total / max) * 100)) : 3;
    fill.style.height = h + "%";
    const tick = document.createElement("span");
    tick.className = "tick";
    tick.textContent = d.range === "today" ? (Number(b.label) % 3 === 0 ? b.label : "") : b.label;
    btn.appendChild(fill);
    btn.appendChild(tick);
    btn.addEventListener("click", () => {
      state.sel = state.sel === b.key ? null : b.key;
      refresh();
    });
    bars.appendChild(btn);
  });
}

function renderMetrics(d) {
  const m = d.metrics || {};
  const windowText = d.sel
    ? "仅选中时段"
    : d.range === "week"
    ? "近 7 天"
    : d.range === "month"
    ? "近 30 天"
    : "今日";
  const notifText = d.sel
    ? `本时段通知 ${m.notif || 0} 条`
    : `${windowText}通知 ${m.notif || 0} 条`;
  const items = [
    { k: "在电脑前", v: fmtDur(m.active), s: "键鼠离开 5 分钟暂停计时" },
    { k: "前台时长", v: m.fg_text || "0 秒", s: windowText },
    { k: "后台时长", v: m.bg_text || "0 秒", s: "进程在跑但不在前台" },
    { k: "打开次数", v: String(m.opens || 0), s: notifText },
  ];
  $("metrics").innerHTML = items
    .map((i) => `<div class="metric"><div class="k">${i.k}</div><div class="v">${i.v}</div><div class="s">${i.s}</div></div>`)
    .join("");
}

function renderApps(d) {
  const list = $("appList");
  if (!d.apps.length) {
    list.innerHTML = `<div class="empty">这个时段还没有记录到使用数据。</div>`;
    return;
  }
  // Preserve the reading position across the periodic rebuild. The list itself
  // is not a scroll container; the page scrolls, so save both.
  const scrollTop = list.scrollTop;
  const winScroll = window.scrollY;
  list.innerHTML = "";
  d.apps.forEach((a) => {
    const row = document.createElement("button");
    row.className = "app-row";
    row.dataset.app = a.app;
    const icon = state.icons.get(a.app) || "";
    const bgOnly = !!a.background_only;
    const mainTime = bgOnly ? a.bg_text : a.fg_text;
    const subParts = [];
    if (!bgOnly && a.bg > 0.5) subParts.push(`后台 ${a.bg_text}`);
    subParts.push(`打开 ${a.opens}`);
    if (a.notif > 0) subParts.push(`通知 ${a.notif}`);
    row.innerHTML = `
      <div class="app-ico">${icon ? `<img src="${icon}" alt="">` : initials(a.name)}</div>
      <div class="app-mid">
        <div class="app-name">${escapeHtml(a.name)}<span class="cat">${escapeHtml(a.category)}</span>${bgOnly ? '<span class="cat bg">后台</span>' : ""}</div>
        <div class="app-bar"><i style="width:${Math.max(2, a.pct)}%"></i></div>
      </div>
      <div class="app-right">
        <div class="app-time">${mainTime}</div>
        <div class="app-sub">${subParts.join(" · ")}</div>
      </div>`;
    row.title = `前台 ${a.fg_text} · 后台 ${a.bg_text}`;
    row.addEventListener("click", () => toggleApp(a.app));
    list.appendChild(row);
    if (state.expanded === a.app) {
      const det = document.createElement("div");
      det.className = "app-detail";
      const cap =
        state.range === "week" ? "近 7 天" : state.range === "month" ? "近 30 天" : "今日分时";
      det.innerHTML = `<div class="detail-cap">${cap}</div><canvas data-app="${escapeHtml(a.app)}"></canvas>`;
      list.appendChild(det);
      requestAnimationFrame(() => drawDetail(det.querySelector("canvas")));
    }
  });
  list.scrollTop = scrollTop;
  window.scrollTo(0, winScroll);
}

async function renderIcons(apps) {
  if (!invoke) return;
  if (!state.iconTries) state.iconTries = new Map();
  const missing = apps
    .map((a) => a.app)
    .filter((k) => !state.icons.has(k) && (state.iconTries.get(k) || 0) < 4);
  if (!missing.length) return;
  await Promise.all(
    missing.map(async (app) => {
      try {
        const data = await invoke("icon", { app });
        if (data) {
          state.icons.set(app, data);
        } else {
          state.iconTries.set(app, (state.iconTries.get(app) || 0) + 1);
        }
      } catch (e) {
        state.iconTries.set(app, (state.iconTries.get(app) || 0) + 1);
      }
    })
  );
  // Update only the icon cells; rebuilding the whole list here would reset
  // scroll and collapse/recreate canvases every time an icon arrives.
  document.querySelectorAll("#appList .app-row").forEach((row) => {
    const app = row.dataset.app;
    const icon = app && state.icons.get(app);
    if (!icon) return;
    const cell = row.querySelector(".app-ico");
    if (cell && !cell.querySelector("img")) {
      const img = document.createElement("img");
      img.src = icon;
      img.alt = "";
      cell.textContent = "";
      cell.appendChild(img);
    }
  });
}

function toggleApp(app) {
  if (state.expanded === app) {
    state.expanded = null;
    state.detail = null;
  } else {
    state.expanded = app;
    state.detail = null;
  }
  if (state.data) renderApps(state.data);
  if (state.expanded) loadDetail(app);
}

async function loadDetail(app) {
  if (!invoke || !state.expanded) return;
  try {
    state.detail = await invoke("app_detail", { app, range: state.range });
    const canvas = document.querySelector(`.app-detail canvas[data-app="${CSS.escape(app)}"]`);
    if (canvas) drawDetail(canvas);
  } catch (e) {
    /* ignore */
  }
}

function drawDetail(canvas) {
  if (!canvas || !state.detail) return;
  const points = state.detail.points || [];
  const dpr = window.devicePixelRatio || 1;
  const w = canvas.clientWidth || 400;
  const h = 64;
  canvas.width = Math.round(w * dpr);
  canvas.height = Math.round(h * dpr);
  const ctx = canvas.getContext("2d");
  ctx.scale(dpr, dpr);
  ctx.clearRect(0, 0, w, h);
  const css = getComputedStyle(document.documentElement);
  const ink = css.getPropertyValue("--ink-3").trim() || "#9a9aa0";
  const line = css.getPropertyValue("--bg-2").trim() || "#ececf1";
  const max = Math.max(1, ...points.map((p) => p.value));
  const baseY = h - 12;
  ctx.fillStyle = line;
  ctx.fillRect(0, baseY + 1, w, 1);
  if (!points.some((p) => p.value > 0)) {
    ctx.fillStyle = ink;
    ctx.font = "11px sans-serif";
    ctx.textAlign = "center";
    ctx.fillText("该时段无记录", w / 2, h / 2);
    return;
  }
  const gap = points.length > 14 ? 2 : 4;
  const slot = (w - gap * (points.length - 1)) / points.length;
  const barW = Math.max(2, slot);
  points.forEach((p, i) => {
    if (p.value <= 0) return;
    const bh = Math.max(2, (p.value / max) * (baseY - 6));
    const x = i * (barW + gap);
    const grad = ctx.createLinearGradient(0, baseY - bh, 0, baseY);
    grad.addColorStop(0, "#6d6af7");
    grad.addColorStop(1, "rgba(88,86,214,0.35)");
    ctx.fillStyle = grad;
    const r = Math.min(3, barW / 2, bh);
    ctx.beginPath();
    ctx.roundRect(x, baseY - bh, barW, bh, [r, r, 0, 0]);
    ctx.fill();
    if (points.length <= 24) {
      ctx.fillStyle = ink;
      ctx.font = "9px sans-serif";
      ctx.textAlign = "center";
      ctx.fillText(p.label, x + barW / 2, h - 1);
    }
  });
}

function renderNotifSources(d) {
  const box = $("notifSources");
  const total = d.total_notif || 0;
  $("notifHint").textContent = total ? `${total} 条` : "本时段无通知";
  if (!d.notif_sources.length) {
    box.innerHTML = `<div class="empty">这段时间没有收到通知。</div>`;
    return;
  }
  box.innerHTML = d.notif_sources
    .map((s) => {
      const title = (s.titles && s.titles[0]) || "";
      return `<div class="src-row">
        <div class="src-top"><b>${escapeHtml(s.name)}</b><span>${s.count} 条</span></div>
        ${title ? `<div class="src-title">${escapeHtml(title)}</div>` : ""}
      </div>`;
    })
    .join("");
}

function renderAdvice(d) {
  const adv = d.advice || {};
  $("adviceHint").textContent = adv.locked ? "数据不足" : adv.message || "";
  if (adv.locked) {
    $("advice").innerHTML = `<div class="locked">${escapeHtml(adv.message || "")}<br>满 3 天后会根据真实记录给出针对性建议。</div>`;
    return;
  }
  $("advice").innerHTML = (adv.items || [])
    .map(
      (i) => `<div class="advice-item">
        <div class="t"><span class="dot ${i.level}"></span>${escapeHtml(i.title)}</div>
        <div class="d">${escapeHtml(i.text)}</div>
      </div>`
    )
    .join("");
}

function arc(el, pct, color) {
  const r = 42;
  const c = 2 * Math.PI * r;
  const v = Math.max(0, Math.min(100, pct || 0));
  el.setAttribute("stroke-dasharray", `${(c * v) / 100} ${c}`);
  el.setAttribute("stroke", color);
}

function renderSystem(s) {
  if (!s) return;
  const cpu = Math.round(s.cpu5 || 0);
  const mem = Math.round(s.mem5 || 0);
  const cpuColor = cpu >= 90 ? "var(--red)" : cpu >= 80 ? "var(--amber)" : "var(--indigo)";
  const memColor = mem >= 90 ? "var(--red)" : mem >= 80 ? "var(--amber)" : "var(--teal)";
  arc($("cpuArc"), cpu, cpuColor);
  arc($("memArc"), mem, memColor);
  $("cpuNum").textContent = s.available ? cpu + "%" : "—";
  $("memNum").textContent = s.available ? mem + "%" : "—";
  $("cpuSub").textContent = `${s.cores || 1} 核`;
  $("memSub").textContent = s.mem_total ? `${gb(s.mem_used)} / ${gb(s.mem_total)} GB` : "";
  $("sysHint").textContent = s.available ? "实时 · 2 秒刷新" : "采集未运行";
  $("sysLeft").textContent = s.available
    ? `本工具 ${Number(s.self_cpu).toFixed(1)}% CPU · ${Math.round(s.self_mem / 1024 / 1024)} MB`
    : "等待采样";
  $("sysRight").textContent = s.available ? "最近 60 秒" : "";
  drawSpark(s);
}

function drawSpark(s) {
  const canvas = $("spark");
  const dpr = window.devicePixelRatio || 1;
  const w = canvas.clientWidth || 320;
  const h = 62;
  canvas.width = Math.round(w * dpr);
  canvas.height = Math.round(h * dpr);
  const ctx = canvas.getContext("2d");
  ctx.scale(dpr, dpr);
  ctx.clearRect(0, 0, w, h);
  const cpus = s.cpu_series || [];
  const mems = s.mem_series || [];
  if (!cpus.length) return;
  const draw = (arr, color) => {
    ctx.beginPath();
    arr.forEach((v, i) => {
      const x = (i / Math.max(1, arr.length - 1)) * w;
      const y = h - 4 - (Math.max(0, Math.min(100, v)) / 100) * (h - 8);
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    });
    ctx.strokeStyle = color;
    ctx.lineWidth = 1.6;
    ctx.stroke();
  };
  draw(mems, "rgba(50,173,230,0.55)");
  draw(cpus, "#6d6af7");
}

function escapeHtml(s) {
  return String(s == null ? "" : s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
}

async function loadSettings() {
  if (!invoke) return;
  try {
    state.settings = await invoke("get_settings");
    const s = state.settings;
    $("pauseBtn").textContent = s.paused ? "恢复采集" : "暂停采集";
    $("pauseBtn").classList.toggle("on", s.paused);
    $("autostartBtn").textContent = s.autostart ? "开机自启：开" : "开机自启：关";
    $("autostartBtn").classList.toggle("on", s.autostart);
  } catch (e) {
    /* ignore */
  }
}

document.addEventListener("DOMContentLoaded", () => {
  document.querySelectorAll("#rangeSeg button").forEach((btn) => {
    btn.addEventListener("click", () => {
      state.range = btn.dataset.range;
      state.sel = null;
      document.querySelectorAll("#rangeSeg button").forEach((b) => b.classList.toggle("active", b === btn));
      refresh();
    });
  });

  $("pauseBtn").addEventListener("click", async () => {
    if (!invoke) return;
    const next = !(state.settings && state.settings.paused);
    try {
      await invoke("set_paused", { paused: next });
      await loadSettings();
      toast(next ? "已暂停采集，休息时间不会计入" : "已恢复采集");
      refresh();
    } catch (e) {
      toast("操作失败：" + String(e).slice(0, 60));
    }
  });

  $("autostartBtn").addEventListener("click", async () => {
    if (!invoke) return;
    const next = !(state.settings && state.settings.autostart);
    try {
      await invoke("set_autostart", { enabled: next });
      await loadSettings();
      toast(next ? "已开启开机自启（仅写入一个启动项）" : "已关闭开机自启");
    } catch (e) {
      toast("操作失败：" + String(e).slice(0, 60));
    }
  });

  $("dataBtn").addEventListener("click", async () => {
    if (!invoke) return;
    try {
      await invoke("open_data_dir");
    } catch (e) {
      toast("无法打开目录");
    }
  });

  $("quitBtn").addEventListener("click", async () => {
    if (!invoke) return;
    try {
      await invoke("quit_app");
    } catch (e) {
      /* ignore */
    }
  });

  let mainTimer = null;
  let sysTimer = null;
  let settingsTimer = null;

  const stopPolling = () => {
    clearInterval(mainTimer);
    clearInterval(sysTimer);
    clearInterval(settingsTimer);
    mainTimer = sysTimer = settingsTimer = null;
  };
  const startPolling = () => {
    stopPolling();
    mainTimer = setInterval(refresh, 5000);
    sysTimer = setInterval(refreshSystem, 2000);
    settingsTimer = setInterval(loadSettings, 30000);
  };
  const refreshNow = () => {
    loadSettings();
    refresh();
    refreshSystem();
  };

  if (!document.hidden) {
    refreshNow();
    startPolling();
  }

  document.addEventListener("visibilitychange", () => {
    if (document.hidden) {
      stopPolling();
    } else {
      refreshNow();
      startPolling();
    }
  });
});
