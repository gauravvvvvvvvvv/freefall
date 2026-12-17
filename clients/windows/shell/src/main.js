// Freefall Windows shell frontend, Live-first: the primary surface is an
// always-on realtime voice+screen session (talk, it acts mid-sentence,
// barge in to interrupt), like the macOS app. Task mode (typed /
// push-to-talk batch tasks) is the secondary tab. One UI for the Tauri
// popover and the browser remote console. Wired to muse_agent.py where endpoints exist:
//   GET  /muse/status  POST /muse/task  POST /muse/stop
//   GET  /muse/next    POST /muse/reply
// Zero manual setup: in the Tauri shell, first run auto-writes config,
// starts brain+agent sidecars and surfaces pairing as an in-app pill
// (see packaging/ZERO-SETUP.md). Browser console keeps graceful offline
// state. API keys are never persisted here.
const $ = (id) => document.getElementById(id);
const LS_SETTINGS = "freefall.settings.v1";
const LS_HISTORY = "freefall.history.v1";
const LS_ONBOARDED = "freefall.onboarded.v1";

const DEFAULTS = {
  mode: "dry-run", scope: "whole", privateApp: "",
  driveConsent: false, driveAllowed: false,
  provider: "muse", model: "", baseUrl: "http://127.0.0.1:11434/v1",
  decider: "local", ptt: "Ctrl+Space", spoken: false,
  liveProvider: "gemini-live", liveModel: "gemini-live-1", liveSpeak: true,
  stt: "local", sttLang: "", pointer: "normal",
  confirm: { send: true, delete: true, pay: true, credentials: true },
  excludeApps: "", appNotes: true, autostart: false, autoupdate: true,
  agentUrl: new URLSearchParams(location.search).get("agent") ||
    "http://127.0.0.1:8795",
};
let settings = load(LS_SETTINGS, DEFAULTS);
let history = load(LS_HISTORY, []);
let agentOnline = false;
const tauriInvoke = window.__TAURI__?.core?.invoke || null;
async function shell(cmd, args = {}) {
  if (!tauriInvoke) return null;
  try { return await tauriInvoke(cmd, args); }
  catch (e) { logLine("shell " + cmd + " failed: " + e); return null; }
}
// First run / every launch self-heal: config + sidecars, no terminal.
async function autoSetup() {
  const r = await shell("setup_first_run", {
    provider: settings.provider === "muse" ? "openai-compatible" : settings.provider,
    model: settings.provider === "muse" ? "muse" : settings.model,
    baseUrl: settings.provider === "muse"
      ? "http://127.0.0.1:8795/v1" : settings.baseUrl });
  if (r) logLine("auto-setup: " + r);
  pairingPollLoop();
}
// Pairing approval pill: replaces terminal y/N forever.
let pairingPolling = false;
async function pairingPollLoop() {
  if (pairingPolling) return; pairingPolling = true;
  while (true) {
    try {
      const raw = tauriInvoke ? await shell("pairing_pending")
        : JSON.stringify(await api("/muse/pairing-pending", null, 3500));
      const req = raw ? JSON.parse(raw) : null;
      if (req?.id) await new Promise((resolve) => {
        showConfirm(`Pairing request from ${req.label || "console"}: ` +
          `scopes ${(req.scopes || []).join(", ")}` +
          (req.fingerprint ? `, key ${req.fingerprint}` : ""),
          async (ok) => {
            await shell("pairing_decide", { id: req.id, approve: ok,
              scopes: (req.scopes || []).join(",") });
            resolve();
          });
      });
    } catch { /* agent offline or endpoint not landed yet */ }
    await new Promise((r) => setTimeout(r, 4000));
  }
}
let plannerId = null;
let pollingPlanner = false;

function load(key, fallback) {
  try { return { ...structuredClone(fallback),
    ...JSON.parse(localStorage.getItem(key) || "{}") }; }
  catch { return structuredClone(fallback); }
}
function saveSettings() {
  localStorage.setItem(LS_SETTINGS, JSON.stringify(settings));
  const el = $("settings-saved");
  if (el) el.textContent = "saved " + new Date().toLocaleTimeString();
  renderEgress();
}
function saveHistory() {
  localStorage.setItem(LS_HISTORY, JSON.stringify(history.slice(0, 100)));
}
function toast(msg) {
  const t = $("toast"); t.textContent = msg; t.classList.remove("hidden");
  setTimeout(() => t.classList.add("hidden"), 3200);
}
function logLine(msg) {
  const el = $("task-log");
  el.textContent += `[${new Date().toLocaleTimeString()}] ${msg}\n`;
  el.scrollTop = el.scrollHeight;
}

// ---- agent API -------------------------------------------------------
async function api(path, data, timeoutMs = 8000) {
  const ctl = new AbortController();
  const timer = setTimeout(() => ctl.abort(), timeoutMs);
  try {
    const res = await fetch(settings.agentUrl.replace(/\/$/, "") + path, {
      method: data ? "POST" : "GET",
      headers: data ? { "Content-Type": "application/json" } : {},
      body: data ? JSON.stringify(data) : undefined,
      signal: ctl.signal,
    });
    const body = await res.json().catch(() => ({}));
    if (!res.ok) throw Object.assign(new Error(body.error || res.status), { body });
    return body;
  } finally { clearTimeout(timer); }
}

async function refreshStatus() {
  try {
    const s = await api("/muse/status", null, 3500);
    agentOnline = true;
    $("agent-status").textContent =
      `agent online · allowed: ${(s.allowed || []).join(", ")}` +
      (s.task_running ? " · task running" : "");
    $("remote-status").textContent = "connected to agent";
    if (Array.isArray(s.log) && s.log.length)
      $("task-log").dataset.agentLog = s.log.join("\n");
  } catch {
    agentOnline = false;
    $("agent-status").textContent = "agent offline";
    $("remote-status").textContent = "not connected";
  }
  $("offline-banner").classList.toggle("hidden", agentOnline);
  return agentOnline;
}

// ---- companion -------------------------------------------------------
const COMPANION_STATES = ["idle", "listening", "thinking", "acting",
  "speaking", "working", "paused", "error", "done"];
