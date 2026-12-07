<p align="center">
  <img src="./assets/readme/hero.svg" width="100%" alt="屏幕使用时间 ScreenTime：用真实的本机数据，看看时间都花在了哪里">
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Windows-10%2F11-0078D4?logo=windows&logoColor=white&style=flat-square" alt="Windows 10/11">
  <img src="https://img.shields.io/badge/Rust-2021-000000?logo=rust&logoColor=white&style=flat-square" alt="Rust 2021">
  <img src="https://img.shields.io/badge/Tauri-2-24C8DB?logo=tauri&logoColor=white&style=flat-square" alt="Tauri 2">
  <img src="https://img.shields.io/badge/License-MIT-34C759?style=flat-square" alt="MIT License">
</p>

**屏幕使用时间（ScreenTime）** 是一个 Windows 常驻桌面工具，用 Rust + Tauri 2 编写，界面仿 iOS「屏幕使用时间」。它只读取本机的窗口、进程和系统通知数据，不使用云服务，也不上传任何记录。

> 想知道自己一天到底在哪些软件上花了时间，又不想把使用记录交给云端。

<p align="center">
  <img src="./assets/readme/panel.png" width="100%" alt="ScreenTime 面板：今日使用时长、24 小时时间轴、应用列表、系统状态与通知来源">
</p>
<p align="center"><sub>界面预览 · 数据来自隔离的演示数据库</sub></p>

## 它能记录什么

- **前台与后台，分开计时。** 按进程名合并同一软件的多个窗口和实例，前台算前台，进程在跑但不在前台算后台。
- **打开次数。** 应用从其他应用切到前台时记一次；同一应用持续前台不重复计数。
- **离开就暂停。** 键鼠离开超过 5 分钟停止计时，回来后的时间不会补记离开期间的空档。
- **通知只读。** 只读复制 Windows 通知数据库，统计每天的通知条数、来源和最新标题，不修改通知库。

## 你能看到什么

- **24 小时 / 7 天 / 30 天时间轴**：点击任意柱子，只看该时段的指标、应用列表和通知来源；再点一次取消。
- **应用详情**：点击应用行展开该应用在当前范围内的分时或分日分布。
- **系统状态**：实时 CPU / 内存环形仪表、60 秒迷你曲线，以及本工具自身的开销。
- **本地建议**：至少 3 天有效记录后，根据真实数据给出最多 4 条建议；不足 3 天只提示还需几天。
- **托盘常驻**：关闭窗口只隐藏，不退出；托盘左键打开面板，右键可暂停采集、切换开机自启、退出。
- **低占用后台**：面板隐藏到托盘后停止前端轮询和图表重绘，采集线程继续写库；再次打开立即刷新。

## 它怎么工作

<p align="center">
  <img src="./assets/readme/architecture.svg" width="100%" alt="架构：Win32 采集 → Rust 采集器 → 本机 SQLite → WebView2 面板，全程不联网">
</p>

1. **采集**：每秒读取前台窗口、进程列表和空闲时间；通知库变化时才只读复制一次。
2. **落库**：按分钟写入本机 SQLite，前台、后台、打开次数和通知分别建表，WAL 模式。
3. **展示**：Tauri IPC 把聚合结果交给 WebView2 面板；面板隐藏时停止轮询，采集不中断。

## 快速开始

### 系统要求

- Windows 10/11 x64
- WebView2 Runtime（Windows 11 通常已内置）
- 从源码构建需要：Rust（MSVC 工具链）、VS 2022 Build Tools（含 Windows SDK）、Node.js

### 安装

到 [Releases](https://github.com/lyPersonalGit/ScreenTime/releases) 下载 `ScreenTime_1.0.0_x64-setup.exe`，双击安装。

- 安装是当前用户级别，不需要管理员权限
- 默认安装目录：`%LOCALAPPDATA%\ScreenTime`
- 安装向导里可以点「浏览」改到 D 盘等其他位置
- 「设置 → 应用」和开始菜单显示 `ScreenTime`，桌面快捷方式显示「屏幕使用时间」

### 从源码构建

```powershell
npm install
npx tauri build
```

产物：`src-tauri\target\release\bundle\nsis\ScreenTime_1.0.0_x64-setup.exe`。开发调试用 `npx tauri dev`。

### 卸载

在「设置 → 应用 → ScreenTime」中卸载，或运行安装目录下的 `uninstall.exe`。卸载会删除数据目录、WebView2 缓存、快捷方式、自启项和安装目录；历史数据会一起清空，需要保留请先备份 `%LOCALAPPDATA%\ScreenTimeData`。

## 数据与隐私

- 所有数据只保存在本机 SQLite：`%LOCALAPPDATA%\ScreenTimeData\screentime.db`
- 不联网、不上传、不做遥测、不需要账号
- 通知数据来自 `%LOCALAPPDATA%\Microsoft\Windows\Notifications\wpndatabase.db`，只在通知库变化时只读复制到临时目录，读完即删
- 只读取前台窗口所属进程和进程信息，不注入、不挂钩、不修改其他程序
- 不记录窗口内容、键盘输入或网页内容

## 技术栈

| 部分 | 技术 |
| --- | --- |
| 桌面框架 | Tauri 2 + WebView2 |
| 后端 | Rust 2021、windows-sys 0.52 |
| 数据库 | SQLite（rusqlite bundled，WAL） |
| 前端 | 原生 HTML / CSS / JavaScript，无 CDN |
| 安装包 | NSIS（currentUser） |
| 图标 | 多尺寸 ICO + PNG，Win32 `PrivateExtractIconsW` 提取 exe 图标 |

## 项目结构

<details>
<summary>展开目录</summary>

```text
ScreenTime/
  README.md
  LICENSE
  assets/readme/               README 视觉素材
  docs/
    DESIGN.md                  完整设计与复刻方案
  ui/                          面板前端
  src-tauri/
    src/                       采集、数据库、IPC、托盘、清理
    icons/                     多尺寸图标
    capabilities/              Tauri 权限配置
    installer.nsh              NSIS 安装/卸载钩子
    tauri.conf.json
  tools/
    make-icon.ps1              生成图标
    verify.ps1                 卸载残留扫描
```

</details>

## 已知限制

- 仅支持 Windows 10/11 x64
- 同一进程名的多个窗口/实例会合并统计，不做单窗口维度
- 通知解析依赖 Windows 通知数据库的结构，不同系统版本可能需要适配
- UWP 应用通知只能对已核实的 family→exe 映射计入应用列表；未映射的 UWP 来源仍会显示在「通知来源」
- 安装包未做代码签名，Windows 可能显示 SmartScreen 提示
- 卸载会删除历史数据
- 目前没有自动更新、数据导出、账号或跨设备同步
- 建议引擎需要至少 3 天有效记录，数据不足时不会编造结论

## 设计文档

完整架构、采集算法、数据库结构、IPC 契约、UI 规范、安装卸载流程和复刻清单见 [docs/DESIGN.md](docs/DESIGN.md)。

## License

[MIT](LICENSE) © 2026 liyi

## 版本

当前版本：`1.0.0`
