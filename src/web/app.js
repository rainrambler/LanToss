"use strict";

const TOKEN = document.querySelector('meta[name="lantoss-token"]')?.content || "";
const $ = (id) => document.getElementById(id);
const uploads = new Map();
const speedSamples = new Map();
const dismissedIncoming = new Set();
const notifiedIncoming = new Set();

let state = null;
let selectedPeerId = null;
let selectedFiles = [];
let incomingModalId = null;
let dragDepth = 0;
let refreshTimer = null;
let lastVisibleRefresh = 0;
let sendMode = "files";
let textModalTransferId = null;

const MAX_TEXT_BYTES = 128 * 1024;
const TEXT_STORE_PREFIX = "lantoss:text:";
const TEXT_STORE_INDEX = "lantoss:text:index";

/** A text message is a one-file transfer with `kind: "text"`. */
function isTextTransfer(transfer) {
  return (transfer?.files || []).some((file) => file.kind === "text");
}

/**
 * Text sent from this device is not kept by the daemon (it streams straight to
 * the peer), so the sender's own copy lives in localStorage to keep history
 * previews working after a reload.
 */
function rememberSentText(id, text) {
  try {
    localStorage.setItem(TEXT_STORE_PREFIX + id, text);
    const ids = JSON.parse(localStorage.getItem(TEXT_STORE_INDEX) || "[]");
    ids.push(id);
    while (ids.length > 30) {
      localStorage.removeItem(TEXT_STORE_PREFIX + ids.shift());
    }
    localStorage.setItem(TEXT_STORE_INDEX, JSON.stringify(ids));
  } catch {
    /* storage disabled or full: the transfer itself already succeeded */
  }
}

function loadSentText(id) {
  try {
    return localStorage.getItem(TEXT_STORE_PREFIX + id);
  } catch {
    return null;
  }
}

function textByteLength(text) {
  return new TextEncoder().encode(text).length;
}

const LANG_KEY = "lantoss:lang";
const I18N = window.I18N;
const LANGUAGES = I18N.languages;
const NATIVE_NAMES = I18N.nativeNames;
/** BCP-47 locale tags for date and number formatting. */
const LOCALE_TAG = { en: "en-US", es: "es-ES", de: "de-DE", fr: "fr-FR", it: "it-IT", zh: "zh-CN" };

// The picker lists each language in its own words (untranslatable constants).
for (const [code, name] of Object.entries(NATIVE_NAMES)) {
  if (!LANGUAGES.includes(code)) continue;
  const option = document.createElement("option");
  option.value = code;
  option.textContent = name;
  $("langSelect").append(option);
}

function detectLanguage() {
  try {
    const stored = localStorage.getItem(LANG_KEY);
    if (LANGUAGES.includes(stored)) return stored;
  } catch {
    /* storage disabled: fall back to the browser language */
  }
  const tags = navigator.languages?.length ? navigator.languages : [navigator.language || ""];
  for (const tag of tags) {
    const base = (tag || "").split("-")[0].toLowerCase();
    if (LANGUAGES.includes(base)) return base;
  }
  return I18N.base;
}

let lang = detectLanguage();

/** Replaces `{name}` placeholders from `vars`; unknown names stay visible. */
function interpolate(text, vars) {
  if (!vars) return text;
  return text.replace(/\{(\w+)\}/g, (match, name) =>
    Object.prototype.hasOwnProperty.call(vars, name) ? String(vars[name]) : match);
}

/** Looks up a UI string, falling back to the base language, then the key. */
function t(key, vars) {
  let text = I18N.tables[lang]?.[key];
  text ??= I18N.tables[I18N.base]?.[key];
  return text == null ? key : interpolate(text, vars);
}

/** Plural-aware lookup: `key` maps to a `{one,many,other}` table and `count`
 * picks the CLDR category for the active language. */
function tPlural(key, count, vars) {
  const category = (I18N.plural[lang] || I18N.plural[I18N.base])(count);
  const entry = I18N.tables[lang]?.[key] ?? I18N.tables[I18N.base]?.[key];
  const text = entry && typeof entry === "object" ? (entry[category] ?? entry.other) : entry;
  return text == null ? key : interpolate(text, { count, ...vars });
}

/** Persists the language choice for this browser and re-renders. */
function setLang(code) {
  if (!LANGUAGES.includes(code) || code === lang) return;
  lang = code;
  try {
    localStorage.setItem(LANG_KEY, code);
  } catch {
    /* storage disabled: the choice lasts for this page only */
  }
  applyLanguage();
}

document.addEventListener("DOMContentLoaded", init);

async function init() {
  // `maxTouchPoints` alone also matches touchscreen laptops where dragging still
  // works, so require that the primary pointer is actually coarse.
  const coarsePointer = window.matchMedia("(pointer: coarse)").matches;
  const noHover = window.matchMedia("(hover: none)").matches;
  if (coarsePointer || (noHover && navigator.maxTouchPoints > 0)) {
    document.documentElement.classList.add("touch");
  }
  applyLanguage();
  bindEvents();
  renderTextCounter();
  try {
    await refresh();
  } catch (err) {
    toast(t("web.toast.serviceError", { message: err.message }), "error");
  }
  connectEvents();
  setInterval(tick, 1000);
  setInterval(() => {
    if (document.visibilityState === "visible") refresh().catch(() => {});
  }, 12000);
  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState !== "visible") return;
    const now = Date.now();
    if (now - lastVisibleRefresh < 3000) return;
    lastVisibleRefresh = now;
    refresh().catch(() => {});
  });
}

async function refresh() {
  const data = await api("/api/state");
  state = data;
  if (selectedPeerId && !state.peers.some((p) => p.id === selectedPeerId)) {
    selectedPeerId = null;
  }
  if (!selectedPeerId) {
    const online = state.peers.find((p) => p.online);
    if (online) selectedPeerId = online.id;
  }
  render();
}

async function api(path, options = {}) {
  const headers = new Headers(options.headers || {});
  headers.set("X-LanToss-Token", TOKEN);
  headers.set("Accept", "application/json");
  let body = options.body;
  if (body !== undefined && body !== null && !(body instanceof Blob) && !(body instanceof ArrayBuffer) && !(body instanceof FormData)) {
    headers.set("Content-Type", "application/json");
    body = JSON.stringify(body);
  }
  const response = await fetch(path, { ...options, headers, body });
  const text = await response.text();
  let data = null;
  if (text) {
    try { data = JSON.parse(text); } catch { data = null; }
  }
  if (!response.ok) throw requestError(response, data);
  return data;
}

