# ScreenTime 完整设计方案

> 版本：1.0.0  
> 更新日期：2026-12-07  
> 状态：已实现并通过安装/卸载验收  
> 代码基线：GitHub 仓库中的 `ScreenTime` 源码  
> 目的：把当前实现描述到可以交给另一个工程 Agent，从空目录复刻出行为一致的 Windows 应用。

---

## 0. 文档使用说明

本文是实现的**唯一设计基线**。根目录的 `README.md` 面向使用者，本文面向开发者和复刻者。

如果实现与本文冲突，以当前代码为准，并同步修改本文。本文包含：

- 产品目标与边界
- 技术栈和工程配置
- 线程、模块、状态与数据流
- Win32 采集算法和精确阈值
- SQLite 表结构
- 仪表盘查询语义
- 建议引擎规则
- Tauri IPC 契约
- 前端布局和交互
- 托盘、单实例、开机自启
- 白屏修复的启动时序
- NSIS 安装、卸载和残留清理
- 构建、验收、复刻清单

---

## 1. 产品定义

### 1.1 产品目标

做一个 Windows 上常驻的「屏幕使用时间」工具：

1. 用真实的本机数据回答：
   - 今天用了多久电脑？
   - 时间花在哪些软件上？
   - 前台用了多久、后台挂了多久？
   - 打开过多少次？
   - 收到了多少通知、来自哪里？
2. 界面接近 iOS「屏幕使用时间」的视觉和信息层级。
3. 常驻托盘，启动后自动采集，关闭窗口不退出。
4. 有标准安装包，可反复安装、升级、卸载，卸载后无明显残留。
5. 不依赖云端，不上传数据，不要求登录。

### 1.2 非目标

当前版本明确不做：

- 跨设备同步、账号体系
- 网站/域名级别的浏览统计
- 键盘输入、窗口内容、网页内容记录
- 家长控制、应用封禁、强制锁屏
- 单窗口维度的统计（同一进程名合并）
- 自动更新器
- 代码签名和商店分发
- macOS / Linux 支持

### 1.3 平台与前提

- Windows 10/11 x64
- WebView2 Runtime
- 当前用户安装，不要求管理员权限
- 系统通知库存在且结构为 Windows WPN 常见结构时，通知统计才生效；不存在时静默跳过
- 系统缩放比例可能为 100%–200%，窗口和截图相关逻辑必须 DPI 感知

### 1.4 成功标准

一个可接受的本版本必须满足：

- 安装后「设置 → 应用」可见 `ScreenTime`
- 默认安装目录为 `%LOCALAPPDATA%\ScreenTime`，可在安装向导改到其他盘
- 桌面只有中文「屏幕使用时间」快捷方式，没有重复英文快捷方式
- 首次启动无长时间白屏，通常 1 秒内出现面板
- 面板显示真实应用、真实时长、真实打开次数、真实通知数
- 24h/7d/30d 切换和柱子过滤正确
- 关闭窗口后托盘仍采集；托盘菜单可用
- 开机自启能写入/删除 HKCU Run
- 卸载后进程、端口、快捷方式、开始菜单、自启项、数据目录、WebView2 缓存、卸载项、安装目录全部为 0
- 连续两轮安装 → 使用 → 卸载不失败
- 不影响其他常驻程序

---

## 2. 功能需求

### 2.1 采集

- 每 1 秒采样一次前台窗口。
- 前台应用按进程名合并；同一软件多窗口/多进程只算一条。
- 后台应用每 3 秒扫描一次进程列表。
- 键鼠空闲超过 5 分钟停止前台和后台计时。
- 系统休眠/唤醒或采样停顿超过 10 秒时，不补记空档。
- 打开次数按“进入应用”计数，不按窗口句柄变化计数。
- 通知每 3 秒轮询一次系统通知库，按通知 ID 去重。
- CPU/内存每 1 秒采样，保留最近 60 个样本。

### 2.2 面板

- 范围：今日 / 本周 / 本月。
- 时间轴：24 小时 / 7 天 / 30 天。
- 点击时间轴过滤指标、应用和通知来源；再次点击取消。
- 应用行可展开详情图。
- 面板可见时：主数据 5 秒刷新，系统状态 2 秒刷新，设置 30 秒刷新。
- 面板隐藏到托盘时停止前端轮询；再次显示时立即刷新一次并恢复轮询。
- 所有前端资源本地化，无 CDN、无外部字体。
- 支持系统深色模式。

### 2.3 托盘与窗口

- 左键托盘：显示并聚焦面板。
- 右键菜单：今日时长、CPU/内存、打开面板、暂停/恢复、开机自启、退出。
- 关闭窗口：隐藏，不退出。
- 再次启动：单实例转发，只唤起已有面板。
- `--autostart`：静默启动，不显示面板。
- `--install-shortcuts`：安装时创建桌面快捷方式后退出。
- `--uninstall-cleanup`：卸载时清理快捷方式/自启/数据后退出。
- `--panel`：兼容参数；转发到已有实例时唤起面板。

### 2.4 安装与卸载

- NSIS，currentUser，无需管理员。
- 默认目录 `%LOCALAPPDATA%\ScreenTime`，安装向导允许改目录。
- 桌面快捷方式名称固定为中文「屏幕使用时间.lnk」。
- 安装器默认生成的英文 `ScreenTime.lnk` 必须删除。
- 卸载顺序：停进程（含 WebView2 子进程）→ 清快捷方式/自启 → 删数据/缓存 → 删安装目录和卸载项。
- 卸载后重装是全新数据；覆盖安装保留历史数据。

---

## 3. 技术栈与工程配置

### 3.1 版本

| 组件 | 版本/约束 |
| --- | --- |
| Rust edition | 2021 |
| rust-version | 1.77 |
| Tauri | 2.x（当前 2.13） |
| tauri-build | 2 |
| tauri-plugin-single-instance | 2 |
| rusqlite | 0.32，`bundled` |
| windows-sys | 0.52 |
| chrono | 0.4 |
| image | 0.25，仅 png |
| base64 | 0.22 |
| serde / serde_json | 1 |
| Node CLI | `@tauri-apps/cli` ^2.13.0 |

### 3.2 Cargo 依赖

```toml
[dependencies]
tauri = { version = "2", features = ["tray-icon"] }
tauri-plugin-single-instance = "2"
serde = { version = "1", features = ["derive"] }
serde_json = "1"
rusqlite = { version = "0.32", features = ["bundled"] }
chrono = "0.4"
image = { version = "0.25", default-features = false, features = ["png"] }
base64 = "0.22"
windows-sys = { version = "0.52", features = [
  "Win32_Foundation",
  "Win32_UI_WindowsAndMessaging",
  "Win32_UI_Shell",
  "Win32_UI_Input_KeyboardAndMouse",
  "Win32_Graphics_Gdi",
  "Win32_Graphics_Dwm",
  "Win32_System_Threading",
  "Win32_System_SystemInformation",
  "Win32_System_Registry",
  "Win32_Security",
  "Win32_System_Diagnostics_ToolHelp",
  "Win32_System_ProcessStatus",
] }
```

### 3.3 release profile

```toml
[profile.release]
opt-level = "s"
lto = true
codegen-units = 1
strip = true
panic = "abort"
```

目标：减小单文件体积；当前发布 exe 约 4.9 MB，NSIS 安装包约 1.82 MB。

### 3.4 tauri.conf.json 关键字段

```json
{
  "productName": "ScreenTime",
  "mainBinaryName": "ScreenTime",
  "version": "1.0.0",
  "identifier": "com.liyi.screentime",
  "build": { "frontendDist": "../ui" },
  "app": {
    "withGlobalTauri": true,
    "windows": [{
      "label": "main",
      "title": "屏幕使用时间",
      "width": 1180,
      "height": 860,
      "minWidth": 960,
      "minHeight": 620,
      "resizable": true,
      "center": true,
      "visible": false,
      "decorations": true,
      "backgroundColor": "#F2F2F7"
    }],
    "security": { "csp": null }
  },
  "bundle": {
    "active": true,
    "targets": ["nsis"],
    "icon": ["icons/32x32.png", "icons/128x128.png", "icons/128x128@2x.png", "icons/icon.ico", "icons/icon.png"],
    "windows": {
      "nsis": {
        "installerHooks": "./installer.nsh",
        "installMode": "currentUser",
        "languages": ["SimpChinese", "English"]
      }
    }
  }
}
```