function setCompanion(state) {
  for (const id of ["companion", "companion-mini", "live-companion"]) {
    const el = $(id);
    if (el) el.className = "companion " + state;
  }
  $("companion-label").textContent =
    state[0].toUpperCase() + state.slice(1);
}
function buildCompanionStates() {
  const wrap = $("companion-states");
  for (const s of COMPANION_STATES) {
    const b = document.createElement("button");
    b.textContent = s; b.onclick = () => setCompanion(s);
    wrap.appendChild(b);
  }
}
function drawInk(kind) {
  const svg = $("overlay-ink");
  const W = svg.clientWidth || 600, H = svg.clientHeight || 230;
  svg.setAttribute("viewBox", `0 0 ${W} ${H}`);
  const ink = "#ffb454";
  if (kind === "clear") { svg.innerHTML = ""; return; }
  if (kind === "point")
    svg.innerHTML = `<circle cx="${W * .38}" cy="${H * .42}" r="7" fill="${ink}"/>
      <text x="${W * .38 + 14}" y="${H * .42 + 4}" fill="${ink}">Search</text>`;
  if (kind === "circle")
    svg.innerHTML = `<ellipse cx="${W * .38}" cy="${H * .42}" rx="62" ry="26"
      fill="none" stroke="${ink}" stroke-width="3"/>`;
  if (kind === "arrow")
    svg.innerHTML = `<line x1="${W * .75}" y1="${H * .8}" x2="${W * .42}" y2="${H * .46}"
      stroke="${ink}" stroke-width="3" marker-end="url(#ah)"/>
      <defs><marker id="ah" markerWidth="8" markerHeight="8" refX="6" refY="3" orient="auto">
      <path d="M0,0 L7,3 L0,6" fill="${ink}"/></marker></defs>`;
  if (kind === "highlight")
    svg.innerHTML = `<rect x="${W * .24}" y="${H * .3}" width="${W * .3}" height="${H * .24}"
      fill="rgba(255,180,84,.22)" stroke="${ink}" stroke-width="2"/>`;
  setCompanion("working");
}

// ---- modes, scope, tasks --------------------------------------------
const MODE_HELP = {
  "dry-run": "Plans every step and shows where it would act. Clicks nothing.",
  background: "Acts inside the private app only. Your pointer never moves; keep working elsewhere.",
  drive: "Uses your real mouse and keyboard. You move to take over.",
  guide: "Explains, points and draws. Never clicks or types.",
};
function currentScope() {
  return document.querySelector('input[name="scope"]:checked')?.value || "whole";
}
function renderMode() {
  document.querySelectorAll("#mode-picker button").forEach((b) => {
    b.classList.toggle("active", b.dataset.mode === settings.mode);
    b.disabled = b.dataset.mode === "drive" && !settings.driveAllowed;
    b.title = b.disabled ? "Enable Drive in Settings > Safety first" : "";
  });
  $("mode-help").textContent = MODE_HELP[settings.mode];
  $("drive-consent-row").classList.toggle("hidden", settings.mode !== "drive");
  $("drive-consent").checked = !!settings.driveConsent;
  $("scope-badge").textContent = settings.mode +
    (currentScope() === "private" ? " · private" : "");
  $("private-row").classList.toggle("hidden",
    currentScope() !== "private" && settings.mode !== "background");
}
function addHistory(entry) {
  history.unshift({ ts: Date.now(), ...entry });
  saveHistory(); renderHistory();
}
function renderHistory() {
  const list = $("history-list"); list.innerHTML = "";
  $("history-empty").classList.toggle("hidden", history.length > 0);
  for (const h of history) {
    const li = document.createElement("li");
    li.innerHTML = `<div></div><div class="hist-meta"></div>`;
    li.children[0].textContent = h.text;
    li.children[1].textContent =
      `${new Date(h.ts).toLocaleString()} · ${h.mode}` +
      (h.private ? ` · private ${h.private}` : "") + ` · ${h.status}`;
    const rerun = document.createElement("button");
    rerun.textContent = "Run again"; rerun.className = "ghost";
    rerun.onclick = () => sendTask(h.text, h.mode, h.private);
    li.appendChild(rerun);
    list.appendChild(li);
  }
}
async function sendTask(text, mode, privateApp) {
  text = (text || "").trim();
  if (!text) { toast("Type a task first"); return; }
  if (mode === "drive" && !settings.driveConsent) {
    toast("Drive needs the consent toggle first"); setCompanion("paused");
    return;
  }
  if (mode === "background" && !privateApp) {
    toast("Background mode needs a private app name"); return;
  }
  setCompanion("thinking");
  logLine(`task (${mode}${privateApp ? ", private " + privateApp : ""}): ${text}`);
  try {
    const r = await api("/muse/task",
      { text, mode, private: privateApp || undefined });
    agentOnline = true;
    logLine("agent accepted: " + JSON.stringify(r));
    addHistory({ text, mode, private: privateApp || "", status: "running" });
    setCompanion("working");
    pollTaskLog();
  } catch (e) {
    const why = e.body?.error || e.message;
    logLine("task not started: " + why);
    addHistory({ text, mode, private: privateApp || "",
      status: agentOnline ? "denied: " + why : "offline" });
    setCompanion("error");
    refreshStatus();
  }
}
let logPoll = null;
function pollTaskLog() {
  clearInterval(logPoll);
  let seen = 0;
  logPoll = setInterval(async () => {
    try {
      const s = await api("/muse/status", null, 3500);
      const lines = s.log || [];
      for (; seen < lines.length; seen++) logLine(lines[seen]);
      if (!s.task_running) {
        clearInterval(logPoll);
        if (history[0]?.status === "running") {
          history[0].status = "finished"; saveHistory(); renderHistory();
        }
        setCompanion("done");
        logLine("task finished");
      }
    } catch { clearInterval(logPoll); refreshStatus(); }
  }, 1500);
}
async function stopAll() {
  if (live.on) liveEnd("global stop");
  setCompanion("paused");
  try { await api("/muse/stop", {}); logLine("stop sent"); toast("Stopped"); }
  catch { logLine("stop failed: agent offline. Esc twice on the laptop stops it."); }
}