/** Converts a snake_case error code to its catalog key segment. */
function errorCodeKey(code) {
  return "web.error." + code.replace(/_([a-z0-9])/g, (m, c) => c.toUpperCase());
}

/** Builds the Error thrown for a non-2xx API response: localized through the
 * `web.error.*` catalog, falling back to the server detail, then to a
 * generic message. Unknown codes degrade gracefully (see docs/I18N.md). */
function requestError(response, data) {
  const err = data && data.error;
  if (err && typeof err === "object") {
    const key = errorCodeKey(err.code || "");
    const text = t(key, { detail: err.detail || "", status: response.status });
    if (text !== key) return new Error(text);
    if (err.detail) return new Error(err.detail);
  } else if (typeof err === "string" && err) {
    return new Error(err); // legacy string-error servers
  }
  return new Error(t("web.toast.requestFailed", { status: response.status }));
}

/** Applies translation attributes and refreshes any rendered content. */
function applyLanguage() {
  document.documentElement.lang = LOCALE_TAG[lang] || "en";
  document.title = t("web.app.title");
  $("pageTitle").textContent = t("web.app.title");
  $("metaDescription")?.setAttribute("content", t("web.app.description"));
  document.querySelectorAll("[data-i18n]").forEach((el) => {
    el.textContent = t(el.dataset.i18n);
  });
  document.querySelectorAll("[data-i18n-title]").forEach((el) => {
    el.title = t(el.dataset.i18nTitle);
  });
  document.querySelectorAll("[data-i18n-tooltip]").forEach((el) => {
    el.dataset.tooltip = t(el.dataset.i18nTooltip);
  });
  document.querySelectorAll("[data-i18n-aria]").forEach((el) => {
    el.setAttribute("aria-label", t(el.dataset.i18nAria));
  });
  document.querySelectorAll("[data-i18n-placeholder]").forEach((el) => {
    el.placeholder = t(el.dataset.i18nPlaceholder);
  });
  const langSelect = $("langSelect");
  langSelect.value = lang;
  $("sendTitle").textContent = sendMode === "text" ? t("web.send.textTitle") : t("web.send.filesTitle");
  if (state) {
    render();
    if (incomingModalId) openIncoming(incomingModalId);
  } else {
    renderTextCounter();
    renderSendState();
  }
}

function connectEvents() {
  if (!("EventSource" in window)) return;
  const source = new EventSource(`/api/events?token=${encodeURIComponent(TOKEN)}`);
  source.addEventListener("state", (event) => {
    try {
      const next = JSON.parse(event.data);
      state = next;
      if (selectedPeerId && !state.peers.some((p) => p.id === selectedPeerId)) selectedPeerId = null;
      if (!selectedPeerId) {
        const online = state.peers.find((p) => p.online);
        if (online) selectedPeerId = online.id;
      }
      render();
    } catch {
      /* ignore malformed frame and wait for the next one */
    }
  });
  source.onerror = () => {
    const dot = $("liveDot");
    if (dot) dot.style.opacity = "0.35";
  };
  source.onopen = () => {
    const dot = $("liveDot");
    if (dot) dot.style.opacity = "1";
  };
}

/* ------------------------------------------------------------------ */
/* rendering                                                          */
/* ------------------------------------------------------------------ */

function render() {
  if (!state) return;
  renderHeader();
  renderPeers();
  renderSendState();
  renderFiles();
  renderTransfers();
  renderHistory();
  maybeShowIncoming();
}

function renderHeader() {
  const device = state.device;
  $("localAlias").textContent = device.alias;
  $("localAddress").textContent = `${device.localIp}:${device.port}`;
  $("fingerprintShort").textContent = shortFingerprint(device.fingerprint);
  $("fingerprintShort").title = device.fingerprintDisplay;
  $("versionLabel").textContent = `v${state.version}`;
  const discovery = $("discoveryLabel");
  discovery.textContent = state.settings.discovery ? t("web.toast.discoveryOn") : t("web.toast.discoveryOff");
  discovery.classList.toggle("off", !state.settings.discovery);
}

function renderPeers() {
  const peers = state.peers || [];
  $("peerCount").textContent = String(peers.length);
  $("peerEmpty").hidden = peers.length > 0;
  const list = $("peerList");
  list.innerHTML = peers.map((peer) => {
    const selected = peer.id === selectedPeerId;
    const avatarClass = ["phone", "tablet"].includes(peer.deviceType)
      ? "phone"
      : peer.deviceType === "server"
        ? "server"
        : "";
    return `
      <div class="peer-card ${selected ? "selected" : ""} ${peer.online ? "" : "offline"}"
           role="button" tabindex="0" data-peer-id="${esc(peer.id)}"
           title="${esc(t("web.peer.fingerprintTitle", { fingerprint: peer.fingerprintDisplay }))}">
        <span class="device-avatar ${avatarClass}">${esc(initial(peer.alias))}</span>
        <span class="peer-copy">
          <strong>${esc(peer.alias)}</strong>
          <small>${esc(peer.address)}</small>
        </span>
        <span class="peer-meta">
          <span class="peer-status ${peer.online ? "online" : ""}"><i></i>${peer.online ? t("web.peer.online") : t("web.peer.offline")}</span>
          ${peer.trusted ? `<span class="trusted-mark">${t("web.peer.trusted")}</span>` : ""}
          <span class="peer-menu">
            <button type="button" data-peer-action="refresh" data-peer-id="${esc(peer.id)}" title="${t("web.peer.refreshTitle")}">↻</button>
            <button type="button" data-peer-action="remove" data-peer-id="${esc(peer.id)}" title="${t("web.peer.removeTitle")}">×</button>
          </span>
        </span>
      </div>`;
  }).join("");

  const selected = peers.find((p) => p.id === selectedPeerId);
  const badge = $("sendTargetBadge");
  badge.textContent = selected ? t("web.send.target", { alias: selected.alias }) : t("web.send.noTarget");
  badge.classList.toggle("ready", Boolean(selected));

  const target = $("selectedPeer");
  if (selected) {
    target.innerHTML = `<span class="selected-peer-name"><i></i>${esc(selected.alias)} <small>${esc(selected.address)}</small></span>`;
  } else {
    target.innerHTML = `<span class="selected-peer-empty">${t("web.send.selectPeerHint")}</span>`;
  }
}