说明：

- `productName` 使用英文，决定安装包名、默认安装目录和「设置 → 应用」显示名。
- 窗口标题、界面文案、桌面快捷方式保持中文。
- `visible: false` 是白屏修复的前提，不能在 `.setup()` 里立即显示。
- `frontendDist` 指向 `ui/`，因此前端不需要打包器。
- `csp` 保持 `null`：应用只加载本地静态资源，不访问网络，用户数据均经 `escapeHtml`；贸然写死 CSP 容易破坏 Tauri 注入脚本、IPC 和图标 `data:` URL，因此保留默认并在文档中注明原因。

### 3.5 前端约束

- `ui/index.html`、`ui/style.css`、`ui/app.js` 三文件。
- 不使用 React/Vue/Vite，不使用 CDN。
- 通过 `window.__TAURI__.core.invoke` 调用 IPC。
- CSS 使用自定义属性和 `prefers-color-scheme`。
- Canvas 手绘 60 秒曲线和应用详情图。

---

## 4. 总体架构

### 4.1 数据流

```mermaid
flowchart LR
  W[Win32 APIs<br/>窗口/进程/输入/系统时间] --> C[collector.rs<br/>1s 采样]
  C --> S[(Arc<Shared>)]
  C --> DB[(SQLite<br/>ScreenTimeData)]
  N[notifier.rs<br/>2s 首轮, 3s 指纹检查] --> WPN[wpndatabase.db<br/>变化时才复制]
  WPN --> N
  N --> DB
  DB --> D[dash.rs<br/>聚合/时间轴]
  D --> A[advice.rs<br/>建议]
  D --> API[api.rs<br/>Tauri commands]
  API --> UI[ui/app.js<br/>5s/2s 轮询]
  T[main.rs<br/>托盘/窗口/单实例] --> S
  T --> UI
```

### 4.2 线程模型

| 线程 | 入口 | 周期 | 职责 |
| --- | --- | --- | --- |
| 主线程 | Tauri event loop | 事件驱动 | 窗口、托盘、IPC、单实例 |
| 采集线程 | `collector::spawn` | 1 秒 | 前台/后台/空闲/CPU/内存写库 |
| 通知线程 | `notifier::spawn` | 首轮 2 秒，之后 3 秒 | 源库指纹变化时才复制并解析系统通知库 |
| 托盘更新线程 | `spawn_tray_updater` | 5 秒 | 更新托盘今日时长和 CPU/内存 |
| WebView 前端 | `app.js` | 面板可见时主数据 5 秒、系统 2 秒 | 渲染面板；隐藏时停止轮询 |

数据库连接由 `Shared.db: Mutex<Connection>` 串行访问；采集线程每 2 秒刷一次事务，通知线程独立事务。CPU/内存快照用 `Mutex<SysSnapshot>`，页面状态用原子变量。

### 4.3 Shared 状态

```rust
pub struct Shared {
    pub db: Mutex<rusqlite::Connection>,
    pub paused: AtomicBool,
    pub today_secs: AtomicU64,
    pub sys: Mutex<api::SysSnapshot>,
    pub icons: Arc<icons::IconCache>,
    pub started_at: i64,
    pub version: &'static str,
    pub collector_beat: AtomicI64,
    pub ui_ready: AtomicBool,
    pub show_requested: AtomicBool,
    pub window_shown: AtomicBool,
}
```

- `ui_ready`：主页面 `PageLoadEvent::Finished` 后置 true。
- `show_requested`：托盘/二次启动/正常启动的显示请求。
- `window_shown`：是否已经完成首次显示，用于决定是否走“首次显示”路径。
- `today_secs`：采集线程累计的今日前台秒数，托盘在数据库不可用时兜底。
- `collector_beat`：采集线程每个 tick 写入的本地时间戳；`get_settings` 以「15 秒内有心跳」判定采集是否存活。

图标缓存不再单独维护「进程名 → exe 路径」映射；`app_meta` 表是唯一来源，首次图标请求时用 `db::exe_of` 查询。

### 4.4 模块职责

| 文件 | 职责 |
| --- | --- |
| `main.rs` | 入口、CLI、托盘、窗口显示、单实例、启动时序 |
| `win.rs` | Win32 封装：前台窗口、进程名/路径/进程列表、空闲、UWP 子进程、CPU/内存、图标提取、置前 |
| `collector.rs` | 前台/后台/空闲/打开次数采集，累加器与落库 |
| `notifier.rs` | 系统通知库复制、解析、AUMID 映射、标题提取 |
| `db.rs` | SQLite schema、upsert、设置、显示名/分类、有效天数、今日总时长 |
| `dash.rs` | 仪表盘聚合、时间轴、应用列表、指标、通知来源、应用详情 |
| `advice.rs` | 建议引擎 |
| `api.rs` | Tauri commands 和系统快照 |
| `autostart.rs` | HKCU Run 自启读写 |
| `cleanup.rs` | 快捷方式、自启、数据目录、WebView2 缓存清理 |
| `paths.rs` | 数据目录、数据库/图标/日志/临时路径、日志轮转 |
| `icons.rs` | exe 图标提取和 base64 缓存 |
| `ui/*` | 面板渲染和交互 |

---

## 5. 数据存储

### 5.1 路径

```text
%LOCALAPPDATA%\ScreenTimeData\
  screentime.db
  screentime.db-wal
  screentime.db-shm
  icons\
  logs\app.log
  tmp\wpn_copy.db
```

WebView2 数据目录（由 Tauri/WebView2 管理）：

```text
%LOCALAPPDATA%\com.liyi.screentime\
%APPDATA%\com.liyi.screentime\
```

安装目录默认：

```text
%LOCALAPPDATA%\ScreenTime\
```

安装目录和数据目录分离；卸载时都删除。

### 5.2 SQLite 初始化

```rust
Connection::open(paths::db_path())?;
conn.busy_timeout(Duration::from_secs(5))?;
pragma journal_mode = WAL;
pragma synchronous = NORMAL;
conn.execute_batch(SCHEMA)?;
```

### 5.3 完整 schema

```sql
CREATE TABLE IF NOT EXISTS usage_minute(
  ts    TEXT NOT NULL,          -- YYYY-MM-DD HH:MM
  day   TEXT NOT NULL,          -- YYYY-MM-DD
  app   TEXT NOT NULL,          -- 小写进程名，如 msedge.exe
  fg    REAL NOT NULL DEFAULT 0,
  bg    REAL NOT NULL DEFAULT 0,
  opens INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY(ts, app)
);
CREATE INDEX IF NOT EXISTS idx_usage_day ON usage_minute(day);

CREATE TABLE IF NOT EXISTS active_minute(
  ts      TEXT PRIMARY KEY,     -- YYYY-MM-DD HH:MM
  seconds REAL NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS notifications(
  id    TEXT PRIMARY KEY,       -- BootId:NotificationId
  ts    TEXT NOT NULL,          -- YYYY-MM-DD HH:MM，本地时间
  aumid TEXT,
  app   TEXT,
  title TEXT,
  kind  TEXT
);
CREATE INDEX IF NOT EXISTS idx_notif_ts ON notifications(ts);

CREATE TABLE IF NOT EXISTS app_meta(
  app        TEXT PRIMARY KEY,
  display    TEXT,
  exe        TEXT,
  category   TEXT,
  first_seen TEXT,
  last_seen  TEXT
);

CREATE TABLE IF NOT EXISTS settings(k TEXT PRIMARY KEY, v TEXT);
CREATE TABLE IF NOT EXISTS state(k TEXT PRIMARY KEY, v TEXT);
CREATE TABLE IF NOT EXISTS heartbeat(id INTEGER PRIMARY KEY CHECK(id=1), ts TEXT, pid INTEGER, epoch INTEGER);
```

