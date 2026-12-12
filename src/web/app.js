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

const LANG_KEY = "lantoss:lang";
const LANGUAGES = ["zh", "en"];

const MESSAGES = {
  zh: {
    "app.title": "LanToss · 局域网快传",
    "app.description": "LanToss - 快速、安全、无需配置的局域网文件传输",
    "lang.switch": "切换语言",
    "brand.home": "LanToss 首页",
    "brand.tagline": "局域网快传",
    "brand.starting": "正在启动…",
    "device.fingerprintTitle": "查看设备指纹（ML-DSA-65 后量子身份）",
    "hero.title": "不走云端的<br><em>局域网快传</em>",
    "hero.desc": "同一 Wi-Fi 下自动发现设备，点对点加密直达。文件不经过任何服务器，速度只取决于你的局域网。",
    "hero.stat1Title": "后量子",
    "hero.stat1Desc": "TLS 1.3 加密",
    "hero.stat1TitleAttr": "后量子密码：X25519MLKEM768 密钥交换 + ML-DSA-65 身份签名",
    "hero.stat2Title": "零配置",
    "hero.stat2Desc": "组播自动发现",
    "hero.stat3Title": "无限制",
    "hero.stat3Desc": "大小与数量",
    "send.tabsAria": "发送类型",
    "send.tabFiles": "文件",
    "send.tabText": "文本",
    "send.filesTitle": "发送文件",
    "send.textTitle": "发送文本",
    "send.noTarget": "未选择设备",
    "send.target": "发送到 {alias}",
    "send.selectPeerHint": "点击设备以选择接收方",
    "send.send": "发送",
    "send.sending": "发送中…",
    "send.preparing": "准备中…",
    "drop.aria": "拖入文件或文件夹，或点击选择",
    "drop.titleMouse": "拖入文件或文件夹",
    "drop.titleTouch": "选择要发送的文件",
    "drop.hintMouse": "或从下面选择，支持整个目录",
    "drop.chooseFiles": "选择文件",
    "drop.chooseFolder": "选择文件夹",
    "files.none": "已选择 0 个文件",
    "files.summary": "已选择 {count} 个文件 · {size}",
    "files.clear": "清空",
    "files.remove": "移除 {name}",
    "message.placeholder": "附一句话（可选）",
    "text.placeholder": "粘贴或输入要发送的文本…",
    "text.limit": "上限 128 KB，接收方会存成 .txt",
    "text.counter": "{count} 字 · {size}",
    "text.fileName": "文本-{stamp}.txt",
    "nearby.title": "附近设备",
    "nearby.add": "手动添加",
    "nearby.emptyTitle": "正在搜索附近设备",
    "nearby.emptyDesc": "确保对方也打开了 LanToss，并连接同一个局域网。",
    "nearby.refresh": "刷新列表",
    "peer.fingerprintTitle": "指纹 {fingerprint}",
    "peer.online": "在线",
    "peer.offline": "离线",
    "peer.trusted": "已信任",
    "peer.refreshTitle": "刷新状态",
    "peer.removeTitle": "移除设备并清除信任",
    "transfers.title": "传输任务",
    "transfers.idle": "空闲",
    "transfers.active": "{count} 个进行中",
    "transfers.emptyTitle": "暂无进行中的传输",
    "transfers.emptyDesc": "选择文件和设备后，传输会出现在这里。",
    "history.title": "最近记录",
    "history.localOnly": "只保存在本机",
    "history.emptyTitle": "还没有传输记录",
    "history.textMessage": "文本消息",
    "history.files": "{count} 个文件",
    "history.viewText": "查看文本",
    "history.openFolder": "打开文件夹",
    "history.delete": "删除记录",
    "history.received": "接收",
    "history.sent": "发送",
    "transfer.accept": "接收",
    "transfer.decline": "拒绝",
    "transfer.cancel": "取消",
    "transfer.viewText": "查看文本",
    "transfer.openFolder": "打开文件夹",
    "transfer.from": "来自",
    "transfer.to": "发送给",
    "transfer.textMessage": "文本消息",
    "transfer.files": "{count} 个文件",
    "transfer.eta": "{speed}/s · 剩余 {time}",
    "incoming.verbText": "想发送一段文本",
    "incoming.verbFiles": "想发送文件",
    "incoming.summaryText": "文本消息 · {size}",
    "incoming.summaryFiles": "{count} 个文件 · {size}",
    "incoming.lanDevice": "局域网设备",
    "incoming.acceptText": "接收文本",
    "incoming.acceptFiles": "接收文件",
    "incoming.textTitle": "文本消息",
    "incoming.textHint": "接收后可查看全文并复制，同时会存成 {name}",
    "incoming.more": "另有 {count} 个文件…",
    "incoming.wantsText": "「{alias}」想发送一段文本",
    "incoming.wantsFiles": "「{alias}」想发送 {count} 个文件",
    "incoming.dismiss": "稍后处理",
    "incoming.trust": "信任此设备，之后自动接收",
    "incoming.fingerprint": "设备指纹",
    "incoming.decline": "拒绝",
    "incoming.accept": "接收文件",
    "addPeer.title": "手动添加设备",
    "addPeer.desc": "如果自动发现被防火墙拦截，可以直接输入对方界面顶部显示的地址。",
    "addPeer.address": "设备地址",
    "addPeer.addressPlaceholder": "192.168.1.23 或 192.168.1.23:53317",
    "addPeer.submit": "连接并添加",
    "addPeer.connecting": "正在连接…",
    "settings.title": "设置",
    "settings.alias": "本机名称",
    "settings.downloadDir": "接收文件保存到",
    "settings.autoAccept": "自动接收受信任设备",
    "settings.autoAcceptHint": "仅对已信任的证书指纹生效",
    "settings.openFolder": "接收完成后打开文件夹",
    "settings.openFolderHint": "仅在接收端生效",
    "settings.save": "保存设置",
    "settings.address": "本机地址",
    "settings.deviceId": "设备 ID",
    "settings.fingerprint": "身份指纹",
    "settings.copy": "复制",
    "settings.fingerprintNote": "双方首次连接会固定此指纹；指纹变化时将拒绝连接。",
    "settings.pqBadge": "后量子",
    "settings.pqTitle": "传输已启用后量子加密",
    "settings.pqDesc": "TLS 1.3 · X25519MLKEM768 · ML-DSA-65",
    "textModal.title": "文本消息",
    "textModal.copy": "复制文本",
    "common.close": "关闭",
    "common.peer": "对方",
    "common.copyFailed": "复制失败，请手动选择复制",
    "toast.serviceError": "无法读取本地服务：{message}",
    "toast.requestFailed": "请求失败（HTTP {status}）",
    "toast.discoveryOn": "设备发现已开启",
    "toast.discoveryOff": "设备发现已关闭",
    "toast.acceptedTrusted": "已接受；该设备已信任，之后将自动接收",
    "toast.accepted": "已接受，正在接收文件",
    "toast.declined": "已拒绝本次传输",
    "toast.cancelled": "已取消传输",
    "toast.initiated": "已向 {alias} 发起传输，等待对方确认",
    "toast.textInitiated": "已向 {alias} 发送文本，等待对方确认",
    "toast.sentFiles": "已发送 {count} 个文件到 {alias}",
    "toast.sentText": "文本已发送",
    "toast.textTooLarge": "文本超过 {size}，请改用文件发送",
    "toast.waitTimeout": "等待对方确认超时",
    "toast.peerEnded": "对方{status}了传输",
    "toast.transferCancelled": "传输已被取消",
    "toast.maxFiles": "一次最多选择 4096 个文件",
    "toast.dropReadFailed": "读取拖入内容失败：{message}",
    "toast.peerRefreshed": "设备状态已刷新",
    "toast.removeConfirm": "从列表中移除「{alias}」？",
    "toast.peerRemoved": "设备已移除",
    "toast.settingsSaved": "设置已保存",
    "toast.addedPeer": "已添加「{alias}」",
    "toast.fingerprintCopied": "设备指纹已复制",
    "toast.textCopied": "文本已复制",
    "toast.refreshing": "正在刷新设备列表…",
    "toast.textUnavailable": "文本内容已不可用",
    "toast.recordDeleted": "记录已删除",
    "confirm.cancelIncoming": "拒绝并取消接收？",
    "confirm.cancelOutgoing": "取消发送？",
    "status.pending": "等待确认",
    "status.accepted": "已接受",
    "status.transferring": "传输中",
    "status.completed": "已完成",
    "status.declined": "已拒绝",
    "status.cancelled": "已取消",
    "status.failed": "失败",
    "footer.powered": "· Rust 驱动",
    "footer.private": "文件仅在你与对方之间传输",
    "duration.seconds": "{count} 秒",
    "duration.minutes": "{minutes} 分 {seconds} 秒",
    "duration.hours": "{hours} 小时 {minutes} 分",
  },
  en: {
    "app.title": "LanToss · LAN Transfer",
    "app.description": "LanToss - fast, secure, zero-config LAN file transfer",
    "lang.switch": "Switch language",
    "brand.home": "LanToss home",
    "brand.tagline": "LAN Transfer",
    "brand.starting": "Starting…",
    "device.fingerprintTitle": "View device fingerprint (ML-DSA-65 post-quantum identity)",
    "hero.title": "Direct transfers,<br><em>never through the cloud</em>",
    "hero.desc": "Devices on the same Wi-Fi find each other automatically and transfer over an encrypted peer-to-peer link. No server in the middle — speed is limited only by your local network.",
    "hero.stat1Title": "Post-quantum",
    "hero.stat1Desc": "TLS 1.3 encrypted",
    "hero.stat1TitleAttr": "Post-quantum crypto: X25519MLKEM768 key exchange + ML-DSA-65 identity signatures",
    "hero.stat2Title": "Zero config",
    "hero.stat2Desc": "Multicast discovery",
    "hero.stat3Title": "No limits",
    "hero.stat3Desc": "Size or count",
    "send.tabsAria": "Transfer type",
    "send.tabFiles": "Files",
    "send.tabText": "Text",
    "send.filesTitle": "Send files",
    "send.textTitle": "Send text",
    "send.noTarget": "No device selected",
    "send.target": "Send to {alias}",
    "send.selectPeerHint": "Select a device as the receiver",
    "send.send": "Send",
    "send.sending": "Sending…",
    "send.preparing": "Preparing…",
    "drop.aria": "Drag files or folders here, or click to choose",
    "drop.titleMouse": "Drop files or folders",
    "drop.titleTouch": "Choose files to send",
    "drop.hintMouse": "Or pick below — whole folders are supported",
    "drop.chooseFiles": "Choose files",
    "drop.chooseFolder": "Choose folder",
    "files.none": "No files selected",
    "files.summary": "{count} files selected · {size}",
    "files.clear": "Clear",
    "files.remove": "Remove {name}",
    "message.placeholder": "Add a message (optional)",
    "text.placeholder": "Paste or type the text to send…",
    "text.limit": "Up to 128 KB; the receiver saves it as .txt",
    "text.counter": "{count} chars · {size}",
    "text.fileName": "Text-{stamp}.txt",
    "nearby.title": "Nearby devices",
    "nearby.add": "Add manually",
    "nearby.emptyTitle": "Searching for nearby devices",
    "nearby.emptyDesc": "Make sure the other device is running LanToss on the same network.",
    "nearby.refresh": "Refresh",
    "peer.fingerprintTitle": "Fingerprint {fingerprint}",
    "peer.online": "Online",
    "peer.offline": "Offline",
    "peer.trusted": "Trusted",
    "peer.refreshTitle": "Refresh status",
    "peer.removeTitle": "Remove device and trust",
    "transfers.title": "Transfers",
    "transfers.idle": "Idle",
    "transfers.active": "{count} in progress",
    "transfers.emptyTitle": "No transfers in progress",
    "transfers.emptyDesc": "Pick files and a device; transfers will appear here.",
    "history.title": "Recent",
    "history.localOnly": "Stored on this device only",
    "history.emptyTitle": "No transfer history yet",
    "history.textMessage": "Text message",
    "history.files": "{count} files",
    "history.viewText": "View text",
    "history.openFolder": "Open folder",
    "history.delete": "Delete record",
    "history.received": "Received",
    "history.sent": "Sent",
    "transfer.accept": "Receive",
    "transfer.decline": "Decline",
    "transfer.cancel": "Cancel",
    "transfer.viewText": "View text",
    "transfer.openFolder": "Open folder",
    "transfer.from": "From",
    "transfer.to": "To",
    "transfer.textMessage": "Text message",
    "transfer.files": "{count} files",
    "transfer.eta": "{speed}/s · {time} left",
    "incoming.verbText": "wants to send text",
    "incoming.verbFiles": "wants to send files",
    "incoming.summaryText": "Text message · {size}",
    "incoming.summaryFiles": "{count} files · {size}",
    "incoming.lanDevice": "LAN device",
    "incoming.acceptText": "Receive text",
    "incoming.acceptFiles": "Receive files",
    "incoming.textTitle": "Text message",
    "incoming.textHint": "You can read and copy it after accepting; it is also saved as {name}",
    "incoming.more": "{count} more files…",
    "incoming.wantsText": "{alias} wants to send text",
    "incoming.wantsFiles": "{alias} wants to send {count} files",
    "incoming.dismiss": "Decide later",
    "incoming.trust": "Trust this device and auto-accept from now on",
    "incoming.fingerprint": "Device fingerprint",
    "incoming.decline": "Decline",
    "incoming.accept": "Receive files",
    "addPeer.title": "Add device manually",
    "addPeer.desc": "If multicast discovery is blocked by a firewall, enter the address shown at the top of the other device's UI.",
    "addPeer.address": "Device address",
    "addPeer.addressPlaceholder": "192.168.1.23 or 192.168.1.23:53317",
    "addPeer.submit": "Connect and add",
    "addPeer.connecting": "Connecting…",
    "settings.title": "Settings",
    "settings.alias": "Device name",
    "settings.downloadDir": "Save received files to",
    "settings.autoAccept": "Auto-accept trusted devices",
    "settings.autoAcceptHint": "Only applies to pinned certificate fingerprints",
    "settings.openFolder": "Open the folder when a transfer completes",
    "settings.openFolderHint": "Receiver side only",
    "settings.save": "Save settings",
    "settings.address": "Local address",
    "settings.deviceId": "Device ID",
    "settings.fingerprint": "Identity fingerprint",
    "settings.copy": "Copy",
    "settings.fingerprintNote": "The fingerprint is pinned on first contact; a changed fingerprint is rejected.",
    "settings.pqBadge": "Post-quantum",
    "settings.pqTitle": "Post-quantum transport enabled",
    "settings.pqDesc": "TLS 1.3 · X25519MLKEM768 · ML-DSA-65",
    "textModal.title": "Text message",
    "textModal.copy": "Copy text",
    "common.close": "Close",
    "common.peer": "the other device",
    "common.copyFailed": "Copy failed — select and copy manually",
    "toast.serviceError": "Cannot reach the local service: {message}",
    "toast.requestFailed": "Request failed (HTTP {status})",
    "toast.discoveryOn": "Device discovery on",
    "toast.discoveryOff": "Device discovery off",
    "toast.acceptedTrusted": "Accepted; this device is now trusted and will be auto-accepted",
    "toast.accepted": "Accepted — receiving files",
    "toast.declined": "Transfer declined",
    "toast.cancelled": "Transfer cancelled",
    "toast.initiated": "Transfer to {alias} started; waiting for confirmation",
    "toast.textInitiated": "Text sent to {alias}; waiting for confirmation",
    "toast.sentFiles": "Sent {count} files to {alias}",
    "toast.sentText": "Text sent",
    "toast.textTooLarge": "Text exceeds {size}; send it as a file instead",
    "toast.waitTimeout": "Timed out waiting for the other device",
    "toast.peerEnded": "The other device ended the transfer ({status})",
    "toast.transferCancelled": "The transfer was cancelled",
    "toast.maxFiles": "You can select at most 4096 files at once",
    "toast.dropReadFailed": "Could not read the dropped content: {message}",
    "toast.peerRefreshed": "Device status refreshed",
    "toast.removeConfirm": "Remove \"{alias}\" from the list?",
    "toast.peerRemoved": "Device removed",
    "toast.settingsSaved": "Settings saved",
    "toast.addedPeer": "Added \"{alias}\"",
    "toast.fingerprintCopied": "Device fingerprint copied",
    "toast.textCopied": "Text copied",
    "toast.refreshing": "Refreshing device list…",
    "toast.textUnavailable": "The text is no longer available",
    "toast.recordDeleted": "Record deleted",
    "confirm.cancelIncoming": "Decline and cancel receiving?",
    "confirm.cancelOutgoing": "Cancel sending?",
    "status.pending": "Waiting for confirmation",
    "status.accepted": "Accepted",
    "status.transferring": "Transferring",
    "status.completed": "Completed",
    "status.declined": "Declined",
    "status.cancelled": "Cancelled",
    "status.failed": "Failed",
    "footer.powered": "· Powered by Rust",
    "footer.private": "Files travel only between you and the receiver",
    "duration.seconds": "{count}s",
    "duration.minutes": "{minutes}m {seconds}s",
    "duration.hours": "{hours}h {minutes}m",
  },
};

