# 实现方案：Windows 默认打开方式、资源管理器右键菜单与单实例窗口复用

## 目标概述

为 **Gmtext** 增加系统级文件打开方式集成功能，支持将 `.txt` 等常见文本/日志/配置/Markdown 文件的默认打开程序设置为 Gmtext、按需开启资源管理器右键「使用 Gmtext 打开」，并保证用户双击文件时直接复用已运行的 Gmtext 窗口（在新标签页中打开，支持从系统托盘唤醒置前）而非重复启动多开进程。

### 已对齐的 4 项核心设计决策

1. **支持关联的扩展名范围**：采用**预设常用扩展名分组**（主推 `.txt`，同步注册 `.log`、`.md`、`.json`、`.toml`、`.yaml`），在 Windows 默认应用设置页按需勾选生效。
2. **双击文件的窗口复用策略**：采用**单实例窗口复用**。若 Gmtext 已运行（包括最小化到右下角系统托盘），二次启动进程通过 Windows 本地 Named Pipe IPC 将待打开路径转发给主实例后立即退出，主实例唤醒置前窗口并以新标签页打开（已打开则切换定位）。
3. **Windows 系统关联与右键菜单**：严格遵循 Windows 官方 **用户级注册表 `HKCU`（无需管理员/UAC 提权）** 规范完成 ProgID、应用图标与能力声明注册，一键跳转系统默认应用页面；并额外提供 **资源管理器右键「使用 Gmtext 打开」** 独立开关（可随时关闭并清理注册表键）。
4. **设置页入口与路径变更保护**：放置在 **「设置 → 通用」** 卡片组内的 **「系统集成与默认应用」** 卡片中；自动比对已注册路径与当前运行路径（包括 `target\debug` 开发构建提示与路径不一致提示），支持一键更新注册路径，并在窗口重新获得焦点时自动刷新默认状态。

---

## 系统约束与注意事项

> [!IMPORTANT]
> **Windows 10/11 `UserChoice` / `UCPD` 保护机制**
> Windows 系统禁止应用在未经过用户确认的情况下直接篡改 `.txt` 等扩展名的 `UserChoice` 哈希键值。因此合规实现流程为：点击 **「在系统设置中设为默认」** 时，Gmtext 自动完成（或刷新）`HKCU` 用户级文件关联注册并刷新 Shell 缓存，随后直接打开 Windows 默认应用设置定位到 Gmtext（`ms-settings:defaultapps?registeredAppUser=Gmtext`），用户点击确认 `.txt` 即可完成绑定；切回 Gmtext 窗口时自动检测并刷新状态。

> [!NOTE]
> **Debug 与 Release 可执行文件路径差异**
> 注册表中的打开命令绑定当前运行的可执行文件绝对路径（`std::env::current_exe()`）。当你在 `cargo run`（`target\debug\gmtext.exe`）期间注册过一次，后续切换到打包发布目录运行 `gmtext.exe` 时，界面会自动检测 `registered_exe != current_exe` 并提示一键 **「更新注册路径」**。

---

## 总体架构流程

```mermaid
flowchart LR
    Explorer["资源管理器双击 .txt"] -->|'"gmtext.exe" "%1"'| Boot["main.rs 启动入口"]
    Boot -->|检测到 Named Pipe 已存在| Client["写入 JSON 请求到 \\\\.\\pipe\\Gmtext.SingleInstance.v1"]
    Client -->|Exit 0| Done["副实例退出"]
    Client -.->|IPC| PipeSrv["主实例 Named Pipe 监听线程"]
    PipeSrv --> Queue["Arc<Mutex<VecDeque<IpcOpenRequest>>>"]
    Queue --> Poller["AppShell 后台轮询 (80ms)"]
    Poller --> Wake["show_and_focus_window (托盘恢复并置前)"]
    Poller --> Tab["open_file_path / open_folder_path"]

    Settings["设置 -> 通用 -> 系统集成与默认应用"] --> Reg["file_assoc.rs (纯 HKCU 注册表)"]
    Reg --> Assoc["HKCU\\Software\\Classes + RegisteredApplications"]
    Reg --> Ctx["HKCU\\Software\\Classes\\*\\shell\\OpenWithGmtext"]
    Reg --> Shell["SHChangeNotify + ms-settings:defaultapps"]
    Reg --> Query["AssocQueryStringW (实时查询默认程序)"]
```

