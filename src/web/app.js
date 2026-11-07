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

const STATUS_LABELS = {
  pending: "等待确认",
  accepted: "已接受",
  transferring: "传输中",
  completed: "已完成",
  declined: "已拒绝",
  cancelled: "已取消",
  failed: "失败",
};

document.addEventListener("DOMContentLoaded", init);

async function init() {
  // `maxTouchPoints` alone also matches touchscreen laptops where dragging still
  // works, so require that the primary pointer is actually coarse.
  const coarsePointer = window.matchMedia("(pointer: coarse)").matches;
  const noHover = window.matchMedia("(hover: none)").matches;
  if (coarsePointer || (noHover && navigator.maxTouchPoints > 0)) {
    document.documentElement.classList.add("touch");
  }
  bindEvents();
  renderTextCounter();
  try {
    await refresh();
  } catch (err) {
    toast(`无法读取本地服务：${err.message}`, "error");
  }
  connectEvents();
  setInterval(tick, 1000);
  setInterval(() => {
    if (document.visibilityState === "visible") refresh().catch(() => {});
  }, 12000);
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
  if (!response.ok) {
    throw new Error(data?.error || `请求失败（HTTP ${response.status}）`);
  }
  return data;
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
  discovery.textContent = state.settings.discovery ? "设备发现已开启" : "设备发现已关闭";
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
           title="指纹 ${esc(peer.fingerprintDisplay)}">
        <span class="device-avatar ${avatarClass}">${esc(initial(peer.alias))}</span>
        <span class="peer-copy">
          <strong>${esc(peer.alias)}</strong>
          <small>${esc(peer.address)}</small>
        </span>
        <span class="peer-meta">
          <span class="peer-status ${peer.online ? "online" : ""}"><i></i>${peer.online ? "在线" : "离线"}</span>
          ${peer.trusted ? '<span class="trusted-mark">已信任</span>' : ""}
          <span class="peer-menu">
            <button type="button" data-peer-action="refresh" data-peer-id="${esc(peer.id)}" title="刷新状态">↻</button>
            <button type="button" data-peer-action="remove" data-peer-id="${esc(peer.id)}" title="移除设备并清除信任">×</button>
          </span>
        </span>
      </div>`;
  }).join("");

  const selected = peers.find((p) => p.id === selectedPeerId);
  const badge = $("sendTargetBadge");
  badge.textContent = selected ? `发送到 ${selected.alias}` : "未选择设备";
  badge.classList.toggle("ready", Boolean(selected));

  const target = $("selectedPeer");
  if (selected) {
    target.innerHTML = `<span class="selected-peer-name"><i></i>${esc(selected.alias)} <small>${esc(selected.address)}</small></span>`;
  } else {
    target.innerHTML = '<span class="selected-peer-empty">点击上方设备以选择接收方</span>';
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
  button.querySelector("span").textContent = busy ? "发送中…" : (sendMode === "text" ? "发送文本" : "发送");
}

function renderTextCounter() {
  const text = $("textInput").value;
  const bytes = textByteLength(text);
  const counter = $("textCounter");
  counter.textContent = `${text.length} 字 · ${formatBytes(bytes)}`;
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
  $("sendTitle").textContent = isText ? "发送文本" : "发送文件";
  if (isText) setTimeout(() => $("textInput").focus(), 20);
  renderTextCounter();
  renderSendState();
}

function renderFiles() {
  const hasFiles = selectedFiles.length > 0;
  $("selection").hidden = !hasFiles;
  $("fileSummary").textContent = hasFiles
    ? `已选择 ${selectedFiles.length} 个文件 · ${formatBytes(selectedFiles.reduce((sum, f) => sum + f.file.size, 0))}`
    : "已选择 0 个文件";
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
        <button class="file-remove" type="button" data-file-remove="${index}" aria-label="移除 ${esc(file.name)}">×</button>
      </li>`;
  }).join("");
}

function renderTransfers() {
  const transfers = (state.transfers || []).filter((t) => isActive(t.status));
  $("activeEmpty").hidden = transfers.length > 0;
  $("transferNote").textContent = transfers.length ? `${transfers.length} 个进行中` : "空闲";
  const list = $("activeList");
  list.innerHTML = transfers.map(transferCard).join("");

  if (!transfers.length) {
    for (const key of speedSamples.keys()) speedSamples.delete(key);
  }
}