说明：

- `settings` 当前用于 `paused`（启动时恢复暂停状态）；`autostart` 也会写入一条记录，但实际是否自启以 HKCU Run 为准。
- `state` 和 `heartbeat` 已建表，当前版本暂未使用，保留给诊断/后续版本。
- 不设定期清理；历史数据持续保留。单日数据量很小，长期增长可控。

### 5.4 写入规则

- `usage_minute`：`INSERT ... ON CONFLICT(ts, app) DO UPDATE SET fg=fg+excluded.fg, bg=bg+excluded.bg, opens=opens+excluded.opens`
- `active_minute`：同样累加 `seconds`。
- `app_meta`：首次写入 display/exe/category/first_seen/last_seen；冲突时只更新 `last_seen` 和 `exe`。
- 采集线程每 2 秒提交一次事务；跨天时先 flush 再重置累加器。

### 5.5 显示名和分类

- `db::display_name(app)` 查 `NAME_MAP`；未命中时去掉 `.exe` 并把首字母大写。
- `db::category(app)` 查 `NAME_MAP`；未命中返回「其他」。
- 分类包括：浏览器、工作、工具、系统、社交、娱乐、游戏、其他。
- `is_entertainment` 仅当分类为「娱乐」或「游戏」。

### 5.6 有效天数

```sql
SELECT COUNT(*) FROM (
  SELECT substr(ts,1,10) AS day
  FROM active_minute
  GROUP BY substr(ts,1,10)
  HAVING SUM(seconds) >= 600
);
```

即：某天“在电脑前”累计 ≥ 10 分钟才算有效记录日。建议引擎用这个值判断 3 天门槛。

---

## 6. 采集设计

### 6.1 前台采样

每 1 秒：

1. 取 `GetForegroundWindow()`。
2. `GetWindowThreadProcessId` 得到 pid。
3. 如果 pid 是自身或 0，跳过。
4. `process_exe_name(pid)` 得到小写进程名，如 `msedge.exe`。
5. 如果进程是 `applicationframehost.exe`，尝试 `uwp_child_pid(hwnd)` 找到真正承载内容的子进程，避免所有 UWP 都算成 `ApplicationFrameHost`。
6. 如果进程名在排除列表，跳过。
7. 记录进程名到 `last_fg`，并缓存 exe 路径到 `app_meta`。

进程名缓存 15 秒；缓存超过 400 条时，在第 60 个 tick 清空。

### 6.2 空闲与离开

- `GetLastInputInfo` 取最后一次键鼠输入 tick。
- `GetTickCount64` 取当前 tick；`idle_ms = now32 - lastInput32`（32 位回绕安全）。
- `idle_ms < 300_000` 且未暂停才认为“活跃”。
- 活跃时：
  - `active_minute` 累加当前 `dt`，不管前台是不是桌面/自身面板。
  - 前台应用存在时，`usage_minute.fg` 累加 `dt`。
  - 后台应用扫描后，`usage_minute.bg` 累加 `dt`。
- `dt` 规则：
  - 循环间隔 `elapsed`。
  - 如果 `elapsed > 10s`（休眠/长停顿），按 1 秒计，避免补记空档。
  - 否则 `dt = clamp(elapsed, 0, 3)`。
- 空闲超过 5 分钟期间不写前台/后台/active；恢复后重新开始计时。
- 暂停采集（`paused=true`）效果与离开一致，不写任何使用数据。

### 6.3 后台扫描

每 3 个 tick（约 3 秒）刷新进程名快照：

- `running_exe_names()` 无条件调用，返回小写 exe 名集合（ToolHelp32 快照本身很便宜，保证恢复采集后不会用到过期列表）；
- exe 路径只在活跃时解析，并且只解析「会被统计」的进程：
  - 从 `bg_names` 中筛出 `today_apps` 或后台白名单里的名字，得到 `needed`；
  - 调用 `running_exe_paths_for(&needed)`，只对这些进程执行 `OpenProcess` + `QueryFullProcessImageNameW`；
  - `needed` 为空时直接清空路径缓存，不做快照；
  - 暂停采集或键鼠离开时不会执行任何进程路径解析；
- 仅当当前活跃时统计后台时长；
- 跳过前台应用自身；
- 跳过排除列表；
- 只统计满足以下任一条件的进程：
  - 今天已经在前台/后台出现过（`today_apps`）；
  - 在后台白名单中。

每个匹配进程都按当前 `dt` 累加 `bg`；同一进程名只算一次（HashSet 去重）。若 `bg_paths` 中有该进程的路径，同步写入 `acc.paths`，使从未到过前台的微信/音乐/下载类应用也能拿到真实 exe 图标。当前版本不按进程实例拆分，多实例合并。

#### 排除列表

```text
explorer.exe, dwm.exe, sihost.exe, runtimebroker.exe, searchhost.exe,
searchapp.exe, startmenuexperiencehost.exe, shellexperiencehost.exe,
textinputhost.exe, lockapp.exe, logonui.exe, csrss.exe, winlogon.exe,
services.exe, svchost.exe, taskhostw.exe, ctfmon.exe,
securityhealthsystray.exe, screentime.exe, msedgewebview2.exe,
openconsole.exe
```

#### 后台白名单

```text
wechat.exe, weixin.exe, qq.exe, tim.exe, feishu.exe, lark.exe,
dingtalk.exe, telegram.exe, discord.exe, slack.exe,
cloudmusic.exe, qqmusic.exe, spotify.exe,
thunder.exe, qbittorrent.exe, idman.exe, utorrent.exe, steam.exe
```

白名单用于让聊天、音乐、下载类软件在从未进过前台时也能统计后台。

### 6.4 打开次数

- 只对前台应用计数。
- 当前台应用与 `last_fg` 不同时，`opens += 1`。
- 同一应用持续前台，`opens` 不增加。
- 前台为空（桌面、锁屏、自身面板、排除进程）时把 `last_fg` 置空；之后回到应用会重新计一次“打开”。
- 空闲超过 5 分钟也会导致前台为空，恢复后重新计一次。

### 6.5 自身和系统壳处理

- 自身进程 `ScreenTime.exe` 和 WebView2 子进程不统计。
- 桌面、任务栏、开始菜单、搜索、输入法、锁屏、登录界面等系统壳不统计。
- 自身面板显示时不记录自己的前台时长；但“在电脑前”仍然计时（因为用户确实在用电脑）。

### 6.6 跨天与刷新

- 每 tick 检查 `Local::now()` 日期。
- 日期变化：
  1. flush 当前累加器；
  2. 新建空累加器；
  3. 清进程缓存；
  4. `last_fg=None`；
  5. `today_secs=0`；
  6. 从数据库加载新一天的 `today_apps`。
- 每 2 秒 flush 一次：
  - `usage` 写入 `usage_minute`；
  - `active` 写入 `active_minute`；
  - `paths` 写入 `app_meta`。
- SQLite 事务提交失败只写日志，不阻塞采集循环。

### 6.7 CPU / 内存

#### 整机 CPU

- `GetSystemTimes(idle, kernel, user)`。
- 相邻两次差分：
  - `busy = max(d_kernel - d_idle, 0)`
  - `total = d_kernel + d_user`
  - `cpu = busy / total * 100`，限制 0–100。
- 第一次调用没有前值，返回 `None`。

#### 整机内存

- `GlobalMemoryStatusEx`。
- `used = ullTotalPhys - ullAvailPhys`。
- `total = ullTotalPhys`。

#### 本工具开销

- `GetProcessTimes` 差分 / 经过时间 / 逻辑核心数，得到自身 CPU 百分比。
- `K32GetProcessMemoryInfo` 的 `WorkingSetSize` 作为自身内存。
- 只在间隔 > 0.2 秒时计算，避免除零。