---

## 分模块改造方案

### 1. 平台依赖扩展

#### [MODIFY] `Cargo.toml`

扩展已有的 Windows 平台依赖 `windows-sys` 特性集，**不引入任何新的第三方 crate**：

```toml
[target.'cfg(windows)'.dependencies]
tray-icon = "0.21"
raw-window-handle = "0.6"
windows-sys = { version = "0.61", features = [
    "Win32_Foundation",
    "Win32_Storage_FileSystem",
    "Win32_System_Pipes",
    "Win32_System_Registry",
    "Win32_UI_Shell",
    "Win32_UI_WindowsAndMessaging",
] }
```

---

### 2. 核心系统集成与单实例 IPC 模块

#### [NEW] `src/file_assoc.rs`（通过 `src/lib.rs` 导出）

跨平台封装模块：`#[cfg(target_os = "windows")]` 下为真实 Win32 注册表/Shell 实现，非 Windows 平台提供安全的 `supported: false` / no-op stub，保证全平台编译零阻塞。

- **预设扩展名列表**：
  ```rust
  pub const ASSOCIATED_EXTENSIONS: &[&str] = &[".txt", ".log", ".md", ".json", ".toml", ".yaml"];
  ```
- **状态数据结构**：
  ```rust
  #[derive(Debug, Clone, PartialEq, Eq)]
  pub struct ExtensionStatus {
      pub ext: &'static str,
      pub is_default: bool,
      pub current_handler: Option<String>,
  }

  #[derive(Debug, Clone, PartialEq, Eq, Default)]
  pub struct IntegrationStatus {
      pub supported: bool,
      pub registered: bool,
      pub registered_exe: Option<PathBuf>,
      pub current_exe: Option<PathBuf>,
      pub path_mismatch: bool,
      pub is_debug_build_path: bool,
      pub context_menu_enabled: bool,
      pub extensions: Vec<ExtensionStatus>,
  }
  ```
- **纯逻辑可测辅助函数**：
  - `build_open_command(exe: &Path) -> String`：生成 `"\"<exe>\" \"%1\""`（安全包裹含空格/中文路径）。
  - `build_default_icon(exe: &Path) -> String`：生成 `"\"<exe>\",0"`（指向 EXE 内嵌主图标资源 `1`，由 `build.rs` 已嵌入）。
  - `extract_exe_from_command(cmd: &str) -> Option<PathBuf>`：兼容带引号与不带引号命令行，解析回 exe 路径。
  - `paths_match_windows(a: &Path, b: &Path) -> bool`：按规范化 + 大小写不敏感比较路径。
  - `is_dev_target_path(exe: &Path) -> bool`：判断是否位于 `target\debug` 目录。