function renderSendState() {
  const busy = uploads.size > 0;
  const text = $("textInput").value;
  const textReady = sendMode === "text" && text.trim().length > 0 && textByteLength(text) <= MAX_TEXT_BYTES;
  const canSend = Boolean(selectedPeerId) && !busy
    && (sendMode === "text" ? textReady : selectedFiles.length > 0);
  const button = $("sendBtn");
  button.disabled = !canSend;
  button.querySelector("span").textContent = busy
    ? t("web.send.sending")
    : (sendMode === "text" ? t("web.send.textTitle") : t("web.send.send"));
}

function renderTextCounter() {
  const text = $("textInput").value;
  const bytes = textByteLength(text);
  const counter = $("textCounter");
  counter.textContent = tPlural("web.text.counter", text.length, { size: formatBytes(bytes) });
  counter.classList.toggle("over-limit", bytes > MAX_TEXT_BYTES);
  $("textInput").classList.toggle("over-limit", bytes > MAX_TEXT_BYTES);
}

function setSendMode(mode) {
  sendMode = mode === "text" ? "text" : "files";
  const isText = sendMode === "text";
  $("filesPane").hidden = isText;
  $("textPane").hidden = !isText;
  $("modeFilesBtn").classList.toggle("is-active", !isText);
  $("modeTextBtn").classList.toggle("is-active", isText);
  $("modeFilesBtn").setAttribute("aria-selected", String(!isText));
  $("modeTextBtn").setAttribute("aria-selected", String(isText));
  $("sendTitle").textContent = isText ? t("web.send.textTitle") : t("web.send.filesTitle");
  if (isText) setTimeout(() => $("textInput").focus(), 20);
  renderTextCounter();
  renderSendState();
}

function renderFiles() {
  const hasFiles = selectedFiles.length > 0;
  $("selection").hidden = !hasFiles;
  $("fileSummary").textContent = hasFiles
    ? tPlural("web.files.summary", selectedFiles.length, {
      size: formatBytes(selectedFiles.reduce((sum, f) => sum + f.file.size, 0)),
    })
    : t("web.files.none");
  if (!hasFiles) {
    $("fileList").innerHTML = "";
    return;
  }
  $("fileList").innerHTML = selectedFiles.map((entry, index) => {
    const file = entry.file;
    const path = entry.path;
    const extra = path && path !== file.name ? path : "";
    return `
      <li>
        <span class="file-icon">${esc(extension(file.name))}</span>
        <span class="file-copy">
          <strong>${esc(file.name)}</strong>
          ${extra ? `<small>${esc(extra)}</small>` : ""}
        </span>
        <span class="file-size">${formatBytes(file.size)}</span>
        <button class="file-remove" type="button" data-file-remove="${index}" aria-label="${esc(t("web.files.remove", { name: file.name }))}">×</button>
      </li>`;
  }).join("");
}

function renderTransfers() {
  const transfers = (state.transfers || []).filter((t) => isActive(t.status));
  $("activeEmpty").hidden = transfers.length > 0;
  $("transferNote").textContent = transfers.length
    ? tPlural("web.transfers.active", transfers.length)
    : t("web.transfers.idle");
  const list = $("activeList");
  list.innerHTML = transfers.map(transferCard).join("");

  if (!transfers.length) {
    for (const key of speedSamples.keys()) speedSamples.delete(key);
  }
}

function transferCard(transfer) {
  const incoming = transfer.direction === "incoming";
  const text = isTextTransfer(transfer);
  const percent = transfer.totalSize === 0
    ? (transfer.status === "completed" ? 100 : 0)
    : Math.max(0, Math.min(100, Math.round((transfer.transferred / transfer.totalSize) * 100)));
  const speed = computeSpeed(transfer);
  const eta = speed > 0 ? (transfer.totalSize - transfer.transferred) / speed : 0;
  const current = transfer.files.find((file) => file.transferred < file.size) || transfer.files[0];
  const pending = transfer.status === "pending";
  const canCancel = ["pending", "accepted", "transferring"].includes(transfer.status);

  let actions = "";
  if (incoming && pending) {
    actions = `<button class="pill-button accept" data-transfer-action="review" data-id="${esc(transfer.id)}">${t("web.transfer.accept")}</button>
               <button class="pill-button danger" data-transfer-action="decline" data-id="${esc(transfer.id)}">${t("web.transfer.decline")}</button>`;
  } else if (canCancel) {
    actions = `<button class="pill-button danger" data-transfer-action="cancel" data-id="${esc(transfer.id)}">${t("web.transfer.cancel")}</button>`;
  }
  if (text && transfer.status === "completed") {
    actions = `<button class="pill-button" data-transfer-action="text" data-id="${esc(transfer.id)}">${t("web.transfer.viewText")}</button>`;
    if (incoming && transfer.saveDir) {
      actions += `<button class="pill-button" data-transfer-action="open" data-id="${esc(transfer.id)}">${t("web.transfer.openFolder")}</button>`;
    }
  } else if (incoming && transfer.status === "completed" && transfer.saveDir) {
    actions = `<button class="pill-button" data-transfer-action="open" data-id="${esc(transfer.id)}">${t("web.transfer.openFolder")}</button>`;
  }

  return `
    <article class="transfer-card ${incoming ? "incoming" : "outgoing"} ${transfer.status}${text ? " is-text" : ""}">
      <div class="transfer-direction" aria-hidden="true">${text ? "¶" : (incoming ? "↓" : "↑")}</div>
      <div class="transfer-main">
        <div class="transfer-title">
          <strong>${incoming ? t("web.transfer.from") : t("web.transfer.to")} ${esc(transfer.peerAlias)}</strong>
          <span class="status-text ${transfer.status}">${statusLabel(transfer.status)}</span>
        </div>
        <div class="transfer-sub">
          <span>${text ? t("web.transfer.textMessage") : tPlural("web.transfer.files", transfer.files.length)}</span>
          <span class="dot-sep">·</span>
          <span>${formatBytes(transfer.totalSize)}</span>
          ${!text && current ? `<span class="dot-sep">·</span><span>${esc(current.name)}</span>` : ""}
          <span class="dot-sep">·</span>
          <span>${esc(transfer.peerAddress || transfer.peerAlias)}</span>
        </div>
        ${transfer.error ? `<div class="transfer-error">${esc(transfer.error)}</div>` : ""}
        <div class="progress-track"><div class="progress-fill" style="width:${percent}%"></div></div>
        <div class="progress-meta">
          <span>${percent}% · ${formatBytes(transfer.transferred)} / ${formatBytes(transfer.totalSize)}</span>
          <span>${speed > 0
            ? t("web.transfer.eta", { speed: formatBytes(speed), time: formatDuration(eta) })
            : statusLabel(transfer.status)}</span>
        </div>
      </div>
      <div class="transfer-actions">${actions}</div>
    </article>`;
}