function detectLanguage() {
  try {
    const stored = localStorage.getItem(LANG_KEY);
    if (LANGUAGES.includes(stored)) return stored;
  } catch {
    /* storage disabled: fall back to the browser language */
  }
  const tags = navigator.languages?.length ? navigator.languages : [navigator.language || ""];
  return tags.some((tag) => /^zh/i.test(tag)) ? "zh" : "en";
}

let lang = detectLanguage();

/** Looks up a UI string, replacing `{name}` placeholders from `vars`. */
function t(key, vars) {
  const table = MESSAGES[lang] || MESSAGES.zh;
  let text = table[key] ?? MESSAGES.zh[key] ?? key;
  if (vars) {
    text = text.replace(/\{(\w+)\}/g, (match, name) =>
      Object.prototype.hasOwnProperty.call(vars, name) ? String(vars[name]) : match);
  }
  return text;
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
    toast(t("toast.serviceError", { message: err.message }), "error");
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
    throw new Error(data?.error || t("toast.requestFailed", { status: response.status }));
  }
  return data;
}

/** Applies translation attributes and refreshes any rendered content. */
function applyLanguage() {
  document.documentElement.lang = lang === "zh" ? "zh-CN" : "en";
  document.title = t("app.title");
  $("pageTitle").textContent = t("app.title");
  $("metaDescription")?.setAttribute("content", t("app.description"));
  document.querySelectorAll("[data-i18n]").forEach((el) => {
    el.textContent = t(el.dataset.i18n);
  });
  document.querySelectorAll("[data-i18n-html]").forEach((el) => {
    el.innerHTML = t(el.dataset.i18nHtml);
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
  $("langLabel").textContent = lang === "zh" ? "EN" : "中文";
  $("langBtn").title = t("lang.switch");
  $("langBtn").setAttribute("aria-label", t("lang.switch"));
  $("sendTitle").textContent = sendMode === "text" ? t("send.textTitle") : t("send.filesTitle");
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
  discovery.textContent = state.settings.discovery ? t("toast.discoveryOn") : t("toast.discoveryOff");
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
           title="${esc(t("peer.fingerprintTitle", { fingerprint: peer.fingerprintDisplay }))}">
        <span class="device-avatar ${avatarClass}">${esc(initial(peer.alias))}</span>
        <span class="peer-copy">
          <strong>${esc(peer.alias)}</strong>
          <small>${esc(peer.address)}</small>
        </span>
        <span class="peer-meta">
          <span class="peer-status ${peer.online ? "online" : ""}"><i></i>${peer.online ? t("peer.online") : t("peer.offline")}</span>
          ${peer.trusted ? `<span class="trusted-mark">${t("peer.trusted")}</span>` : ""}
          <span class="peer-menu">
            <button type="button" data-peer-action="refresh" data-peer-id="${esc(peer.id)}" title="${t("peer.refreshTitle")}">↻</button>
            <button type="button" data-peer-action="remove" data-peer-id="${esc(peer.id)}" title="${t("peer.removeTitle")}">×</button>
          </span>
        </span>
      </div>`;
  }).join("");

  const selected = peers.find((p) => p.id === selectedPeerId);
  const badge = $("sendTargetBadge");
  badge.textContent = selected ? t("send.target", { alias: selected.alias }) : t("send.noTarget");
  badge.classList.toggle("ready", Boolean(selected));

  const target = $("selectedPeer");
  if (selected) {
    target.innerHTML = `<span class="selected-peer-name"><i></i>${esc(selected.alias)} <small>${esc(selected.address)}</small></span>`;
  } else {
    target.innerHTML = `<span class="selected-peer-empty">${t("send.selectPeerHint")}</span>`;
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
    ? t("send.sending")
    : (sendMode === "text" ? t("send.textTitle") : t("send.send"));
}

function renderTextCounter() {
  const text = $("textInput").value;
  const bytes = textByteLength(text);
  const counter = $("textCounter");
  counter.textContent = t("text.counter", { count: text.length, size: formatBytes(bytes) });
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
  $("sendTitle").textContent = isText ? t("send.textTitle") : t("send.filesTitle");
  if (isText) setTimeout(() => $("textInput").focus(), 20);
  renderTextCounter();
  renderSendState();
}

function renderFiles() {
  const hasFiles = selectedFiles.length > 0;
  $("selection").hidden = !hasFiles;
  $("fileSummary").textContent = hasFiles
    ? t("files.summary", {
      count: selectedFiles.length,
      size: formatBytes(selectedFiles.reduce((sum, f) => sum + f.file.size, 0)),
    })
    : t("files.none");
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
        <button class="file-remove" type="button" data-file-remove="${index}" aria-label="${esc(t("files.remove", { name: file.name }))}">×</button>
      </li>`;
  }).join("");
}