- **Windows `HKCU` 注册表读写与 Shell 通知（零管理员权限要求）**：
  - `register_file_associations(exe: &Path) -> anyhow::Result<()>`：
    1. `HKCU\Software\Classes\Gmtext.Document`：写入 `(Default) = "Gmtext Text Document"`、`DefaultIcon\(Default) = "\"<exe>\",0"`、`shell\open\command\(Default) = "\"<exe>\" \"%1\""`。
    2. `HKCU\Software\Classes\Applications\gmtext.exe`：写入 `FriendlyAppName = "Gmtext"`、`shell\open\command\(Default)`，并在 `SupportedTypes` 下写入 `.txt`、`.log`、`.md`、`.json`、`.toml`、`.yaml` 空值，使系统右键“打开方式”稳定列出 Gmtext。
    3. `HKCU\Software\Classes\<ext>\OpenWithProgids`：为每个预设扩展名写入 `Gmtext.Document = ""`。
    4. `HKCU\Software\Gmtext\Capabilities`：写入 `ApplicationName = "Gmtext"`、`ApplicationDescription`，并在 `FileAssociations` 子键写入 `<ext> = "Gmtext.Document"`。
    5. `HKCU\Software\RegisteredApplications`：写入 `Gmtext = "Software\\Gmtext\\Capabilities"`。
    6. 调用 `SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST, null(), null())` 立即通知资源管理器刷新文件关联与图标缓存。
  - `unregister_file_associations() -> anyhow::Result<()>`：
    - 清理上述 `RegisteredApplications` 条目、`Software\Gmtext`、`Software\Classes\Gmtext.Document`、`Software\Classes\Applications\gmtext.exe` 以及各 `<ext>\OpenWithProgids\Gmtext.Document`，并调用 `SHChangeNotify`。
  - `set_context_menu_enabled(enabled: bool, exe: &Path, label: &str) -> anyhow::Result<()>`：
    - 启用时写入 `HKCU\Software\Classes\*\shell\OpenWithGmtext`（`(Default) = label`、`Icon = "\"<exe>\",0"`、`command\(Default) = "\"<exe>\" \"%1\""`）；关闭时递归删除该键并调用 `SHChangeNotify`。
  - `query_integration_status() -> IntegrationStatus`：
    - 读取 `HKCU` 中 `Gmtext.Document` 命令与 `OpenWithGmtext` 状态，计算 `registered`、`path_mismatch`、`is_debug_build_path`。
    - 对预设 6 个扩展名依次调用 `AssocQueryStringW`（查询 `ASSOCSTR_EXECUTABLE` 与 `ASSOCSTR_FRIENDLYAPPNAME`），对比解析出的程序路径与当前/已注册 `gmtext.exe` 是否一致，得出精确的 `is_default` 与 `current_handler`（如 `Notepad` / `Gmtext`）。
  - `open_windows_default_apps() -> anyhow::Result<()>`：
    - 调用 `open::that("ms-settings:defaultapps?registeredAppUser=Gmtext")`；若系统版本不支持深链参数则自动回退到 `"ms-settings:defaultapps"`。

#### [NEW] `src/single_instance.rs`（通过 `src/lib.rs` 导出）

基于 Windows Named Pipe 的轻量单实例进程协调器（无锁文件残留、无防火墙端口弹窗）：

- **管道名称**：`\\.\pipe\Gmtext.SingleInstance.v1`
- **IPC 消息协议**（换行分隔 UTF-8 JSON）：
  ```rust
  #[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
  pub struct IpcOpenRequest {
      pub paths: Vec<PathBuf>,
      pub focus: bool,
  }
  ```
- **核心接口**：
  ```rust
  pub enum InstanceRole {
      Primary(SingleInstanceServer),
      ForwardedToPrimary,
  }

  pub fn acquire_or_forward(initial_paths: &[PathBuf]) -> InstanceRole
  ```
  - **主实例判定**：尝试调用 `CreateNamedPipeW(..., PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT, PIPE_UNLIMITED_INSTANCES, ...)`。
    - 若创建成功：成为主实例，启动后台常驻线程循环等待 `ConnectNamedPipe` → 读取 JSON 行并解析为 `IpcOpenRequest` 推入 `Arc<Mutex<VecDeque<IpcOpenRequest>>>` → `DisconnectNamedPipe` 继续服务后续双击请求。
    - 若返回 `ERROR_ACCESS_DENIED`：说明主实例已在运行。使用 `CreateFileW` 打开管道（若返回 `ERROR_PIPE_BUSY` 则短时 `WaitNamedPipeW` 重试），写入包含 `initial_paths` 与 `focus: true` 的 JSON 并 `FlushFileBuffers` 后返回 `InstanceRole::ForwardedToPrimary`。
  - **容错保底**：若系统受限导致管道创建与转发均失败，降级返回无状态 `Primary` 以确保软件始终能正常打开。
  - `SingleInstanceServer::drain_requests(&self) -> Vec<IpcOpenRequest>`：供主界面轮询消费。