function renderHistory() {
  const transfers = (state.transfers || [])
    .filter((t) => !isActive(t.status))
    .sort((a, b) => b.updatedAt - a.updatedAt)
    .slice(0, 25);
  $("historyEmpty").hidden = transfers.length > 0;
  $("historyList").innerHTML = transfers.map((transfer) => {
    const incoming = transfer.direction === "incoming";
    const text = isTextTransfer(transfer);
    const canPreview = text && transfer.status === "completed";
    const canOpen = incoming && transfer.status === "completed" && transfer.saveDir;
    const action = canPreview
      ? `<button class="history-action" type="button" title="${t("web.history.viewText")}"
                 data-history-action="text" data-id="${esc(transfer.id)}">≡</button>`
      : `<button class="history-action" type="button" title="${canOpen ? t("web.history.openFolder") : t("web.history.delete")}"
                 data-history-action="${canOpen ? "open" : "delete"}" data-id="${esc(transfer.id)}">${canOpen ? "↗" : "×"}</button>`;
    return `
      <div class="history-row">
        <span class="history-icon">${text ? "¶" : (incoming ? "↓" : "↑")}</span>
        <span class="history-main">
          <strong>${esc(transfer.peerAlias)} · ${text ? t("web.history.textMessage") : tPlural("web.history.files", transfer.files.length)}</strong>
          <small><span class="status-text ${transfer.status}">${statusLabel(transfer.status)}</span> · ${incoming ? t("web.history.received") : t("web.history.sent")}</small>
        </span>
        <span class="history-size">${formatBytes(transfer.totalSize)}</span>
        <span class="history-date">${formatDate(transfer.updatedAt)}</span>
        ${action}
      </div>`;
  }).join("");
}

/* ------------------------------------------------------------------ */
/* incoming modal                                                     */
/* ------------------------------------------------------------------ */

function maybeShowIncoming() {
  if (!state) return;
  const pending = (state.transfers || []).filter((t) => t.direction === "incoming" && t.status === "pending");
  if (incomingModalId && !pending.some((t) => t.id === incomingModalId)) {
    closeIncoming(false);
  }
  const otherModalOpen = !$("settingsModal").hidden || !$("addPeerModal").hidden;
  for (const transfer of pending) {
    if (dismissedIncoming.has(transfer.id) || notifiedIncoming.has(transfer.id)) continue;
    notifiedIncoming.add(transfer.id);
    if (incomingModalId || otherModalOpen) {
      toast(
        isTextTransfer(transfer)
          ? t("web.incoming.wantsText", { alias: transfer.peerAlias })
          : tPlural("web.incoming.wantsFiles", transfer.files.length, { alias: transfer.peerAlias }),
        "warn",
      );
    }
  }
  if (incomingModalId || otherModalOpen) return;
  const next = pending.find((t) => !dismissedIncoming.has(t.id));
  if (next) openIncoming(next.id);
}

function openIncoming(id) {
  const transfer = state?.transfers?.find((t) => t.id === id);
  if (!transfer) return;
  const text = isTextTransfer(transfer);
  incomingModalId = id;
  $("incomingSender").textContent = transfer.peerAlias;
  $("incomingSummary").textContent = text
    ? t("web.incoming.summaryText", { size: formatBytes(transfer.totalSize) })
    : tPlural("web.incoming.summaryFiles", transfer.files.length, { size: formatBytes(transfer.totalSize) });
  $("incomingAddress").textContent = transfer.peerAddress || t("web.incoming.lanDevice");
  $("incomingVerb").textContent = text ? t("web.incoming.verbText") : t("web.incoming.verbFiles");
  $("acceptBtn").querySelector("span").textContent = text ? t("web.incoming.acceptText") : t("web.incoming.acceptFiles");
  const message = $("incomingMessage");
  if (transfer.message) {
    message.hidden = false;
    message.textContent = `“${transfer.message}”`;
  } else {
    message.hidden = true;
    message.textContent = "";
  }
  $("incomingFingerprint").textContent = groupFingerprint(transfer.peerFingerprint);
  if (text) {
    // The body only arrives after accepting (it streams like a file), so the
    // dialog shows what is coming instead of the text itself.
    $("incomingFiles").innerHTML = `
      <li class="incoming-text-hint">
        <span class="file-icon">¶</span>
        <span class="file-copy">
          <strong>${t("web.incoming.textTitle")}</strong>
          <small>${esc(t("web.incoming.textHint", { name: transfer.files[0]?.name || "txt" }))}</small>
        </span>
      </li>`;
  } else {
    const files = transfer.files.slice(0, 7);
    $("incomingFiles").innerHTML = files.map((file) => `
    <li>
      <span class="file-icon">${esc(extension(file.name))}</span>
      <span class="file-copy"><strong>${esc(file.name)}</strong>${file.relativePath !== file.name ? `<small>${esc(file.relativePath)}</small>` : ""}</span>
      <span class="file-size">${formatBytes(file.size)}</span>
    </li>`).join("") + (transfer.files.length > files.length
      ? `<li><span class="file-copy"><small>${tPlural("web.incoming.more", transfer.files.length - files.length)}</small></span></li>`
      : "");
  }
  // Only pre-check when this device would already be accepted unattended, so
  // accepting never silently turns the global auto-accept switch back on for
  // someone who deliberately turned it off.
  $("trustCheckbox").checked = Boolean(
    state.peers.find((p) => p.fingerprint === transfer.peerFingerprint)?.trusted &&
    state.settings.autoAcceptTrusted,
  );
  $("incomingModal").hidden = false;
  document.body.classList.add("modal-open");
  // Move focus into the dialog without highlighting a button: a focus ring on
  // the accept button reads like an error state to sighted users.
  const dialog = $("incomingModal").querySelector(".modal");
  setTimeout(() => {
    try {
      dialog?.focus({ preventScroll: true });
    } catch {
      /* older WebViews reject the options object */
    }
  }, 30);
}

function closeIncoming(dismiss = true) {
  if (incomingModalId && dismiss) dismissedIncoming.add(incomingModalId);
  incomingModalId = null;
  $("incomingModal").hidden = true;
  syncModalClass();
  setTimeout(maybeShowIncoming, 180);
}