function transferCard(t) {
  const incoming = t.direction === "incoming";
  const text = isTextTransfer(t);
  const percent = t.totalSize === 0
    ? (t.status === "completed" ? 100 : 0)
    : Math.max(0, Math.min(100, Math.round((t.transferred / t.totalSize) * 100)));
  const speed = computeSpeed(t);
  const eta = speed > 0 ? (t.totalSize - t.transferred) / speed : 0;
  const current = t.files.find((f) => f.transferred < f.size) || t.files[0];
  const pending = t.status === "pending";
  const canCancel = ["pending", "accepted", "transferring"].includes(t.status);

  let actions = "";
  if (incoming && pending) {
    actions = `<button class="pill-button accept" data-transfer-action="review" data-id="${esc(t.id)}">接收</button>
               <button class="pill-button danger" data-transfer-action="decline" data-id="${esc(t.id)}">拒绝</button>`;
  } else if (canCancel) {
    actions = `<button class="pill-button danger" data-transfer-action="cancel" data-id="${esc(t.id)}">取消</button>`;
  }
  if (text && t.status === "completed") {
    actions = `<button class="pill-button" data-transfer-action="text" data-id="${esc(t.id)}">查看文本</button>`;
    if (incoming && t.saveDir) {
      actions += `<button class="pill-button" data-transfer-action="open" data-id="${esc(t.id)}">打开文件夹</button>`;
    }
  } else if (incoming && t.status === "completed" && t.saveDir) {
    actions = `<button class="pill-button" data-transfer-action="open" data-id="${esc(t.id)}">打开文件夹</button>`;
  }

  return `
    <article class="transfer-card ${incoming ? "incoming" : "outgoing"} ${t.status}${text ? " is-text" : ""}">
      <div class="transfer-direction" aria-hidden="true">${text ? "¶" : (incoming ? "↓" : "↑")}</div>
      <div class="transfer-main">
        <div class="transfer-title">
          <strong>${incoming ? "来自" : "发送给"} ${esc(t.peerAlias)}</strong>
          <span class="status-text ${t.status}">${statusLabel(t.status)}</span>
        </div>
        <div class="transfer-sub">
          <span>${text ? "文本消息" : `${t.files.length} 个文件`}</span>
          <span class="dot-sep">·</span>
          <span>${formatBytes(t.totalSize)}</span>
          ${!text && current ? `<span class="dot-sep">·</span><span>${esc(current.name)}</span>` : ""}
          <span class="dot-sep">·</span>
          <span>${esc(t.peerAddress || t.peerAlias)}</span>
        </div>
        ${t.error ? `<div class="transfer-error">${esc(t.error)}</div>` : ""}
        <div class="progress-track"><div class="progress-fill" style="width:${percent}%"></div></div>
        <div class="progress-meta">
          <span>${percent}% · ${formatBytes(t.transferred)} / ${formatBytes(t.totalSize)}</span>
          <span>${speed > 0 ? `${formatBytes(speed)}/s · 剩余 ${formatDuration(eta)}` : statusLabel(t.status)}</span>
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
  $("historyList").innerHTML = transfers.map((t) => {
    const incoming = t.direction === "incoming";
    const text = isTextTransfer(t);
    const canPreview = text && t.status === "completed";
    const canOpen = incoming && t.status === "completed" && t.saveDir;
    const action = canPreview
      ? `<button class="history-action" type="button" title="查看文本"
                 data-history-action="text" data-id="${esc(t.id)}">≡</button>`
      : `<button class="history-action" type="button" title="${canOpen ? "打开文件夹" : "删除记录"}"
                 data-history-action="${canOpen ? "open" : "delete"}" data-id="${esc(t.id)}">${canOpen ? "↗" : "×"}</button>`;
    return `
      <div class="history-row">
        <span class="history-icon">${text ? "¶" : (incoming ? "↓" : "↑")}</span>
        <span class="history-main">
          <strong>${esc(t.peerAlias)} · ${text ? "文本消息" : `${t.files.length} 个文件`}</strong>
          <small><span class="status-text ${t.status}">${statusLabel(t.status)}</span> · ${incoming ? "接收" : "发送"}</small>
        </span>
        <span class="history-size">${formatBytes(t.totalSize)}</span>
        <span class="history-date">${formatDate(t.updatedAt)}</span>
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
          ? `「${transfer.peerAlias}」想发送一段文本`
          : `「${transfer.peerAlias}」想发送 ${transfer.files.length} 个文件`,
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
    ? `文本消息 · ${formatBytes(transfer.totalSize)}`
    : `${transfer.files.length} 个文件 · ${formatBytes(transfer.totalSize)}`;
  $("incomingAddress").textContent = transfer.peerAddress || "局域网设备";
  $("incomingVerb").textContent = text ? "想发送一段文本" : "想发送文件";
  $("acceptBtn").querySelector("span").textContent = text ? "接收文本" : "接收文件";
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
          <strong>文本消息</strong>
          <small>接收后可查看全文并复制，同时会存成 ${esc(transfer.files[0]?.name || "txt")}</small>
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
      ? `<li><span class="file-copy"><small>另有 ${transfer.files.length - files.length} 个文件…</small></span></li>`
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
    toast(trust ? "已接受；该设备已信任，之后将自动接收" : "已接受，正在接收文件", "success");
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
    toast("已拒绝本次传输", "warn");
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
  sendButton.querySelector("span").textContent = "准备中…";
  try {
    const result = await api("/api/outgoing", { method: "POST", body: payload });
    const transfer = result.transfer;
    selectedFiles = [];
    $("messageInput").value = "";
    $("fileInput").value = "";
    $("folderInput").value = "";
    renderFiles();
    renderSendState();
    toast(`已向 ${peer?.alias || transfer.peerAlias} 发起传输，等待对方确认`, "warn");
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
    toast(`文本超过 ${formatBytes(MAX_TEXT_BYTES)}，请改用文件发送`, "error");
    return;
  }
  const peer = state.peers.find((p) => p.id === selectedPeerId);
  const now = new Date();
  const pad = (value) => String(value).padStart(2, "0");
  const stamp = `${now.getFullYear()}${pad(now.getMonth() + 1)}${pad(now.getDate())}-${pad(now.getHours())}${pad(now.getMinutes())}${pad(now.getSeconds())}`;
  const name = `文本-${stamp}.txt`;

  const sendButton = $("sendBtn");
  sendButton.disabled = true;
  sendButton.querySelector("span").textContent = "准备中…";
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
    toast(`已向 ${peer?.alias || transfer.peerAlias} 发送文本，等待对方确认`, "warn");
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
    toast("文本已发送", "success");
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
        throw new Error(current?.error || "传输已被取消");
      }
      await api(`/api/outgoing/${encodeURIComponent(transferId)}/files/${index}`, {
        method: "PUT",
        body: files[index].file,
      });
      await refresh();
    }
    await api(`/api/outgoing/${encodeURIComponent(transferId)}/complete`, { method: "POST" });
    toast(`已发送 ${files.length} 个文件到 ${state?.transfers?.find((t) => t.id === transferId)?.peerAlias || "对方"}`, "success");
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
        throw new Error(transfer.error || `对方${statusLabel(transfer.status)}了传输`);
      }
    }
    await sleep(650);
    await refresh();
  }
  throw new Error("等待对方确认超时");
}