#### [MODIFY] `src/lib.rs`

导出：
```rust
pub mod file_assoc;
pub mod single_instance;
```

---

### 3. 启动入口与 AppShell 事件联动

#### [MODIFY] `src/main.rs`

- 解析命令行参数 `initial_paths` 后、初始化 GPUI 窗口前执行：
  ```rust
  let single_instance = match gmtext::single_instance::acquire_or_forward(&initial_paths) {
      gmtext::single_instance::InstanceRole::Primary(server) => Some(server),
      gmtext::single_instance::InstanceRole::ForwardedToPrimary => return,
  };
  ```
- 将 `single_instance` 传入 `GmtextApp::new(...)`。

#### [MODIFY] `src/ui/app_shell.rs`

- 在 `GmtextApp` 结构体保存 `single_instance: Option<SingleInstanceServer>`（可统一由现有的 `start_tray_poller` 80ms 定时器一并轮询，或独立 `start_ipc_poller`）。
- 消费到 `IpcOpenRequest` 时：
  1. 若 `req.focus`，调用 `crate::ui::tray::show_and_focus_window(window)`（无论最小化还是隐藏到托盘都能瞬间恢复并置前）。
  2. 遍历 `req.paths`（规范化处理），按文件或文件夹分别调用 `self.open_file_path(&p, window, cx)` 或 `self.open_folder_path(p, cx)`。
- 订阅 `cx.observe_window_activation(window, ...)`:
  - 当窗口重新激活（如从 Windows“设置 → 默认应用”切换回来）且当前 `settings_modal` 处于可见状态时，自动调用 `settings_modal.update(cx, |sm, cx| sm.refresh_integration_status(cx))`，实时刷新 `.txt` 默认状态徽章。

---

### 4. 设置页 UI 与三语国际化

#### [MODIFY] `src/i18n.rs`

在 `Strings` 结构体新增并补齐 **简体中文 / English / 日本語** 三语文案，同时纳入 `all_locales_have_non_empty_strings` 单测校验：

- 分组与标题：`settings_grp_system_integration`（`"系统集成与默认应用"`）、`settings_file_assoc`（`"默认文件打开方式"`）、`settings_file_assoc_desc`（`"注册 Gmtext 为预设文本与代码格式的打开方式"`）
- 状态与标签：`assoc_status_default`（`"已是默认"`）、`assoc_status_other`（`"当前:"`）、`assoc_status_unregistered`（`"未在系统注册"`）、`assoc_status_registered`（`"已注册到系统"`）
- 提示信息：`assoc_path_mismatch_warn`（`"已注册程序路径与当前运行版本不一致，请更新注册路径"`）、`assoc_debug_path_notice`（`"当前运行自 target\\debug 开发目录，迁移到正式发布路径后需重新更新"`）
- 操作按钮：`assoc_open_default_apps`（`"在系统设置中设为默认"`）、`assoc_update_path`（`"更新注册路径"`）、`assoc_unregister`（`"移除关联"`）、`assoc_refresh`（`"刷新状态"`）
- 右键菜单项：`settings_context_menu`（`"资源管理器右键菜单"`）、`settings_context_menu_desc`（`"在任意文件右键菜单中添加「使用 Gmtext 打开」"`）、`assoc_context_menu_label`（`"使用 Gmtext 打开"` / `"Open with Gmtext"` / `"Gmtext で開く"`）
- 反馈文案：`assoc_feedback_registered`、`assoc_feedback_unregistered`、`assoc_feedback_ctx_enabled`、`assoc_feedback_ctx_disabled`、`assoc_feedback_failed`

#### [MODIFY] `src/ui/settings_modal/`

弹层已按职责拆开：`mod.rs` 持有 `SettingsModal`（`open` 与 `refresh_integration_status`），`state.rs` 持有 `integration_status` 与 `feedback`，`shell.rs` 绘制左侧栏反馈胶囊，`widgets.rs` 提供 `card_stacked_row` / `card_switch_row`，`integration.rs` 负责默认文件打开方式列表与关联动作，`sections/general.rs` 的 `render_general` 挂上系统集成卡片，`sections/mod.rs` 路由六个分区。

