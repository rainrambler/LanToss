# 点对点文本发送：可行性分析

> 目标：像 LANDrop 那样，选中对方 → 粘贴一段文字 → 对方直接看到内容并能一键复制，
> 不必先存成文件再去打开。
>
> 结论：**可行，风险低，与现有协议完全兼容**。核心改动只在"给文件条目加一个类型标记"，
> 发送侧连新接口都不需要；收发两条链路都能复用现有的流式上传。
>
> **状态：已实现**（内核 + Web UI + 桌面原生 egui 界面 + 测试 + 文档）。实现与本文的差异见文末「实现记录」。

---

## 1. 现状：离"发文本"只差一层界面

现有实现里已经有三块可以直接用的基础：

| 现有能力 | 位置 | 对文本发送的意义 |
| --- | --- | --- |
| 传输请求里的 `message` 字段 | [`model.rs:40`](../src/model.rs#L40) | 只能附在文件传输上，500 字上限，不能独立发送 |
| 本地 API 的 `PUT /api/outgoing/{id}/files/{index}` **直接把请求体转发给对端** | [`http.rs:575`](../src/http.rs#L575) | 文本不必先落盘：浏览器把 `Blob` 塞进请求体即可 |
| 接收端按声明长度校验、写 `.lantoss-part`、校验 SHA-256 | [`http.rs:365`](../src/http.rs#L365) | 文本可以走同一条"可靠投递"路径 |

限制在于两处硬约束：

1. `prepare_files` 对空文件列表直接报错（[`state.rs:505`](../src/state.rs#L505)），
   所以"只发文本、不带文件"这种请求现在会被**双方同时拒绝**。
2. `FileMeta` 只有 `name / relativePath / size / mime`，接收方无法区分"一个 .txt 文件"
   和"一段文本消息"，界面只能按文件展示。

另外两个有利事实：

- 所有结构体都**没有** `deny_unknown_fields`，旧版本收到多出来的字段会安静忽略——
  这意味着新增字段不会破坏与旧客户端的互通。
- 前端已有 `copyText()`（`navigator.clipboard` + 降级），可直接复用。

---

## 2. 三种做法对比

### 方案 A：协议里增加顶层 `text` 字段（`files` 可为空）

```json
{ "id": "...", "text": "你好", "files": [], "totalSize": 0 }
```

- 语义最干净：文本就是文本，不是文件。
- **破坏兼容**：旧接收方 `prepare_files([])` 直接报错，发送方会看到"发起传输失败"。
- 要改 `prepare_files` / `create_incoming` / `incoming_complete` 三处对空文件列表的假设，
  还要处理"文本随请求体传输"的大小上限（当前 `read_json` 上限 4 MiB，够用）。

### 方案 B：文本伪装成一个文件条目，用 `kind` 标记（推荐）

```json
"files": [{
  "name": "文本-20261106-1016.txt",
  "relativePath": "文本-20261106-1016.txt",
  "size": 24,
  "mime": "text/plain",
  "kind": "text"
}]
```

- **完全兼容**：旧接收方忽略 `kind`，就是一个普通的 `.txt` 文件，照常接收、照常保存；
  新接收方识别出 `kind == "text"`，改成气泡展示 + 复制按钮。
- **零新接口**：发送流程仍是 `POST /api/outgoing` → `PUT .../files/0` → `POST .../complete`，
  文本内容作为请求体直接转发（见 [`http.rs:575`](../src/http.rs#L575)）。
- 落盘仍在，好处是历史记录里的文本可以回看（也能一键"打开文件夹"找到 .txt）。
- 代价：接收目录里会多出 `.txt` 文件——对"文字备份"来说反而是优点。

### 方案 C：就是一个普通 `.txt` 文件（不改协议）

- 改动最小（纯前端），但接收方看到的仍是"1 个文件"，要点开才有内容；在手机上（WebView
  无法直接打开文件）体验几乎为零。**不推荐**。

**推荐方案 B**：兼容性、改动量、体验三者平衡最好。

---

## 3. 方案 B 的详细设计

### 3.1 协议（`docs/PROTOCOL.md`）

`FileMeta` 新增可选字段：

| 字段 | 类型 | 说明 |
| --- | --- | --- |
| `kind` | `"file" \| "text"`，缺省 `"file"` | 文本条目仅用于提示接收方换一种展示方式 |

- 不升协议版本：字段可选、未知字段被忽略，`lantoss/1` 语义不变。
- 约束：`kind == "text"` 时 `mime` 必须是 `text/plain`，`size ≤ 128 KiB`，`files.len() == 1`。

### 3.2 内核改动（Rust）

| 改动 | 文件 | 规模 |
| --- | --- | --- |
| `FileMeta` / `FileView` 增加 `kind: Option<String>` | [`model.rs:30`](../src/model.rs#L30)、[`model.rs:95`](../src/model.rs#L95) | ~6 行 |
| `prepare_files` 透传 `kind`，并对文本做大小/类型校验 | [`state.rs:505`](../src/state.rs#L505) | ~15 行 |
| `create_outgoing` / `create_incoming` 透传 `kind` | [`state.rs:537`](../src/state.rs#L537)、[`state.rs:686`](../src/state.rs#L686) | ~8 行 |
| 本地接口 `GET /api/incoming/{id}/text`：读取该条目的文本（限 128 KiB）供界面展示/复制 | [`http.rs`](../src/http.rs) 路由表 | ~30 行 |

接收写盘逻辑**不需要改**：文本就是一个小文件，走现有 `.lantoss-part` → 校验 → 改名流程。

> 为什么不把文本直接塞进 `Snapshot`？因为 snapshot 每 80 ms 就可能推一次 SSE，把 128 KiB
> 文本塞进去会拖垮状态推送。按需拉取更合适。

### 3.3 发送端（Web UI）

在发送卡片里加一个「文件 / 文本」切换：

```js
async function sendText(text) {
  const bytes = new TextEncoder().encode(text);          // 按 UTF-8 字节数声明大小
  const stamp = new Date().toISOString().slice(0, 16).replace(/[-:T]/g, "");
  const name = `文本-${stamp}.txt`;
  const { transfer } = await api("/api/outgoing", {
    method: "POST",
    body: {
      peerId: selectedPeerId,
      files: [{ name, relativePath: name, size: bytes.byteLength, mime: "text/plain", kind: "text" }],
    },
  });
  await waitForAccepted(transfer.id);
  await api(`/api/outgoing/${transfer.id}/files/0`, { method: "PUT", body: new Blob([bytes], { type: "text/plain" }) });
  await api(`/api/outgoing/${transfer.id}/complete`, { method: "POST" });
}
```

- 复用现有的 `waitForAccepted`、上传、`refresh()` 与 toast。
- 与文件发送互斥：文本模式下隐藏拖拽区，显示 `textarea` + 字数/字节计数。

### 3.4 接收端（Web UI）

- **弹窗**：`kind == "text"` 时标题改为「X 想发送一段文本」，正文位置显示提示
  （接收后可查看并复制），保留指纹与信任勾选。**文本内容此时还拿不到**——它随文件流
  在上传阶段才到达，所以不是"接收前预览"。
- **传输卡片 / 历史记录**：显示「文本消息 · 149 B」；完成后点「查看文本」→
  拉取 `/api/incoming/{id}/text` → 弹出只读气泡 + 复制按钮。
- **发送方自己发出的文本**：内核不保存（直接流给对端），由界面存在 `localStorage`
  （按传输 ID，最多 30 条），刷新页面后仍能回看与复制。
- **复制**：直接复用 `copyText()`（[`app.js:993`](../src/web/app.js#L993)），Android WebView
  里 `127.0.0.1` 属于安全上下文，`navigator.clipboard` 可用；旧 WebView 走降级分支。

### 3.5 桌面原生界面（已实现）

egui 发送卡片里同样有「文件 / 文本」切换：文本模式显示多行输入框与「N 字 · M B / 上限」
计数，超限时边框转红并禁用发送。发送时复用 `state.create_outgoing` 建单，再用
`client::upload_remote_file` 直接把内存里的字节流上去（`send_text_payload`），
所以不额外落盘、也不新增协议路径。`native_text_job_sends_a_readable_message`
覆盖了这条链路（发送 → 接收方落盘 → 读回原文）。

---

## 4. 兼容性矩阵

| 发送方 | 接收方 | 结果 |
| --- | --- | --- |
| 新版（文本） | 新版 | 气泡展示 + 一键复制 |
| 新版（文本） | 旧版 | 收到 `文本-20261106-1016.txt`，正常保存 ✅ |
| 旧版 | 新版 | 普通文件流程，无变化 ✅ |
| 新版（文件） | 旧版 | 无变化 ✅ |

也就是说：**升级不需要双方同时进行**，旧客户端只是"退化成一个 txt"。

---

## 5. 边界与风险

| 项 | 处理 |
| --- | --- |
| 空文本 | 发送端禁用按钮；接收端把空文本当作普通文件（不特殊处理） |
| 超长文本 | 上限 128 KiB（约 4 万汉字），超出提示改为发送文件；接收端同样校验，防内存滥用 |
| 编码 | 只用 UTF-8；按**字节数**而不是字符数声明 `size`（`TextEncoder`） |
| 换行/表情 | 原样保留；展示时 `esc()` 转义，绝不 `innerHTML` 直出 |
| 文件名 | `文本-<时间戳>.txt`，经现有 `sanitize_relative_path` 处理，无路径穿越风险 |
| 剪贴板 | WebView 安全上下文 + 降级 `execCommand('copy')`，失败时提示手动长按复制 |
| 历史体积 | 历史最多 100 条，单条文本 ≤128 KiB，最坏 12.8 MB；可对历史中的文本只存前 8 KiB 摘要 |
| 自动接收 | 已信任设备 + 自动接收开启时文本直接到达，体现"秒传"体验 |
| 协议滥用 | 恶意对端可声明 `kind=text` 但发 1 GB 数据——`prepare_files` 的大小校验会直接拒绝 |

---

## 6. 工作量

| 阶段 | 内容 | 预估 |
| --- | --- | --- |
| 1 | 内核 `kind` 字段 + 校验 + 文本读取接口 + e2e 测试 | 0.5–1 天 |
| 2 | Web 发送端（文本模式、字节计数、发送流程） | 1 天 |
| 3 | Web 接收端（弹窗气泡、卡片文案、历史复制） | 1 天 |
| 4 | 文档（PROTOCOL / README / CHANGELOG）+ 移动端实测 | 0.5 天 |
| 5 | （可选）egui 桌面端同样支持 | 1 天 |

**总计 3–3.5 天**（不含可选的桌面原生界面）。

---

## 7. 验收标准

- [x] 新→新：多行、中文、emoji、`<>` 与 `&` 的文本，接收方看到原文并可复制；
      （e2e 覆盖：`tests/e2e.rs::text_message_is_saved_as_txt_and_readable_on_the_receiver`）
- [x] 新→旧：旧客户端收到 `文本-*.txt`，内容正确（协议字段是可选的，旧端忽略 `kind`）；
- [x] 旧→新：文件传输完全不受影响（`kind` 缺省即普通文件）；
- [x] 128 KiB 边界：超过在创建阶段被拒绝（`prepare_files` 校验 + 单测）；
- [x] 文本含 HTML 标签时渲染为纯文本（前端只用 `textContent`）；
- [ ] Android 真机复制按钮验证（本机无设备，待实测）；
- [x] 已信任设备开启自动接收时，文本无需确认直达；
- [x] `cargo test` / `cargo clippy -D warnings` 全绿。

---

## 8. 实现记录

实现时的两处调整（已同步到 3.4）：

1. **弹窗不做接收前预览**：文本体是在接受之后通过文件流上传的，接收前只有元数据。
   弹窗显示「文本消息 · N B，接收后可查看并复制」，目标文件名也一并展示。
2. **发送方自己的副本**存在浏览器 `localStorage`（`lantoss:text:<id>`，最多 30 条），
   因为内核把内容直接流给对端、不落盘；这样刷新页面后历史里的文本仍可回看。

未包含："文本 + 文件"混合发送。

---

## 9. 后续可扩展

- 文本 + 文件混合一次发送（同一 `files` 数组里既有 `kind=text` 又有普通文件，界面分组展示）；
- 文本一键转二维码（局域网内扫码配对）；
- 长文本自动折叠 / Markdown 渲染（需要白名单渲染器，注意 XSS）；
- 剪贴板轮询自动发送（隐私风险高，不建议默认开启）。