async function cancelTransfer(id) {
  const transfer = state?.transfers?.find((t) => t.id === id);
  if (!transfer) return;
  const label = transfer.direction === "incoming" ? "拒绝并取消接收" : "取消发送";
  if (!window.confirm(`${label}？`)) return;
  try {
    await api(`/api/transfers/${encodeURIComponent(id)}/cancel`, { method: "POST" });
    toast("已取消传输", "warn");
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
      toast("一次最多选择 4096 个文件", "warn");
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
      toast(`读取拖入内容失败：${err.message}`, "error");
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
    toast("设备状态已刷新", "success");
    await refresh();
  } catch (err) {
    toast(err.message, "error");
  }
}

async function removePeer(id) {
  const peer = state?.peers?.find((p) => p.id === id);
  if (!peer) return;
  if (!window.confirm(`从列表中移除「${peer.alias}」？`)) return;
  try {
    await api(`/api/peers/${encodeURIComponent(id)}`, { method: "DELETE" });
    if (selectedPeerId === id) selectedPeerId = null;
    toast("设备已移除", "success");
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
    toast("设置已保存", "success");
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
  button.querySelector("span").textContent = "正在连接…";
  try {
    const result = await api("/api/peers", { method: "POST", body: { address: input.value.trim() } });
    selectedPeerId = result.peer.id;
    closeModal("addPeerModal");
    input.value = "";
    toast(`已添加「${result.peer.alias}」`, "success");
    await refresh();
  } catch (err) {
    error.textContent = err.message;
    error.hidden = false;
  } finally {
    button.disabled = false;
    button.querySelector("span").textContent = "连接并添加";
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
  $("settingsBtn").addEventListener("click", openSettings);
  $("fingerprintBtn").addEventListener("click", openSettings);
  $("settingsForm").addEventListener("submit", saveSettings);
  $("copyFingerprintBtn").addEventListener("click", async () => {
    const text = $("settingsFingerprint").textContent;
    try {
      await copyText(text);
      toast("设备指纹已复制", "success");
    } catch {
      toast("复制失败，请手动选择复制", "error");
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
      toast("文本已复制", "success");
    } catch {
      toast("复制失败，请手动选择复制", "error");
    }
  });
  $("refreshDiscoveryBtn").addEventListener("click", async () => {
    toast("正在刷新设备列表…", "warn");
    await refresh().catch(() => {});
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
        toast("已拒绝本次传输", "warn");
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
    toast("文本内容已不可用", "warn");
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
    toast("记录已删除", "success");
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
  return STATUS_LABELS[status] || status;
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
  if (total < 60) return `${total} 秒`;
  const minutes = Math.floor(total / 60);
  const rest = total % 60;
  if (minutes < 60) return `${minutes} 分 ${rest} 秒`;
  return `${Math.floor(minutes / 60)} 小时 ${minutes % 60} 分`;
}

function formatDate(timestamp) {
  if (!timestamp) return "—";
  const date = new Date(timestamp);
  const now = new Date();
  const sameDay = date.toDateString() === now.toDateString();
  if (sameDay) {
    return date.toLocaleTimeString("zh-CN", { hour: "2-digit", minute: "2-digit", hour12: false });
  }
  return date.toLocaleDateString("zh-CN", { month: "2-digit", day: "2-digit" });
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