- 在 `SettingsModal` 持有 `integration_status: IntegrationStatus`：
  - `open(...)` 时刷新一次 `query_integration_status()`；
  - 提供 `pub fn refresh_integration_status(&mut self, cx: &mut Context<Self>)` 供窗口焦点恢复时自动触发；
  - 每次点击注册、更新路径、移除关联、切换右键菜单后立即同步刷新 `self.integration_status` 并更新左侧栏底部的反馈胶囊 `self.feedback`。
- 在 **`render_general`** 中（仅当 `self.integration_status.supported` 为 true 时渲染），位于 **「窗口与会话」** 卡片下方新增第三张卡片 **`settings_grp_system_integration`**：
  - **第 1 行（堆叠行 `card_stacked_row`）— 默认文件打开方式**：
    - 顶部展示预设 6 个扩展名状态胶囊（`.txt` 首位加粗高亮）：已是默认显示主色勾选胶囊，未设默认以柔和中性胶囊标注当前处理程序（如 `.txt · Notepad`）。
    - 若存在 `path_mismatch` 或 `is_debug_build_path`，展示紧凑提示条。
    - 底部操作条：主色按钮 **「在系统设置中设为默认」**（自动执行 `register_file_associations` 并跳转 `ms-settings:defaultapps?registeredAppUser=Gmtext`）、路径不一致时显示 **「更新注册路径」** 按钮、已注册时显示 **「移除关联」** 按钮，以及右侧紧凑刷新图标按钮。
  - **第 2 行（内联开关行 `card_switch_row`）— 资源管理器右键「使用 Gmtext 打开」**：
    - 绑定 `self.integration_status.context_menu_enabled`，切换时实时读写 `HKCU` 并刷新状态与操作反馈。

---

## 验证计划

### 自动化测试

运行完整编译、全量单元/集成测试及零警告 Clippy 检查：

```powershell
cargo check --all-targets && cargo test && cargo clippy --all-targets -- -D warnings
```

新增单元测试覆盖：
1. `file_assoc::tests`：
   - `build_open_command_quotes_spaces_and_args`（含空格与中文路径命令拼装）
   - `extract_exe_from_command_parses_quoted_and_unquoted`（命令字符串提取可执行路径）
   - `paths_match_windows_is_case_insensitive`（Windows 路径大小写不敏感规范化比对）
   - `is_dev_target_path_detects_cargo_debug`（`target\debug` 目录识别）
2. `single_instance::tests`：
   - `ipc_request_json_roundtrip_handles_cjk_and_spaces`（IPC 负载 JSON 编解码与特殊字符路径往返）
3. `i18n::tests::all_locales_have_non_empty_strings`：验证新增全部三语字段非空。

### 手工验证流程（Windows 11）

1. **注册与默认设置**：运行 `cargo run`，按 `Ctrl+,` 进入 **通用 → 系统集成与默认应用**，确认能准确识别 `.txt` 当前默认程序（如记事本）。
2. **跳转系统默认应用并自动回刷**：点击 **「在系统设置中设为默认」** → 系统直接打开 Gmtext 的默认应用关联页 → 将 `.txt` 设为 Gmtext → 切回 Gmtext 窗口 → 确认 `.txt` 胶囊自动变为 **「已是默认」**（无需手动点刷新）。
3. **单实例复用与托盘唤醒**：保持 Gmtext 运行（再测试关闭窗口隐藏到系统托盘后），在资源管理器双击任意 `.txt` 文件 → 确认不会重复开新窗口，主窗口立即恢复并置前，文件在新标签页中打开。
4. **资源管理器右键菜单与清理**：开启 **资源管理器右键菜单** 开关 → 右键任意文件确认出现带 Gmtext 图标的 **「使用 Gmtext 打开」** → 关闭开关确认菜单消失；点击 **「移除关联」** 确认 `HKCU` 注册表项清理干净。