#### 快照

`SysSnapshot` 保留最近 60 个 `(cpu, mem)` 样本：

- `cpu_value` / `mem_value` 取最近 5 个样本平均；
- `available` 在 6 秒内有更新才为 true；
- `system` IPC 返回 `cpu`、`cpu5`、`mem`、`mem5`、`used/total`、`cores`、`self_cpu`、`self_mem`、`cpu_series`、`mem_series`。

---

## 7. 通知采集

### 7.1 源文件和复制策略

源文件：

```text
%LOCALAPPDATA%\Microsoft\Windows\Notifications\wpndatabase.db
```

轮询：

- 启动后等 2 秒；
- 之后每 3 秒检查一次；
- 源文件不存在直接跳过；
- 每次先计算指纹 `(长度, mtime)`，同时包含 `wpndatabase.db` 和它的 `-wal` 文件；
- 指纹与上次相同时，跳过复制、读取和解析，不产生临时文件写入；
- 指纹变化（新通知到达）时才进入下面的复制流程。

Windows 会锁定该数据库，因此：

1. 复制 `wpndatabase.db` 到 `%LOCALAPPDATA%\ScreenTimeData\tmp\wpn_copy.db`；
2. 如果存在 `wpndatabase.db-wal`，一并复制为 `wpn_copy.db-wal`；
3. 用 rusqlite 以只读方式打开副本，`busy_timeout=800ms`；
4. 读取完成后删除副本、WAL、SHM。

不直接写系统通知库，不修改系统通知状态。

### 7.2 表结构探测

先 `PRAGMA table_info(Notification)` 读取列名；如果表不存在或没有列，静默返回。

兼容字段：

- `Notification.Id` / `BootId` / `ArrivalTime` / `Type` / `Payload` / `HandlerId`
- `NotificationHandler.RecordId` / `PrimaryId`

如果某列不存在，使用安全的空值表达式，避免查询失败。

查询：

```sql
SELECT n.Id, n.BootId, n.ArrivalTime, n.Type, n.Payload, h.PrimaryId
FROM Notification n
LEFT JOIN NotificationHandler h ON h.RecordId = n.HandlerId
ORDER BY n.ArrivalTime DESC
LIMIT 1000
```

### 7.3 过滤和去重

- `Type` 存在且非空、且不等于 `toast`（大小写不敏感）时跳过。
- `Id` 为空跳过。
- `ArrivalTime <= 0` 跳过。
- 去重键：`BootId:Id`，写入 `notifications.id` 主键，`INSERT OR IGNORE`。

### 7.4 时间转换

Windows `FILETIME` 是 100ns 单位、从 1601-01-01 开始：

```text
unix_seconds = arrival_time / 10_000_000 - 11_644_473_600
```

用 `Local.timestamp_opt(seconds, 0).single()` 转成本地时间，格式：

```text
YYYY-MM-DD HH:MM
```

### 7.5 AUMID 解析

`PrimaryId` 可能是：

- 带反斜杠的 exe 路径：取最后一段，若以 `.exe` 结尾，返回小写 exe 名；
- 带 `!` 的 UWP AUMID：取 `!` 前的 family，先查 `UWP_FAMILY_TO_EXE` 映射：
  - 命中 → 返回采集端同款小写 exe 名（例如计算器 → `calculatorapp.exe`）；
  - 未命中 → 返回 `uwp:<family 小写>`；
- 其他：整体小写。

映射只保留已核实的项（对应 Windows 11 的 AppxManifest `Executable`），宁可少映射，避免把通知数算到错误的应用：

```text
microsoft.windowscalculator  → calculatorapp.exe
microsoft.windowsnotepad    → notepad.exe
microsoft.paint             → mspaint.exe
microsoft.windowsterminal   → windowsterminal.exe
microsoft.windows.photos    → photos.exe
microsoft.windowscamera     → windowscamera.exe
microsoft.windowsstore      → winstore.app.exe
microsoft.zunemusic         → microsoft.media.player.exe
```

示例：

```text
Microsoft.WindowsCalculator_8wekyb3d8bbwe!App
→ calculatorapp.exe

C:\Program Files\...\msedge.exe
→ msedge.exe
```

### 7.6 通知来源显示名

`notifier::notif_name`：

- 空字符串 → 「系统通知」；
- 以 `.exe` 结尾 → 复用 `db::display_name`（使 UWP 映射后的 exe 名仍显示中文名）；
- 命中 UWP 映射表 → 中文名（计算器、照片、记事本、Edge、Windows Terminal、Windows 安全等）；
- 未知来源：
  - 去掉 `uwp:` 前缀；
  - 取第一个 `_` 之前；
  - 取最后一个 `.` 之后；
  - 按 `-`/`_`/空格分词并首字母大写。
- 代码内置常见映射，包括：
  - `windows.systemtoast` → 系统通知
  - `windows.actioncenter.smartoptout` → Windows 通知助手
  - `windows.actioncenter` → Windows 通知中心
  - `microsoft.edge` → Edge
  - `mstteams` / `microsoftteams` → Teams
  - `microsoft.windowsnotepad` → 记事本
  - `microsoft.windowsterminal` → Windows Terminal

### 7.7 标题提取

`Payload` 是 XML/类 XML 文本。简化解析：

1. 找到第一个 `<text`、`<Text` 或 `<TEXT`；
2. 找到其后的第一个 `>`；
3. 取到 `</text>`、`</Text>` 或下一个 `<`；
4. 反转义 `&amp; &lt; &gt; &quot; &#39; &apos;`；
5. 超过 80 个字符截断并加 `…`。

解析失败不报错，标题为空。

---

## 8. 仪表盘查询

### 8.1 范围与桶

| 前端 range | 含义 | 桶数 | 桶 key |
| --- | --- | --- | --- |
| `today` / `day` | 今日 | 24 | `YYYY-MM-DD HH:00` |
| `week` | 近 7 天（含今天） | 7 | `YYYY-MM-DD` |
| `month` | 近 30 天（含今天） | 30 | `YYYY-MM-DD` |

小时桶：

- 未来小时 `future=true`；
- 当前小时 `current=true`；
- 标签 `00`…`23`；
- 指标、打开次数、通知按小时聚合。

日桶：

- 标签 `MM/DD`；
- 今天 `current=true`；
- 未来日不存在。

### 8.2 选中时段

`sel` 规则：

- 空或 `all` → 不过滤。
- 小时视图且 key 长度 ≥ 13 且 key 全为 ASCII（防止非 ASCII 字节切片 panic）：
  - `day_from = day_to = key[0..10]`
  - `hour = key[11..13]`
  - 指标、应用、通知来源按该小时过滤。
- 其他视图：
  - `day_from = day_to = sel`
  - 按该天过滤。

重要语义：

- 选中会过滤下方指标、应用列表、通知来源。
- **不改变 Hero 的总时长**：Hero 始终是当前 range（今日/本周/本月）的总和。
- Hero 副标题同样使用整段的 `active_text` 和 `total_bg_text`，不与选中时段的指标混用。
- `today_bucket` 是当前时间桶（今日才存在）。
- `today_fg` 是今天所有前台时长，不受选中影响。

### 8.3 总量

- `total` = 所有桶的 `total` 之和（小时/日桶的前台）。
- `total_active` = 所有桶的 `active` 之和。
- `total_bg` = 所有桶的 `bg` 之和，用于 Hero 副标题保持「整段未过滤」口径。
- `total_notif` = 所有桶的通知数之和。
- `today_fg` = `SELECT SUM(fg) FROM usage_minute WHERE day=today`。

### 8.4 应用列表

条件：

```sql
GROUP BY app
HAVING SUM(fg)+SUM(bg) > 0
ORDER BY SUM(fg) DESC, SUM(bg) DESC
LIMIT 60
```

字段：