async function acceptIncoming() {
  if (!incomingModalId) return;
  const id = incomingModalId;
  const trust = $("trustCheckbox").checked;
  $("acceptBtn").disabled = true;
  try {
    await api(`/api/incoming/${encodeURIComponent(id)}/accept`, { method: "POST", body: { trust } });
    dismissedIncoming.add(id);
    closeIncoming(false);
    toast(trust ? t("web.toast.acceptedTrusted") : t("web.toast.accepted"), "success");
    await refresh();
  } catch (err) {
    toast(err.message, "error");
  } finally {
    $("acceptBtn").disabled = false;
  }
}

async function declineIncoming() {
  if (!incomingModalId) return;
  const id = incomingModalId;
  $("declineBtn").disabled = true;
  try {
    await api(`/api/incoming/${encodeURIComponent(id)}/decline`, { method: "POST" });
    dismissedIncoming.add(id);
    closeIncoming(false);
    toast(t("web.toast.declined"), "warn");
    await refresh();
  } catch (err) {
    toast(err.message, "error");
  } finally {
    $("declineBtn").disabled = false;
  }
}

/* ------------------------------------------------------------------ */
/* sending                                                            */
/* ------------------------------------------------------------------ */

async function startSend() {
  if (!selectedPeerId || uploads.size) return;
  if (sendMode === "text") {
    await sendText($("textInput").value);
    return;
  }
  if (!selectedFiles.length) return;
  const peer = state.peers.find((p) => p.id === selectedPeerId);
  const files = selectedFiles.slice();
  const payload = {
    peerId: selectedPeerId,
    files: files.map((entry) => ({
      name: entry.file.name,
      relativePath: entry.path || entry.file.name,
      size: entry.file.size,
      mime: entry.file.type || null,
    })),
    message: $("messageInput").value.trim() || null,
  };
  const sendButton = $("sendBtn");
  sendButton.disabled = true;
  sendButton.querySelector("span").textContent = t("web.send.preparing");
  try {
    const result = await api("/api/outgoing", { method: "POST", body: payload });
    const transfer = result.transfer;
    selectedFiles = [];
    $("messageInput").value = "";
    $("fileInput").value = "";
    $("folderInput").value = "";
    renderFiles();
    renderSendState();
    toast(t("web.toast.initiated", { alias: peer?.alias || transfer.peerAlias }), "warn");
    await refresh();
    runUpload(transfer.id, files);
  } catch (err) {
    toast(err.message, "error");
    renderSendState();
    refresh().catch(() => {});
  }
}

async function sendText(text) {
  const body = text.trim();
  if (!selectedPeerId || !body || uploads.size) return;
  const bytes = new TextEncoder().encode(body);
  if (bytes.length > MAX_TEXT_BYTES) {
    toast(t("web.toast.textTooLarge", { size: formatBytes(MAX_TEXT_BYTES) }), "error");
    return;
  }
  const peer = state.peers.find((p) => p.id === selectedPeerId);
  const now = new Date();
  const pad = (value) => String(value).padStart(2, "0");
  const stamp = `${now.getFullYear()}${pad(now.getMonth() + 1)}${pad(now.getDate())}-${pad(now.getHours())}${pad(now.getMinutes())}${pad(now.getSeconds())}`;
  const name = t("web.text.fileName", { stamp });

  const sendButton = $("sendBtn");
  sendButton.disabled = true;
  sendButton.querySelector("span").textContent = t("web.send.preparing");
  try {
    const result = await api("/api/outgoing", {
      method: "POST",
      body: {
        peerId: selectedPeerId,
        files: [{
          name,
          relativePath: name,
          size: bytes.byteLength,
          mime: "text/plain",
          kind: "text",
        }],
      },
    });
    const transfer = result.transfer;
    rememberSentText(transfer.id, body);
    $("textInput").value = "";
    renderTextCounter();
    renderSendState();
    toast(t("web.toast.textInitiated", { alias: peer?.alias || transfer.peerAlias }), "warn");
    await refresh();
    await runTextUpload(transfer.id, bytes);
  } catch (err) {
    toast(err.message, "error");
    renderSendState();
    refresh().catch(() => {});
  }
}

async function runTextUpload(transferId, bytes) {
  uploads.set(transferId, true);
  renderSendState();
  try {
    const accepted = await waitForAccepted(transferId);
    if (!accepted) return;
    await api(`/api/outgoing/${encodeURIComponent(transferId)}/files/0`, {
      method: "PUT",
      body: new Blob([bytes], { type: "text/plain" }),
    });
    await api(`/api/outgoing/${encodeURIComponent(transferId)}/complete`, { method: "POST" });
    toast(t("web.toast.sentText"), "success");
  } catch (err) {
    toast(err.message, "error");
  } finally {
    uploads.delete(transferId);
    renderSendState();
    refresh().catch(() => {});
  }
}

async function runUpload(transferId, files) {
  uploads.set(transferId, true);
  renderSendState();
  try {
    const accepted = await waitForAccepted(transferId);
    if (!accepted) return;
    for (let index = 0; index < files.length; index += 1) {
      const current = state?.transfers?.find((t) => t.id === transferId);
      if (!current || !["accepted", "transferring"].includes(current.status)) {
        throw new Error(current?.error || t("web.toast.transferCancelled"));
      }
      await api(`/api/outgoing/${encodeURIComponent(transferId)}/files/${index}`, {
        method: "PUT",
        body: files[index].file,
      });
      await refresh();
    }
    await api(`/api/outgoing/${encodeURIComponent(transferId)}/complete`, { method: "POST" });
    toast(tPlural("web.toast.sentFiles", files.length, {
      alias: state?.transfers?.find((item) => item.id === transferId)?.peerAlias || t("web.common.peer"),
    }), "success");
  } catch (err) {
    toast(err.message, "error");
  } finally {
    uploads.delete(transferId);
    renderSendState();
    refresh().catch(() => {});
  }
}

async function waitForAccepted(transferId) {
  const deadline = Date.now() + 5 * 60 * 1000;
  while (Date.now() < deadline) {
    const transfer = state?.transfers?.find((t) => t.id === transferId);
    if (transfer) {
      if (["accepted", "transferring"].includes(transfer.status)) return true;
      if (["declined", "failed", "cancelled", "completed"].includes(transfer.status)) {
        throw new Error(transfer.error || t("web.toast.peerEnded", { status: statusLabel(transfer.status) }));
      }
    }
    await sleep(650);
    await refresh();
  }
  throw new Error(t("web.toast.waitTimeout"));
}