// ---- remote console + planner inbox ----------------------------------
async function plannerPollLoop() {
  while (pollingPlanner) {
    try {
      const m = await api("/muse/next", null, 30000);
      if (m.type === "planner_request") showPlannerRequest(m);
    } catch {
      $("remote-status").textContent = "planner inbox: agent unreachable, retrying";
      await new Promise((r) => setTimeout(r, 3000));
    }
  }
}
function showPlannerRequest(m) {
  plannerId = m.id;
  $("planner-empty").classList.add("hidden");
  $("planner-live").classList.remove("hidden");
  $("planner-text").textContent = m.text || "(no text)";
  $("planner-system").textContent = m.system || "";
  if (m.image) {
    $("live-screen").src = m.image;
    $("screen-caption").textContent =
      "Frame from planner request " + m.id + ", " +
      new Date().toLocaleTimeString();
  }
  setCompanion("thinking");
  toast("Planner request waiting");
}
async function submitPlan() {
  if (!plannerId) { toast("No planner request waiting"); return; }
  const lines = $("planner-reply").value.trim();
  if (!lines) { toast("Write at least one command line"); return; }
  try {
    await api("/muse/reply", { id: plannerId, lines });
    logLine("plan sent for " + plannerId);
    plannerId = null;
    $("planner-live").classList.add("hidden");
    $("planner-empty").classList.remove("hidden");
    $("planner-reply").value = "";
    setCompanion("working");
  } catch (e) { toast("Reply failed: " + (e.body?.error || e.message)); }
}