- `app`：进程名
- `name`：显示名
- `category`：分类
- `fg` / `bg` / `total`（total=fg）
- `fg_text` / `bg_text` / `total_text`
- `opens`
- `notif`：同窗口内该应用通知数
- `background_only`：fg ≤ 0 且 bg > 0
- `pct`：`fg / max_fg * 100`

进度条按最大前台时长归一化，不按总和。

### 8.5 指标行

同一窗口内：

```sql
SELECT SUM(fg), SUM(bg), SUM(opens) FROM usage_minute ...
```

通知数：

```sql
SELECT COUNT(*) FROM notifications WHERE substr(ts,1,10) BETWEEN day_from AND day_to
```

小时过滤时额外加：

```sql
AND substr(ts,12,2) = hour
```

`active` 从 `active_minute` 按天（和小时）求和。

### 8.6 通知来源

- 按 `notifications.app` 分组计数；
- 排序取前 8；
- 每个来源取最新 2 条非空标题；
- 返回 `app`、`name`、`count`、`titles`。

### 8.7 应用详情

`app_detail(app, range)`：

- `week` / `month`：
  - 近 7/30 天，按 `day` 分组；
  - 返回 `mode="day"`，points 为 `{key, label: MM/DD, value: fg}`。
- `today`：
  - 今天 24 个小时，按小时分组；
  - 返回 `mode="hour"`，points 为 `{key: HH, label: HH, value: fg}`；
  - 没有数据的小时补 0。

前端 Canvas 只画前台 `value`。

---

## 9. 建议引擎

### 9.1 门槛

`valid_days = db::valid_days()`（见 5.6）。

- `< 3`：
  - `locked=true`
  - `items=[]`
  - 文案：`再用 N 天才能给建议（已记录 x / 3 天）`
  - 绝不生成虚构建议。

### 9.2 基线

- 统计窗口：`day_from..day_to`。
- 基线窗口：`day_from` 前 7 天。
- `base_app[app]` = 基线窗口内该应用 `SUM(fg)`。
- `base_days` = 基线窗口内 `active_minute` 有正记录的不同日期数。
- `base_div = max(base_days, 1)`。
- 应用基线均值 = `base_app[app] / base_div`。

### 9.3 规则与顺序

生成后最多保留 4 条，按顺序取前 4 条。

1. **单应用用量偏高**
   - 条件：`total >= 1200s` 且 `base >= 300s` 且 `total >= base*2`
   - 取第一个命中的应用
   - 级别 `warn`
   - 文案含总量、基线、倍数

2. **夜间使用偏多**
   - 22:00 后总前台 `>= 3600s`，或娱乐类 22:00 后 `>= 2700s`
   - 级别 `warn`
   - 文案含总夜间时长、娱乐类时长

3. **通知压力**
   - 窗口内通知总数 `>= 25`
   - 若最高来源占比 `>= 40%`：提示只静音该来源
   - 否则提示整体收敛通知权限
   - 级别 `info`

4. **后台大户**
   - 条件：`SUM(bg) >= 7200s` 且 `SUM(fg) < 600s`
   - 取第一个命中的应用
   - 级别 `info`
   - 建议退出不用的后台程序

5. **总时长相对基线变化**
   - 基线总日均 `base_total >= 1800s`
   - 当前窗口总时长 / 基线总日均 `>= 1.25` 或 `<= 0.75`
   - 级别 `info`

6. **单应用超过 4 小时**
   - 任一应用 `total >= 14400s`
   - 级别 `warn`
   - 建议每小时起身活动

7. **整体平稳**
   - 以上都不命中时生成一条 `good`
   - 窗口总时长为 0 时文案为「这段区间还没有记录到使用数据。」

返回：

```json
{
  "days": 3,
  "locked": false,
  "items": [{"level": "warn|info|good", "title": "...", "text": "..."}],
  "message": "基于近 3 天真实记录",
  "today": "2026-12-07"
}
```

---

## 10. Tauri IPC 契约

所有命令通过 `invoke` 调用，返回 JSON（Rust 侧 `serde_json::Value`）。

| command | 参数 | 返回/作用 |
| --- | --- | --- |
| `dashboard` | `range: String`, `sel?: String`, `tz_offset?: i32` | 仪表盘完整 JSON + `paused` + `today_secs`；`tz_offset` 当前忽略 |
| `system` | 无 | CPU/内存快照 |
| `icon` | `app: String` | data URL（`data:image/png;base64,...`）或空字符串；异步 command，图标提取在 `spawn_blocking` 中执行 |
| `get_settings` | 无 | `version`, `paused`, `autostart`, `days`, `data_dir`, `started_at`, `collector_alive`（15 秒内有心跳） |
| `set_paused` | `paused: bool` | 更新内存/设置表，返回 `{paused}` |
| `set_autostart` | `enabled: bool` | 写/删 HKCU Run，返回 `{autostart}` |
| `open_data_dir` | 无 | `explorer %LOCALAPPDATA%\ScreenTimeData` |
| `quit_app` | 无 | `app.exit(0)` |
| `app_detail` | `app: String`, `range: String` | 应用详情 points |

### dashboard 返回字段

```json
{
  "range": "today|week|month",
  "is_hour": true,
  "sel": "2026-12-07 21:00",
  "start": "2026-12-07",
  "today": "2026-12-07",
  "now": "23:45",
  "total": 0,
  "total_active": 0,
  "total_bg": 0,
  "total_notif": 0,
  "total_text": "0 分钟",
  "active_text": "0 分钟",
  "total_bg_text": "0 分钟",
  "buckets": [],
  "today_bucket": {},
  "today_fg": 0,
  "today_fg_text": "0 分钟",
  "apps": [],
  "metrics": {},
  "notif_sources": [],
  "advice": {},
  "updated_at": 0,
  "paused": false,
  "today_secs": 0
}
```

`buckets[]`：

```json
{
  "key": "2026-12-07 21:00",
  "label": "21",
  "total": 0,
  "fg": 0,
  "bg": 0,
  "opens": 0,
  "active": 0,
  "notif": 0,
  "future": false,
  "current": true,
  "text": "0 分钟"
}
```

`system`：

```json
{
  "available": true,
  "cpu": 23.4,
  "cpu5": 21.8,
  "mem": 61.2,
  "mem5": 60.7,
  "mem_used": 0,
  "mem_total": 0,
  "cores": 16,
  "self_cpu": 0.2,
  "self_mem": 0,
  "cpu_series": [],
  "mem_series": [],
  "updated_at": 0
}
```

---

## 11. 前端设计

### 11.1 文件和约束

- `ui/index.html`：结构
- `ui/style.css`：样式
- `ui/app.js`：状态、IPC、渲染、Canvas
- 无框架、无构建、无 CDN
- 通过 `withGlobalTauri` 暴露的 `window.__TAURI__.core.invoke`

### 11.2 页面结构

```text
.app
  header.topbar
    .brand（图标 + 标题 + statusLine）
    .top-actions（暂停采集 / 开机自启 / 数据目录 / 退出）
  section.hero
    .hero-main（rangeLabel / heroValue / heroSub）
    .seg（24 小时 / 7 天 / 30 天）
  section.card.timeline
    .bars（柱子）
    .legend
  section.metrics（4 个指标）
  .columns
    .col-main
      section.card.apps
        #appList
    .col-side
      section.card（系统状态：双环 + spark canvas）
      section.card（通知来源）
      section.card（建议）
  .toast
```

主要 DOM id：

`statusLine`、`pauseBtn`、`autostartBtn`、`dataBtn`、`quitBtn`、`rangeSeg`、`heroValue`、`heroSub`、`bars`、`timelineHint`、`metrics`、`appsHint`、`appList`、`cpuArc`、`memArc`、`cpuNum`、`memNum`、`spark`、`notifSources`、`advice`、`toast`。

### 11.3 状态

```js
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
```

### 11.4 刷新