async function cancelTransfer(id) {
  const transfer = state?.transfers?.find((t) => t.id === id);
  if (!transfer) return;
  const confirmKey = transfer.direction === "incoming" ? "web.confirm.cancelIncoming" : "web.confirm.cancelOutgoing";
  if (!window.confirm(t(confirmKey))) return;
  try {
    await api(`/api/transfers/${encodeURIComponent(id)}/cancel`, { method: "POST" });
    toast(t("web.toast.cancelled"), "warn");
    await refresh();
  } catch (err) {
    toast(err.message, "error");
  }
}

/* ------------------------------------------------------------------ */
/* files and drag-drop                                                */
/* ------------------------------------------------------------------ */

function addFiles(fileList, prefix = "") {
  const files = Array.from(fileList);
  if (!files.length) return;
  let added = 0;
  for (const file of files) {
    if (selectedFiles.length >= 4096) {
      toast(t("web.toast.maxFiles"), "warn");
      break;
    }
    let path = file.webkitRelativePath || file.name;
    if (prefix) path = `${prefix.replace(/\/+$/, "")}/${path}`;
    path = path.replace(/\\/g, "/");
    const duplicate = selectedFiles.some((entry) =>
      entry.path === path && entry.file.size === file.size && entry.file.lastModified === file.lastModified);
    if (duplicate) continue;
    selectedFiles.push({ file, path });
    added += 1;
  }
  if (added) {
    renderFiles();
    renderSendState();
  }
  if (selectedFiles.length > 0) $("selection").scrollIntoView({ block: "nearest", behavior: "smooth" });
}

function removeFile(index) {
  selectedFiles.splice(index, 1);
  renderFiles();
  renderSendState();
}

async function filesFromDrop(dataTransfer) {
  const items = Array.from(dataTransfer.items || []);
  const entries = items.map((item) => item.webkitGetAsEntry?.()).filter(Boolean);
  if (entries.length) {
    const out = [];
    for (const entry of entries) await walkEntry(entry, "", out);
    return out;
  }
  return Array.from(dataTransfer.files || []);
}

async function walkEntry(entry, prefix, out) {
  if (!entry) return;
  if (entry.isFile) {
    const file = await new Promise((resolve, reject) => entry.file(resolve, reject));
    out.push({ file, path: `${prefix}${entry.name}` });
    return;
  }
  if (entry.isDirectory) {
    const reader = entry.createReader();
    const nextPrefix = `${prefix}${entry.name}/`;
    while (true) {
      const batch = await new Promise((resolve, reject) => reader.readEntries(resolve, reject));
      if (!batch.length) break;
      for (const child of batch) await walkEntry(child, nextPrefix, out);
    }
  }
}

function bindDropzone() {
  const zone = $("dropzone");
  for (const eventName of ["dragenter", "dragover"]) {
    zone.addEventListener(eventName, (event) => {
      event.preventDefault();
      event.stopPropagation();
      if (eventName === "dragenter") dragDepth += 1;
      zone.classList.add("dragging");
    });
  }
  zone.addEventListener("dragleave", (event) => {
    event.preventDefault();
    dragDepth = Math.max(0, dragDepth - 1);
    if (!dragDepth) zone.classList.remove("dragging");
  });
  zone.addEventListener("drop", async (event) => {
    event.preventDefault();
    event.stopPropagation();
    dragDepth = 0;
    zone.classList.remove("dragging");
    try {
      const files = await filesFromDrop(event.dataTransfer);
      addFiles(files);
    } catch (err) {
      toast(t("web.toast.dropReadFailed", { message: err.message }), "error");
    }
  });
  zone.addEventListener("keydown", (event) => {
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      $("fileInput").click();
    }
  });
  for (const eventName of ["dragover", "drop"]) {
    document.addEventListener(eventName, (event) => {
      if (!zone.contains(event.target)) event.preventDefault();
    });
  }
}

/* ------------------------------------------------------------------ */
/* peers / settings / add device                                      */
/* ------------------------------------------------------------------ */

function selectPeer(id) {
  selectedPeerId = id;
  renderPeers();
  renderSendState();
  $("dropzone").scrollIntoView({ behavior: "smooth", block: "center" });
}

async function refreshPeer(id) {
  try {
    await api(`/api/peers/${encodeURIComponent(id)}/refresh`, { method: "POST" });
    toast(t("web.toast.peerRefreshed"), "success");
    await refresh();
  } catch (err) {
    toast(err.message, "error");
  }
}

async function removePeer(id) {
  const peer = state?.peers?.find((p) => p.id === id);
  if (!peer) return;
  if (!window.confirm(t("web.toast.removeConfirm", { alias: peer.alias }))) return;
  try {
    await api(`/api/peers/${encodeURIComponent(id)}`, { method: "DELETE" });
    if (selectedPeerId === id) selectedPeerId = null;
    toast(t("web.toast.peerRemoved"), "success");
    await refresh();
  } catch (err) {
    toast(err.message, "error");
  }
}

function openSettings() {
  if (!state) return;
  $("aliasInput").value = state.settings.alias;
  $("downloadDirInput").value = state.settings.downloadDir;
  $("autoAcceptInput").checked = Boolean(state.settings.autoAcceptTrusted);
  $("openFolderInput").checked = Boolean(state.settings.openFolderOnComplete);
  $("settingsAddress").textContent = `${state.device.localIp}:${state.device.port}`;
  $("settingsDeviceId").textContent = state.device.id;
  $("settingsFingerprint").textContent = state.device.fingerprintDisplay;
  $("settingsError").hidden = true;
  openModal("settingsModal");
}

async function saveSettings(event) {
  event.preventDefault();
  const error = $("settingsError");
  error.hidden = true;
  try {
    await api("/api/settings", {
      method: "PUT",
      body: {
        alias: $("aliasInput").value.trim(),
        downloadDir: $("downloadDirInput").value.trim(),
        autoAcceptTrusted: $("autoAcceptInput").checked,
        openFolderOnComplete: $("openFolderInput").checked,
      },
    });
    closeModal("settingsModal");
    toast(t("web.toast.settingsSaved"), "success");
    await refresh();
  } catch (err) {
    error.textContent = err.message;
    error.hidden = false;
  }
}