function renderTransfers() {
  const transfers = (state.transfers || []).filter((t) => isActive(t.status));
  $("activeEmpty").hidden = transfers.length > 0;
  $("transferNote").textContent = transfers.length
    ? t("transfers.active", { count: transfers.length })
    : t("transfers.idle");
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
    actions = `<button class="pill-button accept" data-transfer-action="review" data-id="${esc(transfer.id)}">${t("transfer.accept")}</button>
               <button class="pill-button danger" data-transfer-action="decline" data-id="${esc(transfer.id)}">${t("transfer.decline")}</button>`;
  } else if (canCancel) {
    actions = `<button class="pill-button danger" data-transfer-action="cancel" data-id="${esc(transfer.id)}">${t("transfer.cancel")}</button>`;
  }
  if (text && transfer.status === "completed") {
    actions = `<button class="pill-button" data-transfer-action="text" data-id="${esc(transfer.id)}">${t("transfer.viewText")}</button>`;
    if (incoming && transfer.saveDir) {
      actions += `<button class="pill-button" data-transfer-action="open" data-id="${esc(transfer.id)}">${t("transfer.openFolder")}</button>`;
    }
  } else if (incoming && transfer.status === "completed" && transfer.saveDir) {
    actions = `<button class="pill-button" data-transfer-action="open" data-id="${esc(transfer.id)}">${t("transfer.openFolder")}</button>`;
  }

  return `
    <article class="transfer-card ${incoming ? "incoming" : "outgoing"} ${transfer.status}${text ? " is-text" : ""}">
      <div class="transfer-direction" aria-hidden="true">${text ? "¶" : (incoming ? "↓" : "↑")}</div>
      <div class="transfer-main">
        <div class="transfer-title">
          <strong>${incoming ? t("transfer.from") : t("transfer.to")} ${esc(transfer.peerAlias)}</strong>
          <span class="status-text ${transfer.status}">${statusLabel(transfer.status)}</span>
        </div>
        <div class="transfer-sub">
          <span>${text ? t("transfer.textMessage") : t("transfer.files", { count: transfer.files.length })}</span>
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
            ? t("transfer.eta", { speed: formatBytes(speed), time: formatDuration(eta) })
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
      ? `<button class="history-action" type="button" title="${t("history.viewText")}"
                 data-history-action="text" data-id="${esc(transfer.id)}">≡</button>`
      : `<button class="history-action" type="button" title="${canOpen ? t("history.openFolder") : t("history.delete")}"
                 data-history-action="${canOpen ? "open" : "delete"}" data-id="${esc(transfer.id)}">${canOpen ? "↗" : "×"}</button>`;
    return `
      <div class="history-row">
        <span class="history-icon">${text ? "¶" : (incoming ? "↓" : "↑")}</span>
        <span class="history-main">
          <strong>${esc(transfer.peerAlias)} · ${text ? t("history.textMessage") : t("history.files", { count: transfer.files.length })}</strong>
          <small><span class="status-text ${transfer.status}">${statusLabel(transfer.status)}</span> · ${incoming ? t("history.received") : t("history.sent")}</small>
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
          ? t("incoming.wantsText", { alias: transfer.peerAlias })
          : t("incoming.wantsFiles", { alias: transfer.peerAlias, count: transfer.files.length }),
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
    ? t("incoming.summaryText", { size: formatBytes(transfer.totalSize) })
    : t("incoming.summaryFiles", { count: transfer.files.length, size: formatBytes(transfer.totalSize) });
  $("incomingAddress").textContent = transfer.peerAddress || t("incoming.lanDevice");
  $("incomingVerb").textContent = text ? t("incoming.verbText") : t("incoming.verbFiles");
  $("acceptBtn").querySelector("span").textContent = text ? t("incoming.acceptText") : t("incoming.acceptFiles");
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
          <strong>${t("incoming.textTitle")}</strong>
          <small>${esc(t("incoming.textHint", { name: transfer.files[0]?.name || "txt" }))}</small>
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
      ? `<li><span class="file-copy"><small>${t("incoming.more", { count: transfer.files.length - files.length })}</small></span></li>`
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
    toast(trust ? t("toast.acceptedTrusted") : t("toast.accepted"), "success");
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
    toast(t("toast.declined"), "warn");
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
  sendButton.querySelector("span").textContent = t("send.preparing");
  try {
    const result = await api("/api/outgoing", { method: "POST", body: payload });
    const transfer = result.transfer;
    selectedFiles = [];
    $("messageInput").value = "";
    $("fileInput").value = "";
    $("folderInput").value = "";
    renderFiles();
    renderSendState();
    toast(t("toast.initiated", { alias: peer?.alias || transfer.peerAlias }), "warn");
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
    toast(t("toast.textTooLarge", { size: formatBytes(MAX_TEXT_BYTES) }), "error");
    return;
  }
  const peer = state.peers.find((p) => p.id === selectedPeerId);
  const now = new Date();
  const pad = (value) => String(value).padStart(2, "0");
  const stamp = `${now.getFullYear()}${pad(now.getMonth() + 1)}${pad(now.getDate())}-${pad(now.getHours())}${pad(now.getMinutes())}${pad(now.getSeconds())}`;
  const name = t("text.fileName", { stamp });

  const sendButton = $("sendBtn");
  sendButton.disabled = true;
  sendButton.querySelector("span").textContent = t("send.preparing");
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
    toast(t("toast.textInitiated", { alias: peer?.alias || transfer.peerAlias }), "warn");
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
    toast(t("toast.sentText"), "success");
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
        throw new Error(current?.error || t("toast.transferCancelled"));
      }
      await api(`/api/outgoing/${encodeURIComponent(transferId)}/files/${index}`, {
        method: "PUT",
        body: files[index].file,
      });
      await refresh();
    }
    await api(`/api/outgoing/${encodeURIComponent(transferId)}/complete`, { method: "POST" });
    toast(t("toast.sentFiles", {
      count: files.length,
      alias: state?.transfers?.find((item) => item.id === transferId)?.peerAlias || t("common.peer"),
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
        throw new Error(transfer.error || t("toast.peerEnded", { status: statusLabel(transfer.status) }));
      }
    }
    await sleep(650);
    await refresh();
  }
  throw new Error(t("toast.waitTimeout"));
}