- `refresh()`：`invoke("dashboard", { range, sel })` → 渲染主面板 → 按需加载图标 → 如果已展开应用则刷新详情。
- `renderApps` 重建列表前后保存并恢复页面滚动位置（`window.scrollY` 和 `list.scrollTop`）。
- 图标加载完成后只就地更新 `.app-ico` 单元格，不重新构建整个列表。
- `refreshSystem()`：`invoke("system")` → 更新双环和 spark。
- `loadSettings()`：`invoke("get_settings")` → 更新暂停/自启按钮。
- 启动时如果 `document.hidden=false`，立即执行 `loadSettings()`、`refresh()`、`refreshSystem()` 并启动定时器；隐藏启动（`--autostart`）则等待 `visibilitychange`。
- 定时器（仅在面板可见时运行）：
  - 主数据 5000ms
  - 系统 2000ms
  - 设置 30000ms
- 窗口隐藏（关闭到托盘）时：
  - Rust 隐藏原生窗口，并调用 `Webview::hide()` 把 WebView2 控制器设为不可见；
  - `document.hidden` 变为 true，触发 `visibilitychange`，前端停止三个定时器；
  - `refresh()` / `refreshSystem()` 在 `document.hidden` 时也会直接返回；
  - Rust 采集线程继续写库。
- 窗口再次显示时：
  - Rust 调用 `Webview::show()`，`document.hidden` 变为 false；
  - `visibilitychange` 立即执行一次 `loadSettings()` + `refresh()` + `refreshSystem()`，然后重启定时器。

### 11.5 时间轴

- 柱高：`max(3, total / max * 100)%`。
- 颜色/状态：
  - 普通：靛蓝渐变
  - 悬停：更亮
  - 未来：浅灰
  - 零：背景色
  - 当前：绿色描边
  - 选中：橙色渐变
- 工具提示：时间、前台、后台、打开次数、通知数。
- 点击：`state.sel = state.sel === b.key ? null : b.key`，然后 `refresh()`。
- 小时视图标签只显示 0、3、6、9、12、15、18、21；日视图显示 `MM/DD`。

### 11.6 应用列表和详情

- 每行：
  - 带 `data-app` 属性，供图标就地更新；
  - 真实 exe 图标（data URL）或首字母色块；
  - 显示名 + 分类标签；
  - 「后台」标签直接使用后端 `background_only`，不在前端重复判定阈值；
  - 前台/后台/打开/通知；
  - 相对进度条（前台最大值为基准）。
- 点击行：
  - `expanded` 切换；
  - 展开 `canvas`，调用 `app_detail`；
  - 再点收起。
- 图标异步加载，失败最多重试 4 次；后端图标缓存上限约 300。
- 后端对「有 exe 路径但提取失败」做 30 秒负缓存，避免每次刷新重复 `PrivateExtractIconsW`。

### 11.7 系统状态

- `cpuArc` / `memArc`：SVG `stroke-dasharray` 画环。
- `cpuNum` / `memNum`：整数百分比。
- `spark`：Canvas 画最近 60 个样本，CPU 紫色，内存蓝色。
- `sysLeft` / `sysRight`：已用/总量和本工具开销。
- `available=false` 时显示「采集未运行」。

### 11.8 通知来源和建议

- 通知来源按 count 排序，显示名称、条数、最新标题。
- 建议卡：
  - `locked`：显示「再用 N 天才能给建议」
  - 否则按 `level` 上色显示标题和正文
  - 底部显示「基于近 N 天真实记录」

### 11.9 视觉规范

- 主背景 `#F2F2F7`，卡片 `#FFFFFF`，主色 `#5856D6`。
- 深色模式：
  - 背景 `#0F0F12`，卡片 `#1C1C22`，文字 `#F2F2F7`。
- 字体：`-apple-system, "SF Pro Text", "Segoe UI Variable Text", "Segoe UI", "Microsoft YaHei UI", sans-serif`。
- 圆角 22px，柔和阴影，最大宽度 1120px。
- 无外部字体/CDN。

---

## 12. 托盘、窗口、单实例、自启

### 12.1 托盘菜单

| 项 | 行为 |
| --- | --- |
| 今日 `x 小时 y 分` | 信息行，5 秒更新 |
| `CPU x% · 内存 y%` | 信息行，5 秒更新 |
| 打开面板 | `show_panel()` |
| 暂停采集 / 恢复采集 | 切换 `paused` 并写 settings |
| 开机自启：开 / 关 | 写/删 HKCU Run |
| 退出 | `app.exit(0)` |

- 左键单击托盘：显示并聚焦面板。
- 关闭窗口：`prevent_close()` + `hide()`，同时调用 `Webview::hide()`；WebView2 的 `visibilitychange` 会让前端停止轮询。
- 托盘图标使用 32px PNG 内嵌。

### 12.2 单实例和 CLI

- `tauri-plugin-single-instance` 保证只运行一个实例。
- 第二次启动：
  - 带 `--uninstall-cleanup` → 执行卸载清理并退出。
  - 带 `--autostart` → 忽略（避免开机时重复弹面板）。
  - 其他参数（包括 `--panel`）→ `show_panel()`。
- CLI 分支在 Tauri 启动前：
  - `--install-shortcuts`：创建桌面快捷方式，退出。
  - `--uninstall-cleanup`：清理快捷方式/自启/数据，退出。
- `--autostart`：Tauri 正常启动，但 `show_requested=false`，保持隐藏。
- `--panel`：无特殊分支，作为普通启动参数处理；如果已有实例则转发唤起。

### 12.3 白屏修复（关键）

**问题**：窗口配置 `visible:false`，但 `.setup()` 里立刻 `show_panel()`。此时 WebView2 页面尚未加载/绘制，Windows 先显示白色空白客户区；某些时序下 WebView2 会一直不完成首帧，表现为长时间白屏。

**错误做法**：

- 在 `.setup()` 里直接 `show()`。
- 在 `PageLoadEvent` 回调里同步 `ShowWindow`。
- 在首次显示时做最小化/还原强制置前。

**正确时序**：

1. 窗口保持隐藏。
2. 正常启动时 `show_requested=true`；`--autostart` 时 false。
3. 监听主 WebView 的 `PageLoadEvent::Finished`。
4. 设置 `ui_ready=true`。
5. 如果 `show_requested` 为 true：
   - 设置 `window_shown=true`；
   - 启动一个线程，sleep 60ms；
   - 通过 `app.run_on_main_thread` 回到主线程；
   - 调用 `show_panel_now(w, initial=true)`。
6. 首次显示使用 `force_foreground_initial`：`ShowWindow(SW_RESTORE)` + `BringWindowToTop` + `SetForegroundWindow` + `SetFocus`，不做最小化/还原。
   - **不要合成 Alt 键**。`keybd_event(VK_MENU)` 会在部分系统上让 WebView2 的输入/IPC 一直挂起，表现为主线程定时器不执行、滚轮必须点击后才工作。
7. 先调用 `Webview::show()` 把 WebView2 控制器设为可见，再调用 `Webview::set_focus()`，把键盘焦点从顶层窗口转移到 WebView2 文档。只调用 `WebviewWindow::set_focus()` 只聚焦原生窗口，滚轮和键盘会被顶层窗口吞掉。
8. `Webview::show()` 会把 `document.hidden` 从 true 变为 false，前端 `visibilitychange` 立即刷新并恢复轮询；不需要额外的自定义事件。
9. 托盘/二次启动调用 `show_panel()`：
   - 如果 `ui_ready=false`，只置 `show_requested=true`，不显示；
   - 如果已 ready，才显示；
   - 后续显示可使用 `force_foreground` 的最小化/还原兜底，然后同样执行 `Webview::show()` 和 `Webview::set_focus()`。

**为什么延迟 60ms + run_on_main_thread**：

- 不能在 WebView2 的 page-load 回调里同步调用 `ShowWindow`，会重入控制器，可能永久白屏。
- 60ms 让回调先返回，事件循环处理显示消息。
- 首次显示不做 minimize/restore，避免首帧被破坏。