// ---- provider-agnostic model fetching --------------------------------
// The key is read from the password field at click time, sent only to the
// selected provider, and never persisted. In the Tauri shell this fetch
// goes through the brain (no browser CORS limits); here some providers
// may refuse browser calls, which is reported plainly.
const PROVIDERS = {
  muse: { label: "Muse planner", key: false,
    note: "No key. Muse plans from the console/chat; frames go to Muse only." },
  demo: { label: "Demo", key: false,
    note: "Scripted offline model. Dry-run only, nothing leaves the laptop." },
  chatgpt: { label: "ChatGPT plan", key: false, login: true,
    note: "Official Codex browser login in the shell; uses your ChatGPT plan." },
  openai: { label: "OpenAI", key: true,
    url: () => "https://api.openai.com/v1/models",
    headers: (k) => ({ Authorization: "Bearer " + k }) },
  anthropic: { label: "Anthropic", key: true,
    url: () => "https://api.anthropic.com/v1/models?limit=100",
    headers: (k) => ({ "x-api-key": k, "anthropic-version": "2023-06-01",
      "anthropic-dangerous-direct-browser-access": "true" }) },
  gemini: { label: "Google Gemini", key: true,
    url: (k) => "https://generativelanguage.googleapis.com/v1beta/models?pageSize=200&key=" +
      encodeURIComponent(k),
    headers: () => ({}) },
  deepseek: { label: "DeepSeek", key: true,
    url: () => "https://api.deepseek.com/models",
    headers: (k) => ({ Authorization: "Bearer " + k }) },
  openrouter: { label: "OpenRouter", key: true,
    url: () => "https://openrouter.ai/api/v1/models",
    headers: (k) => k ? { Authorization: "Bearer " + k } : {} },
  custom: { label: "Custom OpenAI-compatible", key: true, base: true,
    url: (k, base) => base.replace(/\/$/, "") + "/models",
    headers: (k) => k ? { Authorization: "Bearer " + k } : {} },
  local: { label: "Local", key: false, base: true,
    url: (k, base) => base.replace(/\/$/, "") + "/models",
    headers: () => ({}) },
};
let fetchedModels = [];
function modelBadges(m) {
  const id = (m.id || "").toLowerCase();
  const badges = [];
  const arch = m.architecture || {};
  const inputs = arch.input_modalities || arch.modality || "";
  if (String(inputs).includes("image") ||
      /vision|vl\b|-vl|llava|pixtral|gpt-4o|gpt-5|claude|gemini|qwen.*vl|internvl|moondream/.test(id))
    badges.push("vision");
  if (m.supported_parameters?.includes?.("tools") ||
      /gpt|claude|gemini|qwen|llama|deepseek|mistral/.test(id))
    badges.push("tools");
  const ctx = m.context_length || m.contextLength || m.inputTokenLimit;
  if (ctx) badges.push(Math.round(ctx / 1000) + "k ctx");
  return badges;
}
function renderModelList(filter = "") {
  const list = $("model-list"); if (!list) return;
  list.innerHTML = "";
  const shown = fetchedModels.filter((m) =>
    m.id.toLowerCase().includes(filter.toLowerCase())).slice(0, 80);
  for (const m of shown) {
    const li = document.createElement("li");
    const b = document.createElement("button");
    b.textContent = m.id; b.className = "ghost";
    b.onclick = () => { settings.model = m.id; $("set-model").value = m.id;
      saveSettings(); toast("Model: " + m.id); };
    li.appendChild(b);
    for (const badge of modelBadges(m)) {
      const s = document.createElement("span");
      s.className = "badge"; s.textContent = badge; li.appendChild(s);
    }
    if (settings.model === m.id) li.classList.add("selected");
    list.appendChild(li);
  }
  if (fetchedModels.length && !shown.length)
    list.innerHTML = "<li class='muted'>No models match that search.</li>";
}
async function fetchModels(provider, key, baseUrl, statusEl) {
  const p = PROVIDERS[provider];
  if (!p) throw new Error("unknown provider");
  if (!p.url) { statusEl.textContent = p.note; return []; }
  if (p.key && provider !== "openrouter" && provider !== "custom" && !key)
    throw new Error("paste an API key first (it is not saved here)");
  statusEl.textContent = "fetching from " + p.label + "...";
  const res = await fetch(p.url(key, baseUrl || settings.baseUrl),
    { headers: p.headers(key) });
  if (!res.ok) throw new Error(p.label + " returned " + res.status);
  const body = await res.json();
  const raw = body.data || body.models || [];
  fetchedModels = raw.map((m) => ({
    ...m, id: (m.id || m.name || "").replace(/^models\//, ""),
  })).filter((m) => m.id).sort((a, b) => a.id.localeCompare(b.id));
  statusEl.textContent = fetchedModels.length + " models from " + p.label;
  return fetchedModels;
}
function renderProviderUI() {
  const p = PROVIDERS[settings.provider] || PROVIDERS.muse;
  $("login-row").classList.toggle("hidden", !p.login);
  $("set-api-key").disabled = !p.key;
  $("set-api-key").placeholder = p.key
    ? "stored in Windows Credential Manager, never here"
    : "no key needed for " + p.label;
  $("fetch-models").disabled = !p.url;
  if (!p.url) $("fetch-status").textContent = p.note;
  renderEgress();
}
function renderEgress() {
  const p = PROVIDERS[settings.provider] || PROVIDERS.muse;
  const el = $("egress-note"); if (!el) return;
  el.textContent = settings.provider === "muse"
    ? "Screen frames and task text go to Muse as planner. No model key, no other hosted service."
    : settings.provider === "demo" || settings.provider === "local"
    ? "Nothing leaves this computer with the " + p.label + " planner."
    : "While a task runs, screen frames, your task text and the target app's text go to " +
      p.label + (settings.model ? " (" + settings.model + ")" : "") +
      ". Password values never leave. The safety check is " +
      (settings.decider === "local" ? "the offline local checker."
        : "a hosted decision model you named.");
}

// ---- settings ---------------------------------------------------------
function bindSettings() {
  const map = [
    ["set-provider", "provider"], ["set-model", "model"],
    ["set-base-url", "baseUrl"], ["set-decider", "decider"],
    ["set-stt", "stt"], ["set-stt-lang", "sttLang"],
    ["set-pointer", "pointer"], ["set-exclude", "excludeApps"],
    ["set-agent-url", "agentUrl"],
  ];
  for (const [id, key] of map) {
    const el = $(id); el.value = settings[key] ?? "";
    el.addEventListener("change", () => {
      settings[key] = el.value; saveSettings();
      if (key === "provider") { renderProviderUI(); fetchedModels = []; renderModelList(); }
      if (key === "agentUrl") { $("remote-agent-url").value = el.value; refreshStatus(); }
    });
  }
  const checks = [
    ["set-live-speak", "liveSpeak"], ["set-spoken", "spoken"], ["set-drive-allowed", "driveAllowed"],
    ["set-app-notes", "appNotes"], ["set-autostart", "autostart"],
    ["set-autoupdate", "autoupdate"],
  ];
  for (const [id, key] of checks) {
    const el = $(id); el.checked = !!settings[key];
    el.addEventListener("change", () => {
      settings[key] = el.checked; saveSettings(); renderMode();
    });
  }
  for (const k of ["send", "delete", "pay", "credentials"]) {
    const el = $("confirm-" + k);
    el.checked = settings.confirm[k] !== false;
    el.addEventListener("change", () => {
      settings.confirm[k] = el.checked; saveSettings();
    });
  }
  document.querySelectorAll('input[name="set-scope"]').forEach((r) => {
    r.checked = r.value === settings.scope;
    r.addEventListener("change", () => {
      settings.scope = r.value;
      document.querySelector(`input[name="scope"][value="${r.value}"]`).checked = true;
      saveSettings(); renderMode();
    });
  });
  $("set-ptt").value = settings.ptt;
  $("ptt-hint").textContent = "or hold " + settings.ptt;
  $("record-ptt").onclick = () => {
    $("set-ptt").value = "press keys...";
    const onKey = (e) => {
      e.preventDefault();
      const parts = [];
      if (e.ctrlKey) parts.push("Ctrl");
      if (e.altKey) parts.push("Alt");
      if (e.shiftKey) parts.push("Shift");
      if (e.metaKey) parts.push("Win");
      if (!["Control", "Alt", "Shift", "Meta"].includes(e.key))
        parts.push(e.key === " " ? "Space" : e.key);
      if (parts.length && !["Ctrl", "Alt", "Shift", "Win"].includes(parts.at(-1))) {
        settings.ptt = parts.join("+");
        $("set-ptt").value = settings.ptt;
        $("ptt-hint").textContent = "or hold " + settings.ptt;
        saveSettings();
        removeEventListener("keydown", onKey, true);
      }
    };
    addEventListener("keydown", onKey, true);
  };
  $("fetch-models").onclick = async () => {
    try {
      await fetchModels(settings.provider, $("set-api-key").value.trim(),
        $("set-base-url").value.trim(), $("fetch-status"));
      renderModelList($("model-search").value);
    } catch (e) {
      $("fetch-status").textContent = "fetch failed: " + e.message +
        " (browser CORS can block this; the shell fetches via the brain)";
    }
  };
  $("model-search").addEventListener("input", (e) => renderModelList(e.target.value));
  $("login-chatgpt").onclick = () =>
    toast("Shell stub: starts the official Codex browser login (codex login). No key is pasted here.");
  $("rerun-onboarding").onclick = () => startOnboarding(true);
  $("preview-confirm").onclick = () =>
    showConfirm("Press Search in the target app?");
  renderProviderUI();
}

// ---- confirmation pill (UI wired; agent endpoint is stub) ------------
let confirmTimer = null;
function showConfirm(text, onAnswer) {
  const pill = $("confirm-pill");
  $("confirm-text").textContent = text;
  pill.classList.remove("hidden");
  setCompanion("paused");
  let left = 30;
  $("confirm-count").textContent = left + "s";
  clearInterval(confirmTimer);
  const finish = (ok) => {
    clearInterval(confirmTimer);
    pill.classList.add("hidden");
    logLine("confirmation " + (ok ? "approved" : "denied/timed out") + ": " + text);
    setCompanion(ok ? "working" : "idle");
    onAnswer?.(ok);
  };
  confirmTimer = setInterval(() => {
    $("confirm-count").textContent = --left + "s";
    if (left <= 0) finish(false); // no answer means no
  }, 1000);
  $("confirm-cancel").onclick = () => finish(false);
  $("confirm-now").onclick = () => finish(true);
}

// ---- doctor ------------------------------------------------------------
async function runDoctor() {
  const rows = [];
  const online = await refreshStatus();
  rows.push([online, "Laptop agent reachable at " + settings.agentUrl,
    online ? "" : "start muse_agent.py on the laptop"]);
  let allowed = [];
  if (online) {
    try { allowed = (await api("/muse/status", null, 3500)).allowed || []; }
    catch { /* already reported */ }
  }
  rows.push([allowed.includes(settings.mode),
    `Mode "${settings.mode}" allowed by agent scope`,
    allowed.length ? "allowed: " + allowed.join(", ") : "unknown while offline"]);
  const p = PROVIDERS[settings.provider];
  rows.push([settings.provider === "muse" || settings.provider === "demo" ||
      settings.provider === "chatgpt" || !!settings.model,
    "Planner: " + p.label + (settings.model ? " · " + settings.model : ""),
    settings.model ? "" : "fetch and pick a model, or use Muse planner"]);
  rows.push([settings.mode !== "drive" || settings.driveConsent,
    "Drive consent", settings.mode === "drive" && !settings.driveConsent
      ? "toggle consent in the Ask tab" : ""]);
  rows.push([settings.mode !== "background" || !!settings.privateApp,
    "Private app for Background mode", settings.privateApp || "not set"]);
  const mic = await navigator.permissions?.query({ name: "microphone" })
    .then((r) => r.state).catch(() => "unknown");
  rows.push([mic === "granted", "Microphone permission: " + mic,
    mic === "granted" ? "" : "needed for Live; shell uses WASAPI"]);
  rows.push([!!(window.SpeechRecognition || window.webkitSpeechRecognition),
    "Browser speech recognition (prototype PTT)",
    "shell uses local Whisper/Parakeet or cloud STT"]);
  rows.push([true, "Settings storage: localStorage prototype",
    "shell: config file + Credential Manager for keys"]);
  const list = $("doctor-list"); list.innerHTML = "";
  let problems = 0;
  for (const [ok, label, hint] of rows) {
    if (!ok) problems++;
    const li = document.createElement("li");
    li.innerHTML = `<span class="${ok ? "status-ok" : "status-bad"}">
      ${ok ? "ok" : "fix"}</span> <span></span>
      <div class="hist-meta"></div>`;
    li.children[1].textContent = label;
    li.children[2].textContent = hint || "";
    list.appendChild(li);
  }
  $("doctor-summary").textContent = problems
    ? problems + " problem(s) to fix before a real task."
    : "Ready. Dry-run first, then act.";
  renderEgress();
}

// ---- push to talk (browser prototype) ----------------------------------
function bindPTT() {
  const btn = $("ptt");
  const SR = window.SpeechRecognition || window.webkitSpeechRecognition;
  let rec = null;
  const start = () => {
    setCompanion("listening"); btn.classList.add("recording");
    if (!SR) { toast("No browser speech here; shell captures mic via WASAPI"); return; }
    rec = new SR();
    rec.interimResults = true;
    if (settings.sttLang) rec.lang = settings.sttLang;
    rec.onresult = (e) => {
      $("ask").value = [...e.results].map((r) => r[0].transcript).join("");
    };
    rec.onend = () => { btn.classList.remove("recording"); setCompanion("idle"); };
    rec.start();
  };
  const stop = () => { rec?.stop(); btn.classList.remove("recording"); };
  btn.addEventListener("pointerdown", start);
  btn.addEventListener("pointerup", stop);
  btn.addEventListener("pointerleave", stop);
}


// ---- Live session (primary surface) -----------------------------------
// Brain protocol: client sends live.start {provider, speak} / live.stop,
// mic PCM16 24 kHz on channel 2, voice out PCM16 24 kHz on channel 3;
// brain emits live.state / live.transcript / live.activity. The shell
// bridge feeds those events to handleLiveEvent(); muse_agent.py has no
// live endpoint yet, so start/stop/interrupt below try the agent and
// report the stub plainly instead of faking a session.
const LIVE_PROVIDERS = {
  "gemini-live": { label: "Gemini Live", vendor: "gemini", key: true,
    defaultModel: "gemini-live-1",
    url: (k) => "https://generativelanguage.googleapis.com/v1beta/models?pageSize=200&key=" + encodeURIComponent(k),
    headers: () => ({}), filter: (id) => /live|duplex/.test(id) },
  "openai-realtime": { label: "OpenAI Realtime", vendor: "openai", key: true,
    defaultModel: "gpt-realtime-2.1",
    url: () => "https://api.openai.com/v1/models",
    headers: (k) => ({ Authorization: "Bearer " + k }),
    filter: (id) => /realtime/.test(id) },
  qwen: { label: "Qwen Omni realtime", vendor: "qwen", key: true,
    defaultModel: "qwen3.8-omni-flash-realtime",
    url: () => "https://dashscope-intl.aliyuncs.com/compatible-mode/v1/models",
    headers: (k) => ({ Authorization: "Bearer " + k }),
    filter: (id) => /omni|realtime/.test(id) },
  muse: { label: "Muse delegate", vendor: "muse", key: false,
    defaultModel: "",
    note: "Muse plans delegated jobs; realtime voice still needs a Live model key." },
};
// Copied from brain live/base.py PRICES ($ per 1M tokens) + PER_MINUTE.
const LIVE_PRICES = {
  "gemini-live-1": { in_audio: 3.00, out_audio: 12.00 },
  "gemini-4-live": { in_audio: 3.00, out_audio: 12.00 },
  "gemini-live-duplex-1": { perMinute: 0.105 },
  "gpt-realtime-2.1": { in_audio: 32.00, out_audio: 64.00 },
  "gpt-realtime-2.1-mini": { in_audio: 10.00, out_audio: 20.00 },
  "qwen3.8-omni-flash-realtime": { in_audio: 0.93, out_audio: 1.87 },
};
// Estimate only: ~25 audio tokens/s in, agent speaking half the minute.
// Frames and tool calls add to it; the brain's usage summary is exact.
function liveCostPerMinute(model) {
  const p = LIVE_PRICES[model];
  if (!p) return null;
  if (p.perMinute) return p.perMinute;
  return (1500 * p.in_audio + 750 * p.out_audio) / 1e6;
}
let live = { on: false, state: "off", startedAt: 0, timer: null };
const LIVE_STATE_LABEL = {
  off: "Off. Start Live and just talk; Freefall hears you, sees the screen and acts while you speak.",
  connecting: "Connecting to the Live model...",
  listening: "Listening. Talk naturally; it acts as you speak.",
  thinking: "Thinking...",
  acting: "Acting on screen. Talk over it to stop that.",
  speaking: "Speaking. Talk over it to barge in.",
  paused: "Paused. Say something to resume, or Stop.",
  error: "Live hit an error. Task mode still works.",
};
function setLiveState(state) {
  live.state = state;
  $("live-state-label").textContent = LIVE_STATE_LABEL[state] || state;
  document.querySelectorAll("[data-live-chip]").forEach((c) =>
    c.classList.toggle("active", c.dataset.liveChip === state));
  setCompanion(state === "off" ? "idle" : state);
  $("live-toggle").textContent = live.on ? "End Live" : "Start Live";
  $("live-toggle").classList.toggle("danger", live.on);
  $("live-interrupt").disabled = !live.on;
  $("live-stop").disabled = !live.on;
  renderLiveDisclosure();
}
function liveFeed(role, text) {
  const li = document.createElement("li");
  li.className = "live-feed-" + role;
  const who = document.createElement("strong");
  who.textContent = { user: "You", agent: "Freefall", tool: "Action",
    system: "Live" }[role] || role;
  const body = document.createElement("span");
  body.textContent = " " + text;
  li.append(who, body);
  const feed = $("live-feed");
  feed.appendChild(li);
  feed.scrollTop = feed.scrollHeight;
  while (feed.children.length > 200) feed.firstChild.remove();
}
function renderLiveDisclosure() {
  const p = LIVE_PROVIDERS[settings.liveProvider];
  const model = settings.liveModel || p.defaultModel;
  const cpm = liveCostPerMinute(model);
  $("live-cost-note").textContent = settings.liveProvider === "muse"
    ? p.note
    : `Estimated ~$${cpm ? cpm.toFixed(3) : "?"}/min for ${model} ` +
      "(brain PRICES, audio estimate; frames/tools extra, exact cost " +
      "from session usage).";
  $("live-disclosure").textContent = live.on
    ? `Live is on: microphone and screen frames (~1 fps) stream to ` +
      `${p.label} (${model}). Persistent indicator stays while on.`
    : `Starting Live streams your microphone and screen frames (~1 fps) ` +
      `to ${p.label} (${model || "pick a model"}). Nothing streams ` +
      "before you start it, and it never restarts itself.";
}
function liveTick() {
  const secs = Math.floor((Date.now() - live.startedAt) / 1000);
  $("live-timer").textContent =
    String(Math.floor(secs / 60)).padStart(2, "0") + ":" +
    String(secs % 60).padStart(2, "0");
  const cpm = liveCostPerMinute(settings.liveModel) || 0;
  $("live-cost").textContent =
    `~$${(cpm * secs / 60).toFixed(3)} this session`;
}
async function liveStart() {
  const p = LIVE_PROVIDERS[settings.liveProvider];
  if (settings.liveProvider === "muse") {
    toast("Muse delegates from a Live model; pick one, or use Task mode");
    liveFeed("system", "Muse has no realtime voice backend. Pick a Live " +
      "model for the conversation; long jobs delegate to Muse as planner.");
    return;
  }
  live.on = true; live.startedAt = Date.now();
  setLiveState("connecting");
  liveFeed("system", `starting ${p.label} (${settings.liveModel}), ` +
    `voice ${settings.liveSpeak ? "on" : "off"}`);
  clearInterval(live.timer); live.timer = setInterval(liveTick, 1000);
  liveTick();
  try {
    await api("/muse/live", { action: "start",
      provider: `${settings.liveProvider}:${settings.liveModel}`,
      speak: settings.liveSpeak });
    setLiveState("listening");
  } catch (e) {
    // No live endpoint on the agent yet: say so, keep the surface honest.
    liveFeed("system", "agent has no live endpoint yet (" +
      (e.body?.error || e.message) + "). Shell wiring: WASAPI mic PCM to " +
      "brain live.start; see voice/DESIGN.md Live-first section.");
    setLiveState("error");
  }
}
async function liveEnd(reason) {
  if (!live.on) return;
  live.on = false;
  clearInterval(live.timer);
  try { await api("/muse/live", { action: "stop" }); } catch { /* stub */ }
  liveFeed("system", "Live ended" + (reason ? ": " + reason : ""));
  setLiveState("off");
}
async function liveInterrupt() {
  // Barge-in normally happens by talking; this is the button twin.
  liveFeed("system", "interrupted");
  if (live.state === "speaking" || live.state === "acting")
    setLiveState("listening");
  try { await api("/muse/live", { action: "interrupt" }); } catch { /* stub */ }
}
// Shell bridge entry point for brain live.* events.
function handleLiveEvent(ev) {
  if (ev.type === "live.state") {
    live.on = !!ev.data?.on;
    if (ev.data?.error) { liveFeed("system", ev.data.error); setLiveState("error"); }
    else setLiveState(live.on ? "listening" : "off");
  } else if (ev.type === "live.transcript") {
    liveFeed(ev.data.role, ev.data.text);
    if (ev.data.role === "agent" && !ev.data.final) setLiveState("speaking");
  } else if (ev.type === "live.activity") {
    if (ev.data.interrupted) { liveFeed("system", "barge-in: agent cut off"); setLiveState("listening"); }
    else if (ev.data.who === "user" && ev.data.active) setLiveState("listening");
    else if (ev.data.who === "agent") setLiveState(ev.data.active ? "speaking" : "listening");
  } else if (ev.type === "live.tool") {
    liveFeed("tool", `${ev.data.name} ${JSON.stringify(ev.data.args || {})}`);
    setLiveState("acting");
  }
}
window.__freefallLive = { handleLiveEvent, setLiveState, liveFeed };
async function fetchLiveModels() {
  const p = LIVE_PROVIDERS[settings.liveProvider];
  const status = $("live-fetch-status");
  if (!p.url) { status.textContent = p.note; return; }
  const key = $("live-api-key").value.trim();
  if (p.key && !key) { status.textContent = "paste an API key first (not saved here)"; return; }
  status.textContent = "fetching from " + p.label + "...";
  try {
    const res = await fetch(p.url(key), { headers: p.headers(key) });
    if (!res.ok) throw new Error(p.label + " returned " + res.status);
    const body = await res.json();
    const ids = (body.data || body.models || [])
      .map((m) => (m.id || m.name || "").replace(/^models\//, ""))
      .filter((id) => id && p.filter(id)).sort();
    const sel = $("live-model-list"); sel.innerHTML = "";
    for (const id of ids) {
      const o = document.createElement("option");
      o.value = o.textContent = id; sel.appendChild(o);
    }
    status.textContent = ids.length + " live models from " + p.label;
    if (ids.length) { settings.liveModel = ids[0]; $("live-model").value = ids[0]; saveSettings(); renderLiveDisclosure(); }
  } catch (e) {
    status.textContent = "fetch failed: " + e.message +
      " (browser CORS can block this; the shell fetches via the brain)";
  }
}
function bindLive() {
  $("live-provider").value = settings.liveProvider;
  $("live-model").value = settings.liveModel;
  $("live-speak").checked = !!settings.liveSpeak;
  $("live-provider").onchange = (e) => {
    settings.liveProvider = e.target.value;
    const p = LIVE_PROVIDERS[settings.liveProvider];
    if (p.defaultModel) { settings.liveModel = p.defaultModel; $("live-model").value = p.defaultModel; }
    $("live-api-key").disabled = !p.key;
    saveSettings(); renderLiveDisclosure();
  };
  $("live-model").onchange = (e) => {
    settings.liveModel = e.target.value.trim(); saveSettings(); renderLiveDisclosure();
  };
  $("live-model-list").onchange = (e) => {
    settings.liveModel = e.target.value; $("live-model").value = e.target.value;
    saveSettings(); renderLiveDisclosure();
  };
  $("live-speak").onchange = (e) => {
    settings.liveSpeak = e.target.checked;
    const s = $("set-live-speak"); if (s) s.checked = settings.liveSpeak;
    saveSettings();
  };
  $("live-fetch-models").onclick = fetchLiveModels;
  $("live-toggle").onclick = () => live.on ? liveEnd() : liveStart();
  $("live-stop").onclick = () => liveEnd("stopped");
  $("live-interrupt").onclick = liveInterrupt;
  $("live-clear-feed").onclick = () => $("live-feed").innerHTML = "";
  $("live-api-key").disabled = !LIVE_PROVIDERS[settings.liveProvider].key;
  setLiveState("off");
}

// ---- onboarding ---------------------------------------------------------
let obStep = 0, obForce = false;
const OB_STEPS = ["disclosure", "model", "permissions", "dry-run"];
function startOnboarding(force = false) {
  obForce = force; obStep = 0;
  $("onboarding").classList.remove("hidden");
  renderOnboarding();
}
async function endOnboarding() {
  localStorage.setItem(LS_ONBOARDED, "1");
  const key = document.querySelector("#ob-key")?.value.trim();
  if (key) await shell("store_key",
    { vendor: settings.provider, key }); // Credential Manager only
  await autoSetup();
  $("onboarding").classList.add("hidden");
  saveSettings(); renderMode(); refreshStatus();
}
function renderOnboarding() {
  const step = OB_STEPS[obStep];
  $("ob-step").textContent = `step ${obStep + 1} of ${OB_STEPS.length}`;
  $("ob-back").disabled = obStep === 0;
  $("ob-next").textContent = obStep === OB_STEPS.length - 1 ? "Finish" : "Continue";
  const body = $("ob-body");
  if (step === "disclosure") {
    body.innerHTML = `<h3>What Freefall does</h3>
      <p>Talk or type, and Freefall acts on this computer: it sees the
      screen, plans clicks and keys, and asks before anything that sends,
      deletes, pays, or enters credentials.</p>
      <p>While a task runs, screen frames, your task text and the target
      app's text go to the planner you pick next. With Muse as planner or
      a local/demo model, no hosted model service gets them. Password
      values are never read or sent. No telemetry. Esc twice stops
      everything, and dry-run is always the default.</p>
      <label class="check"><input type="checkbox" id="ob-accept">
      I understand what leaves this computer</label>`;
    $("ob-next").disabled = true;
    body.querySelector("#ob-accept").onchange = (e) =>
      $("ob-next").disabled = !e.target.checked;
  }
  if (step === "model") {
    $("ob-next").disabled = false;
    const cards = Object.entries(PROVIDERS).map(([id, p]) => `
      <label class="model-card"><input type="radio" name="ob-provider"
        value="${id}" ${settings.provider === id ? "checked" : ""}>
        <strong>${p.label}</strong><div class="muted">${p.note || ""}</div>
      </label>`).join("");
    body.innerHTML = `<h3>Pick a planner</h3>
      <p class="muted">Nothing is assumed. Start with no key, sign in with
      an account you already have, paste any provider's key, or run a
      local model.</p>${cards}
      <div id="ob-login" class="row hidden">
        <button id="ob-login-btn">Sign in with ChatGPT</button>
        <span class="muted">Official Codex browser login, run by the shell.</span></div>
      <label class="field-label" for="ob-key">API key (key providers only)</label>
      <input id="ob-key" type="password" autocomplete="off"
        placeholder="Credential Manager in the shell; never saved here">
      <label class="field-label" for="ob-base">Base URL (custom / local)</label>
      <input id="ob-base" value="${settings.baseUrl}">
      <div class="row"><button id="ob-fetch">Fetch models</button>
      <input id="ob-search" placeholder="search models" class="grow">
      <span id="ob-fetch-status" class="muted"></span></div>
      <ul id="ob-model-list"></ul>
      <label class="field-label" for="ob-model">Model id</label>
      <input id="ob-model" value="${settings.model}">`;
    const sync = () => {
      settings.provider = body.querySelector(
        'input[name="ob-provider"]:checked').value;
      body.querySelector("#ob-login").classList.toggle("hidden",
        !PROVIDERS[settings.provider].login);
      body.querySelector("#ob-key").disabled =
        !PROVIDERS[settings.provider].key;
    };
    body.querySelectorAll('input[name="ob-provider"]')
      .forEach((r) => r.onchange = sync);
    sync();
    body.querySelector("#ob-login-btn").onclick = () =>
      toast("Shell stub: starts the official Codex browser login.");
    body.querySelector("#ob-fetch").onclick = async () => {
      settings.baseUrl = body.querySelector("#ob-base").value.trim();
      try {
        const models = await fetchModels(settings.provider,
          body.querySelector("#ob-key").value.trim(), settings.baseUrl,
          body.querySelector("#ob-fetch-status"));
        const list = body.querySelector("#ob-model-list");
        const draw = (f = "") => {
          list.innerHTML = "";
          for (const m of models.filter((x) =>
              x.id.toLowerCase().includes(f.toLowerCase())).slice(0, 60)) {
            const li = document.createElement("li");
            const b = document.createElement("button");
            b.textContent = m.id; b.className = "ghost";
            b.onclick = () => { settings.model = m.id;
              body.querySelector("#ob-model").value = m.id; };
            li.appendChild(b);
            for (const badge of modelBadges(m)) {
              const s = document.createElement("span");
              s.className = "badge"; s.textContent = badge; li.appendChild(s);
            }
            list.appendChild(li);
          }
        };
        draw();
        body.querySelector("#ob-search").oninput = (e) => draw(e.target.value);
      } catch (e) {
        body.querySelector("#ob-fetch-status").textContent =
          "fetch failed: " + e.message;
      }
    };
    body.querySelector("#ob-model").onchange = (e) =>
      settings.model = e.target.value.trim();
  }
  if (step === "permissions") {
    $("ob-next").disabled = false;
    body.innerHTML = `<h3>Permissions on Windows</h3>
      <ul>
      <li><strong>Screen capture</strong>: Windows draws a yellow border
      around what is shared, only while a task runs.</li>
      <li><strong>Accessibility (UI Automation)</strong>: reads the target
      app's controls so Freefall can press and type without guessing.
      Password fields are never read.</li>
      <li><strong>Input</strong>: Background mode never moves your pointer.
      Drive mode uses real mouse/keyboard only with your consent.</li>
      <li><strong>Microphone</strong>: only while you hold
      ${settings.ptt}, unless Live mode is on.</li></ul>
      <p class="muted">The shell checks these in Doctor and names the exact
      Windows setting when one is missing.</p>`;
  }
  if (step === "dry-run") {
    $("ob-next").disabled = false;
    body.innerHTML = `<h3>See it work first</h3>
      <p>A dry run on your real screen: Freefall plans "scroll down" and
      shows what it would do. It clicks nothing and needs no key.</p>
      <button id="ob-dryrun" class="primary">Run the dry run</button>
      <pre id="ob-dryrun-log"></pre>`;
    body.querySelector("#ob-dryrun").onclick = async () => {
      const out = body.querySelector("#ob-dryrun-log");
      out.textContent = "sending...";
      await sendTask("scroll down", "dry-run", "");
      out.textContent = agentOnline
        ? "sent to the agent; watch Activity in the Ask tab."
        : "agent offline, saved to history. Start the agent and run it from History.";
    };
  }
}
function bindOnboarding() {
  $("ob-back").onclick = () => { if (obStep > 0) { obStep--; renderOnboarding(); } };
  $("ob-skip").onclick = endOnboarding;
  $("ob-next").onclick = () => {
    saveSettings();
    if (obStep === OB_STEPS.length - 1) endOnboarding();
    else { obStep++; renderOnboarding(); }
  };
}

// ---- init ----------------------------------------------------------------
function init() {
  document.querySelectorAll("#tabs button").forEach((b) => {
    b.onclick = () => {
      document.querySelectorAll("#tabs button").forEach((x) =>
        x.classList.toggle("active", x === b));
      document.querySelectorAll(".view").forEach((v) =>
        v.classList.toggle("active", v.id === "view-" + b.dataset.view));
      if (b.dataset.view === "doctor") runDoctor();
    };
  });
  document.querySelectorAll("#mode-picker button").forEach((b) => {
    b.onclick = () => { settings.mode = b.dataset.mode; saveSettings(); renderMode(); };
  });
  document.querySelectorAll('input[name="scope"]').forEach((r) => {
    r.checked = r.value === settings.scope;
    r.onchange = () => { settings.scope = r.value; saveSettings(); renderMode(); };
  });
  $("private-app").value = settings.privateApp;
  $("private-app").onchange = (e) => {
    settings.privateApp = e.target.value.trim(); saveSettings();
  };
  $("drive-consent").onchange = (e) => {
    settings.driveConsent = e.target.checked; saveSettings();
  };
  $("send-task").onclick = () => sendTask($("ask").value, settings.mode,
    currentScope() === "private" || settings.mode === "background"
      ? $("private-app").value.trim() : "");
  $("ask").addEventListener("keydown", (e) => {
    if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) $("send-task").click();
  });
  $("global-stop").onclick = stopAll;
  $("remote-stop").onclick = stopAll;
  $("clear-log").onclick = () => $("task-log").textContent = "";
  document.querySelectorAll("[data-ink]").forEach((b) =>
    b.onclick = () => drawInk(b.dataset.ink));
  buildCompanionStates();

  $("remote-agent-url").value = settings.agentUrl;
  $("remote-connect").onclick = async () => {
    settings.agentUrl = $("remote-agent-url").value.trim();
    $("set-agent-url").value = settings.agentUrl;
    saveSettings();
    // Pairing code is collected for the relay flow; muse_agent.py does
    // not validate it yet, session approval happens on the laptop.
    const code = $("pairing-code").value.trim();
    const ok = await refreshStatus();
    toast(ok ? "Connected" + (code ? " (pairing code noted, agent approval still applies)" : "")
             : "Agent unreachable");
  };
  $("remote-send").onclick = () => sendTask($("remote-task").value,
    $("remote-mode").value, $("remote-private").value.trim());
  $("planner-poll").onchange = (e) => {
    pollingPlanner = e.target.checked;
    if (pollingPlanner) plannerPollLoop();
  };
  $("planner-submit").onclick = submitPlan;
  document.querySelectorAll("[data-insert]").forEach((b) => {
    b.onclick = () => {
      const ta = $("planner-reply");
      ta.value += (ta.value && !ta.value.endsWith("\n") ? "\n" : "") +
        b.dataset.insert;
      ta.focus();
    };
  });
  $("history-clear").onclick = () => { history = []; saveHistory(); renderHistory(); };
  $("doctor-run").onclick = runDoctor;

  bindSettings();
  bindLive();
  bindPTT();
  bindOnboarding();
  renderMode();
  renderHistory();
  setCompanion("idle");
  autoSetup();
  refreshStatus();
  setInterval(refreshStatus, 6000);
  if (!localStorage.getItem(LS_ONBOARDED)) startOnboarding();
}
init();