async function submitAddPeer(event) {
  event.preventDefault();
  const error = $("addPeerError");
  const input = $("peerAddressInput");
  const button = $("addPeerSubmit");
  error.hidden = true;
  button.disabled = true;
  button.querySelector("span").textContent = t("web.addPeer.connecting");
  try {
    const result = await api("/api/peers", { method: "POST", body: { address: input.value.trim() } });
    selectedPeerId = result.peer.id;
    closeModal("addPeerModal");
    input.value = "";
    toast(t("web.toast.addedPeer", { alias: result.peer.alias }), "success");
    await refresh();
  } catch (err) {
    error.textContent = err.message;
    error.hidden = false;
  } finally {
    button.disabled = false;
    button.querySelector("span").textContent = t("web.addPeer.submit");
  }
}

/* ------------------------------------------------------------------ */
/* modal / misc                                                       */
/* ------------------------------------------------------------------ */

function openModal(id) {
  $(id).hidden = false;
  document.body.classList.add("modal-open");
}

function closeModal(id) {
  $(id).hidden = true;
  syncModalClass();
  setTimeout(maybeShowIncoming, 120);
}

function syncModalClass() {
  const anyOpen = ["incomingModal", "settingsModal", "addPeerModal", "textModal"].some((key) => !$(key).hidden);
  document.body.classList.toggle("modal-open", anyOpen);
}

function bindEvents() {
  $("chooseFilesBtn").addEventListener("click", (event) => {
    event.stopPropagation();
    $("fileInput").click();
  });
  $("chooseFolderBtn").addEventListener("click", (event) => {
    event.stopPropagation();
    $("folderInput").click();
  });
  $("fileInput").addEventListener("change", (event) => {
    addFiles(event.target.files);
    event.target.value = "";
  });
  $("folderInput").addEventListener("change", (event) => {
    addFiles(event.target.files);
    event.target.value = "";
  });
  $("clearFilesBtn").addEventListener("click", () => {
    selectedFiles = [];
    renderFiles();
    renderSendState();
  });
  $("sendBtn").addEventListener("click", startSend);
  $("dropzone").addEventListener("click", (event) => {
    if (event.target.closest("button")) return;
    $("fileInput").click();
  });
  bindDropzone();

  $("addPeerBtn").addEventListener("click", () => {
    $("addPeerError").hidden = true;
    openModal("addPeerModal");
    setTimeout(() => $("peerAddressInput").focus(), 30);
  });
  $("addPeerForm").addEventListener("submit", submitAddPeer);
  $("langSelect").addEventListener("change", (event) => {
    setLang(event.target.value);
  });
  $("settingsBtn").addEventListener("click", openSettings);
  $("fingerprintBtn").addEventListener("click", openSettings);
  $("settingsForm").addEventListener("submit", saveSettings);
  $("copyFingerprintBtn").addEventListener("click", async () => {
    const text = $("settingsFingerprint").textContent;
    try {
      await copyText(text);
      toast(t("web.toast.fingerprintCopied"), "success");
    } catch {
      toast(t("web.common.copyFailed"), "error");
    }
  });

  $("acceptBtn").addEventListener("click", acceptIncoming);
  $("declineBtn").addEventListener("click", declineIncoming);
  $("laterBtn").addEventListener("click", () => closeIncoming(true));

  document.querySelectorAll("[data-send-mode]").forEach((button) => {
    button.addEventListener("click", () => setSendMode(button.dataset.sendMode));
  });
  $("textInput").addEventListener("input", () => {
    renderTextCounter();
    renderSendState();
  });
  $("copyTextBtn").addEventListener("click", async () => {
    const text = $("textModalBody").textContent;
    try {
      await copyText(text);
      toast(t("web.toast.textCopied"), "success");
    } catch {
      toast(t("web.common.copyFailed"), "error");
    }
  });
  $("refreshDiscoveryBtn").addEventListener("click", async () => {
    toast(t("web.toast.refreshing"), "warn");
    await refresh().catch(() => {});
  });

  // Help markers inside labels must not toggle their checkbox; a tap should only
  // reveal the tooltip (CSS :focus) and leave the setting untouched.
  document.querySelectorAll(".hint-dot").forEach((el) => {
    el.addEventListener("click", (event) => {
      if (event.target.closest("label")) {
        event.preventDefault();
        event.stopPropagation();
      }
      el.focus();
    });
  });

  document.querySelectorAll("[data-close]").forEach((button) => {
    button.addEventListener("click", () => closeModal(button.dataset.close));
  });
  document.querySelectorAll(".modal-backdrop").forEach((backdrop) => {
    backdrop.addEventListener("mousedown", (event) => {
      if (event.target === backdrop) {
        if (backdrop.id === "incomingModal") closeIncoming(true);
        else closeModal(backdrop.id);
      }
    });
  });
  document.addEventListener("keydown", (event) => {
    if (event.key === "Escape") {
      if (!$("incomingModal").hidden) closeIncoming(true);
      else if (!$("textModal").hidden) closeModal("textModal");
      else if (!$("addPeerModal").hidden) closeModal("addPeerModal");
      else if (!$("settingsModal").hidden) closeModal("settingsModal");
    }
  });

  $("peerList").addEventListener("click", (event) => {
    const action = event.target.closest("[data-peer-action]");
    if (action) {
      event.stopPropagation();
      if (action.dataset.peerAction === "refresh") refreshPeer(action.dataset.peerId);
      if (action.dataset.peerAction === "remove") removePeer(action.dataset.peerId);
      return;
    }
    const card = event.target.closest("[data-peer-id]");
    if (card) selectPeer(card.dataset.peerId);
  });
  $("peerList").addEventListener("keydown", (event) => {
    if (event.key !== "Enter" && event.key !== " ") return;
    const card = event.target.closest("[data-peer-id]");
    if (card) {
      event.preventDefault();
      selectPeer(card.dataset.peerId);
    }
  });

  $("fileList").addEventListener("click", (event) => {
    const button = event.target.closest("[data-file-remove]");
    if (button) removeFile(Number(button.dataset.fileRemove));
  });

  $("activeList").addEventListener("click", async (event) => {
    const button = event.target.closest("[data-transfer-action]");
    if (!button) return;
    const id = button.dataset.id;
    const action = button.dataset.transferAction;
    if (action === "review") {
      dismissedIncoming.delete(id);
      openIncoming(id);
    } else if (action === "cancel") {
      await cancelTransfer(id);
    } else if (action === "decline") {
      try {
        await api(`/api/incoming/${encodeURIComponent(id)}/decline`, { method: "POST" });
        toast(t("web.toast.declined"), "warn");
        await refresh();
      } catch (err) {
        toast(err.message, "error");
      }
    } else if (action === "open") {
      openFolder(id);
    } else if (action === "text") {
      await openTextModal(id);
    }
  });

  $("historyList").addEventListener("click", async (event) => {
    const button = event.target.closest("[data-history-action]");
    if (!button) return;
    if (button.dataset.historyAction === "text") await openTextModal(button.dataset.id);
    else if (button.dataset.historyAction === "open") openFolder(button.dataset.id);
    else await deleteHistory(button.dataset.id);
  });
}