### 12.4 开机自启

注册表：

```text
HKCU\Software\Microsoft\Windows\CurrentVersion\Run
  ScreenTime = "<exe path>" --autostart
```

- `enable()`：
  - 取当前 exe 路径；
  - 写入带引号的路径 + `--autostart`；
  - 删除 `StartupApproved\Run` 下同名值，清除任务管理器“已禁用”标记。
- `disable()`：删除 Run 值和 StartupApproved 值。
- `is_enabled()`：读取 Run 值，检查是否包含 `screentime.exe`（大小写不敏感）。

---

## 13. 安装与卸载

### 13.1 NSIS 配置

- `installMode: currentUser`
- 默认安装目录：`%LOCALAPPDATA%\ScreenTime`
- 安装向导包含「选择安装位置」页，可改到其他盘
- 支持静默安装 `/S`，可用 `/D=<path>` 指定目录
- 安装包名：`ScreenTime_<version>_x64-setup.exe`
- 「设置 → 应用」显示 `ScreenTime`
- 开始菜单显示 `ScreenTime`
- 桌面快捷方式中文「屏幕使用时间」

### 13.2 快捷方式策略

- Tauri NSIS 默认会创建 `$DESKTOP\ScreenTime.lnk`。
- `NSIS_HOOK_POSTINSTALL` 执行：

```nsh
nsExec::ExecToLog '"$INSTDIR\ScreenTime.exe" --install-shortcuts'
Delete "$DESKTOP\ScreenTime.lnk"
```

- `ScreenTime.exe --install-shortcuts` 内部：
  - 用 WScript.Shell 创建 `屏幕使用时间.lnk`；
  - 目标为当前 exe；
  - 工作目录为 exe 所在目录；
  - 图标为 `exe,0`；
  - 删除旧版 `屏幕使用时间面板.lnk`；
  - 删除英文 `ScreenTime.lnk`；
  - 刷新图标缓存。
- 卸载时删除三个名字：
  - `ScreenTime.lnk`
  - `屏幕使用时间.lnk`
  - `屏幕使用时间面板.lnk`

### 13.3 installer.nsh

```nsh
!macro NSIS_HOOK_POSTINSTALL
  nsExec::ExecToLog '"$INSTDIR\ScreenTime.exe" --install-shortcuts'
  Delete "$DESKTOP\ScreenTime.lnk"
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  nsExec::ExecToLog 'taskkill /F /T /IM ScreenTime.exe'
  Sleep 1200
  nsExec::ExecToLog '"$INSTDIR\ScreenTime.exe" --uninstall-cleanup'
  Sleep 800
  nsExec::ExecToLog 'taskkill /F /T /IM ScreenTime.exe'
  Sleep 400
  Delete "$DESKTOP\ScreenTime.lnk"
  RMDir /r "$LOCALAPPDATA\ScreenTimeData"
  RMDir /r "$LOCALAPPDATA\com.liyi.screentime"
  RMDir /r "$APPDATA\com.liyi.screentime"
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, i 0, i 0)'
!macroend
```

顺序原因：

1. 先杀进程和 WebView2 子进程，释放文件句柄。
2. `--uninstall-cleanup` 清快捷方式、自启、数据目录、WebView2 缓存。
3. 再杀一次，处理清理期间可能重启的进程。
4. NSIS 兜底删除数据/缓存目录。
5. 最后 NSIS 删除安装目录和卸载项；POSTUNINSTALL 刷新图标缓存。

### 13.4 运行中清理

`--uninstall-cleanup` 在应用运行中触发时：

- 调用 `cleanup::uninstall_running(app)`；
- 清快捷方式/自启；
- 启动延迟清理脚本；
- `app.exit(0)`。

### 13.5 延迟清理脚本

如果数据/缓存目录因文件锁无法立即删除：

- 在 `%TEMP%` 生成 `screentime_uninstall_<pid>.cmd`；
- 该脚本：
  - 等待 2 秒；
  - 最多 20 次循环，每次删除三个目录并等待 2 秒；
  - 三个目录都不存在时退出；
  - 最后删除脚本自身。
- 以 `CREATE_NO_WINDOW` 启动，不弹黑框。

### 13.6 卸载残留检查

`tools/verify.ps1` 检查：

1. 进程：`ScreenTime.exe`、WebView2 子进程、Marvis 不受影响
2. 监听端口（含 9222）
3. 桌面三个快捷方式
4. 开始菜单
5. Run / StartupApproved
6. 数据目录和 WebView2 缓存
7. 临时清理脚本
8. 卸载项
9. 安装目录（含默认 C 盘、`D:\Program Files\ScreenTime`、`D:\Apps\ScreenTime`）

验收目标：所有项为 0。

---

## 14. 图标与资源

- `src-tauri/icons/icon.ico`：多尺寸 ICO（16/20/24/32/40/48/64/128/256）。
- PNG：`32x32.png`、`128x128.png`、`128x128@2x.png`、`icon.png`、`tray.png`。
- 托盘使用内嵌的 `32x32.png`。
- 应用图标来自 exe：
  - `PrivateExtractIconsW` 依次尝试 128/256/64/48/32，取第一个成功的尺寸；
  - 转 RGBA；
  - 用 `image` 编码 PNG；
  - base64 data URL。
- 前端图标缓存 `Map`；后端正缓存最多约 300 条，超出清空。
- 后端负缓存记录提取失败时间，30 秒内不重复提取。
- `icon` command 是异步的，提取在阻塞线程池执行，避免首屏 60 个并发请求卡住主线程。
- 没有图标时用应用名首字母/首字色块兜底。
- 纯后台应用依赖采集端 `running_exe_paths_for` 写入 `app_meta.exe`，否则只能显示首字色块。

---

## 15. 隐私与安全

- 不包含任何网络请求、遥测、账号或云同步。
- 只读窗口所属进程、进程名、exe 路径、系统空闲时间、CPU/内存。
- 不读取窗口标题内容、不读取键盘输入、不截屏。
- 通知库只读复制到临时目录；不写系统库、不改通知状态。
- 不需要管理员权限。
- 不注入 DLL、不挂钩其他进程、不修改系统文件。
- 安装包未签名；Windows SmartScreen 可能提示。
- 卸载会删除全部历史数据，这是设计选择，不是 bug。

---

## 16. 构建与发布

### 16.1 环境

- Rust stable MSVC
- Visual Studio 2022 Build Tools（Desktop development with C++ + Windows SDK）
- Node.js（仅 Tauri CLI）
- WebView2 Runtime

### 16.2 命令

```powershell
npm install
npx tauri build
```

或：

```powershell
npm run build
```

开发：

```powershell
npx tauri dev
```

### 16.3 产物

```text
src-tauri\target\release\ScreenTime.exe
src-tauri\target\release\bundle\nsis\ScreenTime_1.0.0_x64-setup.exe
```

### 16.4 可选网络镜像

如果构建时因网络无法下载 NSIS/WebView2 工具，可设置：

```powershell
$env:TAURI_BUNDLER_TOOLS_GITHUB_MIRROR = "https://gh-proxy.com/"
```

这是构建环境选项，不是应用运行时依赖。

### 16.5 发布前检查

- `cargo build` 无 warning
- 二进制不含 `9222` / `remote-debugging`
- 安装包名、默认目录、产品名正确
- 桌面快捷方式只有中文
- 卸载扫描全 0
- 连续两轮安装/卸载
- 不影响其他程序

---

## 17. 测试计划

### 17.1 功能验收矩阵