async function cancelTransfer(id) {
  const transfer = state?.transfers?.find((t) => t.id === id);
  if (!transfer) return;
  const confirmKey = transfer.direction === "incoming" ? "confirm.cancelIncoming" : "confirm.cancelOutgoing";
  if (!window.confirm(t(confirmKey))) return;
  try {
    await api(`/api/transfers/${encodeURIComponent(id)}/cancel`, { method: "POST" });
    toast(t("toast.cancelled"), "warn");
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
      toast(t("toast.maxFiles"), "warn");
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
      toast(t("toast.dropReadFailed", { message: err.message }), "error");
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
    toast(t("toast.peerRefreshed"), "success");
    await refresh();
  } catch (err) {
    toast(err.message, "error");
  }
}

async function removePeer(id) {
  const peer = state?.peers?.find((p) => p.id === id);
  if (!peer) return;
  if (!window.confirm(t("toast.removeConfirm", { alias: peer.alias }))) return;
  try {
    await api(`/api/peers/${encodeURIComponent(id)}`, { method: "DELETE" });
    if (selectedPeerId === id) selectedPeerId = null;
    toast(t("toast.peerRemoved"), "success");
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
    toast(t("toast.settingsSaved"), "success");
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
  button.querySelector("span").textContent = t("addPeer.connecting");
  try {
    const result = await api("/api/peers", { method: "POST", body: { address: input.value.trim() } });
    selectedPeerId = result.peer.id;
    closeModal("addPeerModal");
    input.value = "";
    toast(t("toast.addedPeer", { alias: result.peer.alias }), "success");
    await refresh();
  } catch (err) {
    error.textContent = err.message;
    error.hidden = false;
  } finally {
    button.disabled = false;
    button.querySelector("span").textContent = t("addPeer.submit");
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
  $("langBtn").addEventListener("click", () => {
    lang = lang === "zh" ? "en" : "zh";
    try {
      localStorage.setItem(LANG_KEY, lang);
    } catch {
      /* storage disabled: the choice lasts for this page only */
    }
    applyLanguage();
  });
  $("settingsBtn").addEventListener("click", openSettings);
  $("fingerprintBtn").addEventListener("click", openSettings);
  $("settingsForm").addEventListener("submit", saveSettings);
  $("copyFingerprintBtn").addEventListener("click", async () => {
    const text = $("settingsFingerprint").textContent;
    try {
      await copyText(text);
      toast(t("toast.fingerprintCopied"), "success");
    } catch {
      toast(t("common.copyFailed"), "error");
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
      toast(t("toast.textCopied"), "success");
    } catch {
      toast(t("common.copyFailed"), "error");
    }
  });
  $("refreshDiscoveryBtn").addEventListener("click", async () => {
    toast(t("toast.refreshing"), "warn");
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
        toast(t("toast.declined"), "warn");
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
    toast(t("toast.textUnavailable"), "warn");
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
    toast(t("toast.recordDeleted"), "success");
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
  const key = `status.${status}`;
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
  if (total < 60) return t("duration.seconds", { count: total });
  const minutes = Math.floor(total / 60);
  const rest = total % 60;
  if (minutes < 60) return t("duration.minutes", { minutes, seconds: rest });
  return t("duration.hours", { hours: Math.floor(minutes / 60), minutes: minutes % 60 });
}

function formatDate(timestamp) {
  if (!timestamp) return "—";
  const date = new Date(timestamp);
  const now = new Date();
  const locale = lang === "zh" ? "zh-CN" : "en-US";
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