async function openFolder(id) {
  try {
    await api(`/api/transfers/${encodeURIComponent(id)}/open`, { method: "POST" });
  } catch (err) {
    toast(err.message, "error");
  }
}

/** Shows a sent or received text message with a copy button. */
async function openTextModal(id) {
  const transfer = state?.transfers?.find((t) => t.id === id);
  if (!transfer) return;
  let text = null;
  if (transfer.direction === "incoming") {
    try {
      const result = await api(`/api/incoming/${encodeURIComponent(id)}/text`);
      text = result?.text ?? null;
    } catch (err) {
      toast(err.message, "error");
      return;
    }
  } else {
    text = loadSentText(id);
  }
  if (text == null) {
    toast(t("web.toast.textUnavailable"), "warn");
    return;
  }
  textModalTransferId = id;
  $("textModalMeta").textContent = `${transfer.peerAlias} · ${formatBytes(textByteLength(text))}`;
  // textContent, never innerHTML: the peer controls this string.
  $("textModalBody").textContent = text;
  $("textModal").hidden = false;
  syncModalClass();
  setTimeout(() => {
    try {
      $("textModal").querySelector(".modal")?.focus({ preventScroll: true });
    } catch {
      /* older WebViews reject the options object */
    }
  }, 30);
}

async function deleteHistory(id) {
  try {
    await api(`/api/transfers/${encodeURIComponent(id)}`, { method: "DELETE" });
    toast(t("web.toast.recordDeleted"), "success");
    await refresh();
  } catch (err) {
    toast(err.message, "error");
  }
}

function tick() {
  if (!state) return;
  renderTransfers();
}

function computeSpeed(transfer) {
  if (transfer.status !== "transferring" && transfer.status !== "accepted") return 0;
  const now = performance.now();
  const previous = speedSamples.get(transfer.id);
  if (!previous) {
    speedSamples.set(transfer.id, { at: now, bytes: transfer.transferred, speed: 0 });
    return 0;
  }
  const elapsed = (now - previous.at) / 1000;
  if (elapsed < 0.5) return previous.speed;
  const instant = Math.max(0, (transfer.transferred - previous.bytes) / elapsed);
  const speed = previous.speed ? previous.speed * 0.55 + instant * 0.45 : instant;
  speedSamples.set(transfer.id, { at: now, bytes: transfer.transferred, speed });
  return speed;
}

function toast(message, type = "success") {
  const stack = $("toastStack");
  const node = document.createElement("div");
  node.className = `toast ${type}`;
  node.textContent = message;
  stack.appendChild(node);
  setTimeout(() => {
    node.style.opacity = "0";
    node.style.transform = "translateY(5px)";
    node.style.transition = "opacity .2s, transform .2s";
    setTimeout(() => node.remove(), 220);
  }, 4200);
}

/* ------------------------------------------------------------------ */
/* helpers                                                            */
/* ------------------------------------------------------------------ */

function isActive(status) {
  return status === "pending" || status === "accepted" || status === "transferring";
}

function statusLabel(status) {
  const key = `web.status.${status}`;
  const label = t(key);
  return label === key ? status : label;
}

function esc(value) {
  return String(value ?? "").replace(/[&<>"']/g, (ch) => ({
    "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;",
  }[ch]));
}

function initial(name) {
  const trimmed = String(name || "?").trim();
  return trimmed ? Array.from(trimmed)[0].toUpperCase() : "?";
}

function extension(name) {
  const parts = String(name).split(".");
  if (parts.length < 2) return "FILE";
  const ext = parts.pop().slice(0, 4);
  return ext ? ext.toUpperCase() : "FILE";
}

function shortFingerprint(fingerprint) {
  if (!fingerprint) return "··";
  return `${fingerprint.slice(0, 4).toUpperCase()}…${fingerprint.slice(-4).toUpperCase()}`;
}

function groupFingerprint(fingerprint) {
  if (!fingerprint) return "—";
  return fingerprint.toUpperCase().match(/.{1,4}/g)?.join(":") || fingerprint;
}

function formatBytes(value) {
  const number = Number(value) || 0;
  if (number < 1024) return `${number} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let size = number;
  let unit = -1;
  do {
    size /= 1024;
    unit += 1;
  } while (size >= 1024 && unit < units.length - 1);
  return `${size >= 100 ? size.toFixed(0) : size >= 10 ? size.toFixed(1) : size.toFixed(2)} ${units[unit]}`;
}

function formatDuration(seconds) {
  const total = Math.max(0, Math.round(seconds || 0));
  if (total < 60) return t("web.duration.seconds", { count: total });
  const minutes = Math.floor(total / 60);
  const rest = total % 60;
  if (minutes < 60) return t("web.duration.minutes", { minutes, seconds: rest });
  return t("web.duration.hours", { hours: Math.floor(minutes / 60), minutes: minutes % 60 });
}

function formatDate(timestamp) {
  if (!timestamp) return "—";
  const date = new Date(timestamp);
  const now = new Date();
  const locale = LOCALE_TAG[lang] || "en-US";
  const sameDay = date.toDateString() === now.toDateString();
  if (sameDay) {
    return date.toLocaleTimeString(locale, { hour: "2-digit", minute: "2-digit", hour12: false });
  }
  return date.toLocaleDateString(locale, { month: "2-digit", day: "2-digit" });
}

function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

async function copyText(text) {
  if (navigator.clipboard && window.isSecureContext) {
    await navigator.clipboard.writeText(text);
    return;
  }
  const area = document.createElement("textarea");
  area.value = text;
  area.style.position = "fixed";
  area.style.opacity = "0";
  document.body.appendChild(area);
  area.select();
  const ok = document.execCommand("copy");
  area.remove();
  if (!ok) throw new Error("copy failed");
}