| 编号 | 测试 | 预期 |
| --- | --- | --- |
| 1 | 默认安装 | 安装到 `%LOCALAPPDATA%\ScreenTime`，无需管理员 |
| 2 | 自定义盘安装 | 可改到 D 盘，快捷方式目标正确 |
| 3 | 首启 | 1 秒左右出现面板，无长时间白屏 |
| 4 | 前台统计 | 切换应用后 2–5 秒内反映 |
| 5 | 后台统计 | 白名单/今日应用后台时长增加 |
| 6 | 空闲 | 5 分钟无输入后停止计时 |
| 7 | 打开次数 | 切换应用计一次，持续前台不重复 |
| 8 | 通知 | 今日通知条数与系统通知中心一致 |
| 9 | 时间轴 | 24h/7d/30d 切换正确 |
| 10 | 过滤 | 点击柱子过滤指标/应用/通知，再点取消 |
| 11 | 详情 | 点击应用展开分时/分日图 |
| 12 | 系统状态 | CPU/内存与任务管理器误差合理 |
| 13 | 托盘 | 左键开面板，右键菜单全可用 |
| 14 | 自启 | 开启/关闭写入/删除 HKCU Run |
| 15 | 二次启动 | 进程数保持 1，只唤起面板 |
| 16 | 关闭窗口 | 隐藏，不退出，继续采集 |
| 17 | 卸载 | 残留扫描全 0 |
| 18 | 重装 | 覆盖安装保留数据；卸载重装为全新数据 |

### 17.2 卸载验证

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tools\verify.ps1
```

必须看到：

- ScreenTime.exe: 0
- WebView2 子进程: 0
- 监听端口: 0
- 桌面快捷方式: 不存在
- 开始菜单项: 0
- 自启项: 0
- 数据目录: 不存在
- 临时清理脚本: 0
- 卸载项: 0
- 安装目录: 不存在

---

## 18. 从零复刻清单

按顺序执行，可复现当前版本：

1. **创建 Tauri 2 工程**
   - Rust edition 2021，binary 名 `ScreenTime`
   - `tauri.conf.json` 使用 3.4 的配置
   - `productName=ScreenTime`，窗口标题中文，`visible:false`
   - 准备 `icons/` 多尺寸资源

2. **实现路径和数据库**
   - `paths.rs`：`%LOCALAPPDATA%\ScreenTimeData` + icons/logs/tmp
   - `db.rs`：5.3 schema；WAL；busy_timeout；upsert；显示名/分类；valid_days；today_total

3. **实现 Win32 封装**
   - 前台窗口、pid、进程名/路径
   - 空闲时间
   - ToolHelp32 进程列表（名称 + 路径映射）
   - UWP 子进程
   - CPU/内存/自身开销
   - 置前（ShowWindow + BringWindowToTop + SetForegroundWindow，不合成 Alt）
   - exe 图标提取

4. **实现采集线程**
   - 6.1–6.6 全部规则
   - 1 秒循环，2 秒 flush，3 秒后台扫描，跨天重置
   - 排除列表、白名单、打开次数
   - 后台扫描同时刷新 exe 路径，供纯后台应用出图标
   - 每 tick 写 `collector_beat` 心跳

5. **实现通知线程**
   - 复制 WPN 库 + WAL
   - 探测字段、解析 toast、AUMID、标题、去重
   - UWP family → 采集端 exe 名的映射
   - 3 秒轮询，但源库 (len, mtime) 指纹未变时跳过复制与解析

6. **实现仪表盘**
   - 8.1–8.7 的范围、桶、选中、应用、指标、来源、详情
   - 保证 `today_fg` 和 Hero 口径

7. **实现建议引擎**
   - 9.1–9.3 的门槛、基线、7 条规则、最多 4 条

8. **实现 IPC**
   - 10 的 9 个 command
   - `Shared` 状态、`SysSnapshot`

9. **实现前端**
   - `index.html` / `style.css` / `app.js`
   - 11 的布局、状态、刷新、时间轴、应用详情、系统环、通知、建议
   - 无 CDN

10. **实现托盘和窗口**
    - 菜单、左键、关闭隐藏
    - 单实例、CLI 分支
    - `--autostart`
    - 12.3 的白屏修复

11. **实现自启和清理**
    - HKCU Run + StartupApproved
    - `--install-shortcuts`
    - `--uninstall-cleanup`
    - 延迟清理脚本

12. **实现 NSIS**
    - installer.nsh 的 POSTINSTALL/PREUNINSTALL/POSTUNINSTALL
    - 中文桌面快捷方式、删除英文默认快捷方式
    - 数据/缓存清理

13. **验收**
    - 16.5 + 17 全量测试
    - `tools/verify.ps1` 全 0
    - 连续两轮安装/卸载

---

## 19. 已知限制与后续方向

### 19.1 限制

- 同一进程名合并，无法区分同一软件的不同窗口/账号。
- 不记录窗口标题，因此不能做“文档/网页”级统计。
- 通知依赖 Windows WPN 数据库结构，系统大版本升级可能需要适配。
- UWP 通知只有 `UWP_FAMILY_TO_EXE` 中已核实的 family 才会计入应用列表；未映射的来源仍显示在「通知来源」。
- 仅 Windows x64。
- 安装包未签名，首次运行可能被 SmartScreen 拦截。
- 卸载会删除历史数据。
- 没有自动更新、崩溃上报、数据导出。
- 建议规则是启发式，不是医学或生产力结论。
- 当前不统计 GPU、磁盘、网络。

### 19.2 可扩展方向

- 数据导出 CSV/JSON
- 周报/月报图片
- 应用分类自定义
- 单窗口维度
- 通知来源静音快捷入口
- 自动更新和代码签名
- 多语言 UI
- 可选云同步（默认关闭）

---

## 附录 A：关键常量

| 常量 | 值 |
| --- | --- |
| 前台采样 | 1 秒 |
| 后台扫描 | 3 秒（名称 + exe 路径） |
| 通知首轮 | 2 秒 |
| 通知指纹检查 | 3 秒（未变化则跳过复制） |
| 数据 flush | 2 秒 |
| 空闲阈值 | 300 秒 |
| 时间跳变阈值 | 10 秒 |
| 进程名缓存 | 15 秒 |
| 采集心跳 | 15 秒 |
| 图标负缓存 | 30 秒 |
| 图标正缓存上限 | 300 条 |
| 系统样本 | 60 个 |
| 系统新鲜度 | 6 秒 |
| 托盘刷新 | 5 秒 |
| 主数据刷新 | 5 秒 |
| 系统数据刷新 | 2 秒 |
| 设置刷新 | 30 秒 |
| 建议门槛 | 3 个有效日 |
| 有效日 | active_minute 当日合计 ≥ 600 秒 |
| 单应用基线门槛 | 1200 秒 / 300 秒 / 2 倍 |
| 夜间阈值 | 22:00 后 ≥ 3600 秒 |
| 通知压力 | ≥ 25 条 |
| 后台大户 | bg ≥ 7200 秒且 fg < 600 秒 |
| 单应用超长 | ≥ 14400 秒 |

## 附录 B：关键路径

```text
安装目录（默认）    %LOCALAPPDATA%\ScreenTime
数据目录            %LOCALAPPDATA%\ScreenTimeData
数据库              %LOCALAPPDATA%\ScreenTimeData\screentime.db
图标缓存            %LOCALAPPDATA%\ScreenTimeData\icons
日志                %LOCALAPPDATA%\ScreenTimeData\logs\app.log
通知临时副本        %LOCALAPPDATA%\ScreenTimeData\tmp\wpn_copy.db
WebView2 本地缓存   %LOCALAPPDATA%\com.liyi.screentime
WebView2 漫游缓存   %APPDATA%\com.liyi.screentime
自启注册表          HKCU\Software\Microsoft\Windows\CurrentVersion\Run\ScreenTime
安装包              src-tauri\target\release\bundle\nsis\ScreenTime_1.0.0_x64-setup.exe
```

## 附录 C：命令速查

```powershell
# 开发
npx tauri dev

# 发布
npx tauri build

# 静默安装到指定目录（/D 必须最后）
& ".\ScreenTime_1.0.0_x64-setup.exe" /S /D=D:\Program Files\ScreenTime

# 卸载后残留扫描
powershell -NoProfile -ExecutionPolicy Bypass -File .\tools\verify.ps1
```
