# VNDB-GUI (Rust + CPUI 原生重写版)

<a name="project-top"></a>

<p align="center"><img src=".github/readme-banner.svg" width="100%" alt="Desktop / Rust — From VNDB to filename"></p>

<p align="center"><a href="#guide-1">功能特点</a> &nbsp; · &nbsp; <a href="#guide-2">文件名格式</a> &nbsp; · &nbsp; <a href="#guide-3">开发与运行</a></p>

> VNDB 视觉小说文件名生成器 — 基于 [VNDB API v2 (kana)](https://api.vndb.org/kana) 的桌面工具，自动生成标准化的文件名。
> 本仓库为原 [VNDB-GUI](https://github.com/100pangci/VNDB-GUI)（Python + customtkinter）的 **Rust + CPUI 0.4.3** 原生桌面重写版。

![License](https://img.shields.io/badge/License-MPL--2.0-orange)
![Platform](https://img.shields.io/badge/Platform-Windows%20%7C%20Linux-lightgrey)

---

<a name="guide-1"></a>

## ✨ 功能特点

- **🔍 智能搜索** — 输入 VNDB ID（`v2622`、`V2622` 和 `2622` 均可）或游戏标题，获取作品信息及发行记录。发行列表每页最多 100 条，最多读取 5 页
- **📋 多结果选择** — 标题搜索最多请求 10 个候选。只有一个匹配时直接加载，多个匹配时弹出候选列表
- **🔄 双列布局** — 左列收录含非中文语言的发行，右列收录含中文的发行。多语言版可能同时出现。两列选中同一发行 ID 时，可打开「合并语言标签」
- **🧠 智能排序** — 非中文发行优先按日语语言排序，再按日期降序排列；中文发行按日期降序排列
- **🏷️ 文件名生成** — 自动生成标准格式文件名：

  ```
  [开发商][发售日期]原版标题[vID][平台][汉化组][汉化补丁日期][语言标签]
  ```

- **📋 一键复制** — 点击「一键复制」按钮将文件名复制到剪贴板
- **📋 简要标题** — 点击「复制简要标题」按当前标题模式复制 `【汉化组】标题`，汉化组为空时只复制标题
- **🔗 页面链接** — 「复制页面链接」按钮：单击复制 VNDB 页面地址，3 秒内再次点击用浏览器打开
- **🛡️ 非法字符替换** — Windows 非法字符自动替换为全角等效字符（`:?/\*"<>|`），可通过开关自由关闭

### 高级功能

- **🎭 标题模式切换** — 可选择使用「游戏原名」或「发行版标题」作为文件名中的标题
- **✏️ 汉化组手动编辑** — 汉化组名称支持自由编辑修改，预览实时更新
- **🧩 自定义拼接格式** — 通过底栏按钮打开格式编辑器，使用 `{developer}` `{date}` `{title}` `{vid}` `{platform}` `{group}` `{patch_date}` `{language}` 等变量自由组合文件名格式，点击变量标签会将变量追加到格式末尾；输入框内的编辑快捷键（剪切 / 复制 / 粘贴 / 撤销等）仍可正常使用
- **🗂️ 多格式模板** — 可保存多个拼接格式模板并随时切换，双击模板名即可重命名，支持新建 / 删除，全部持久化保存
- **🌓 主题切换** — 默认跟随系统自动切换深色/浅色模式，也可通过顶栏开关手动覆盖
- **💾 配置持久化** — 主题、配色和自定义格式模板自动保存到 `~/.vndb-gui/config.json`，重启后恢复
- **⛔ 错误处理** — 网络超时、连接失败、未找到、请求频率限制等均有友好提示

<a name="guide-2"></a>

## 📁 文件名格式

```
[developer][YYYYMMDD]original_title[vVNDB_ID][platform][group][patch_date][language]
```

示例：

```
[ゆずソフト][20160729]千恋＊万花[v19073][Windows][落樱汉化组][20171111][CHS]
```

### 选择发行与日期

- 基础发行优先取左列，左列没有选中项时取右列。点击中文发行可填入已知的汉化组和补丁日期。切换到信息不全的版本时，缺少的字段可能沿用上一次的值，请核对预览。
- 默认格式下，缺少开发商、发售日期、平台或汉化组时显示 `[NO DATA]`，补丁日期为空时省略这一段。只知道年份或月份的日期用 `00` 补齐，例如 `2024-05` 显示为 `20240500`。多平台以 `_` 相连。
- 自定义模板仅含 `{date}` 而不含 `{patch_date}` 时，日期跟随当前操作的发行列。同时使用两项时，`{date}` 取基础发行日期，`{patch_date}` 取补丁日期。自定义模板中的括号是固定文本，字段为空时仍会保留。
- `{vid}` 自带小写 `v` 前缀。示例模板 `[{developer}]{title}[{vid}]` 无需再写一个 `v`。未知变量会原样保留。

<a name="guide-3"></a>

## 🚀 开发与运行

### 环境要求

- [Rust](https://www.rust-lang.org/) 1.89 或更高版本（stable）
- Windows 10+：需安装 Visual Studio Build Tools 的「使用 C++ 的桌面开发」工作负载（MSVC 工具链）
- Linux：glibc 2.28+
- **不再需要 Node.js / npm，也不再依赖 WebView2 / WebKitGTK**

### Linux 运行依赖

CPUI 使用原生窗口系统（X11 / Wayland）并在 CPU 上完成渲染，运行时需要以下系统库（常见桌面发行版通常已预装）：

- `libx11-6`、`libx11-xcb1`、`libxcb1`
- `libxkbcommon0`、`libxkbcommon-x11-0`
- `libwayland-client0`
- `fontconfig`

中文界面需要可用的 CJK 字体（例如 `fonts-noto-cjk`，或发行版自带的中文字体）。若使用系统文件对话框，还需安装 `zenity` 或 `kdialog`（可选）；打开外部链接需要系统提供 `xdg-open`（通常来自 `xdg-utils`）。

CPUI 的 Linux 剪贴板依赖 X11 / XWayland；在纯 Wayland 且未启用 XWayland 的会话中，复制 / 粘贴功能不可用。

CPUI 官方支持基线为 glibc 2.28；在较新发行版上本地构建的产物会要求构建机自身的 glibc 版本。正式发布产物由 CI 在 AlmaLinux 8 容器中构建，以保持兼容基线。更多打包说明见 CPUI 官方[分发指南](https://cpui.io/guides/distribution/)。

### 运行（开发模式）

```bash
cargo run --manifest-path app/Cargo.toml
```

### 构建（release）

```bash
cargo build --release --locked --manifest-path app/Cargo.toml
```

产物位于 `app/target/release/`：Windows 为 `vndb-gui.exe`，Linux 为 `vndb-gui`。

### 打包（便携版）

Windows：

```bat
build_gui_exe.bat
```

生成单文件便携版 `release\VNDB-GUI.exe`；设置环境变量 `VNDB_GUI_VERSION`（如 `v1.0.5`）时生成 `release\VNDB-GUI-v1.0.5.exe`。构建前请关闭正在运行的 VNDB-GUI，否则 Windows 会锁定旧 exe 导致覆盖失败。

Linux：

```bash
chmod +x build_gui_linux.sh
./build_gui_linux.sh
```

生成单文件便携版 `release/VNDB-GUI`；设置 `VNDB_GUI_VERSION` 时生成 `release/VNDB-GUI-v1.0.5`。

`VNDB_GUI_VERSION` 同时用于程序内版本号显示；未设置时读取 `version.txt`（当前为 `dev`）。两个打包脚本均按 CPUI 分发指南启用 fat LTO、单 codegen unit 与符号剥离。

### CI 发布

[构建工作流](.github/workflows/release.yml) 在 push 和 Pull Request 时运行 `cargo test --manifest-path app/Cargo.toml --locked`。推送 `v*` 标签时，GitHub Actions 还会构建并上传两个便携版产物：

- `vndb-gui-vX.Y.Z-windows.exe`
- `vndb-gui-vX.Y.Z-linux`

Linux 产物在 AlmaLinux 8 容器（glibc 2.28）中构建，以保持 CPUI 的 Linux 兼容基线；CI 同时会校验产物导入的最高 `GLIBC_*` 符号版本。

## 📂 项目结构

```
VNDB-GUI-Rs/
├── app/                        # Rust crate（cargo 可执行目标 vndb-gui）
│   ├── src/                    # CPUI 界面、VNDB 客户端、配置与版本模块
│   ├── vendor/
│   │   ├── cpui/               # 内置的 CPUI 副本（打过补丁，见下方说明）
│   │   └── patches/            # 补丁文件，升级 CPUI 时按顺序重放
│   ├── build.rs                # VNDB_GUI_VERSION 注入 + Windows 图标嵌入
│   ├── icons/                  # 应用图标（Windows 资源 icon.ico、窗口图标 64x64.png）
│   └── Cargo.toml
├── scripts/
│   ├── update_cpui.sh          # 检查/更新内置 CPUI 并重放补丁
│   └── test_update_cpui.sh     # 离线验证 CPUI 补丁重放与回滚
├── .github/workflows/
│   ├── release.yml             # 推送 tag 时构建并发布
│   └── update-cpui.yml         # 每日检查 CPUI 更新，自动提 PR
├── build_gui_exe.bat           # Windows 便携版构建脚本
├── build_gui_linux.sh          # Linux 便携版构建脚本
├── version.txt                 # 本地版本号（dev）
├── CHANGELOG.md
├── LICENSE
└── README.md
```

原 Vue 前端（`src/`、`package.json` 等）与 Tauri 配置已在迁移完成后删除，仓库只保留 Rust 源码。

### 内置 CPUI 与自动更新

右键菜单需要读取输入框选区并触发剪切 / 复制 / 粘贴，而 CPUI 的公开接口没有暴露这些操作。项目因此把 CPUI 复制到 `app/vendor/cpui`，在 `app/vendor/patches/cpui-text-edit.patch` 中补充了最少的公共接口（`Ui::text_input_selection`、`Ui::edit_text_input`、`Ui::selected_label_text`），`Cargo.toml` 以 `path` 依赖引用这份副本。

`.github/workflows/update-cpui.yml` 每天检查 crates.io。更新脚本先在临时目录重放补丁；上下文变化时，以当前锁定的上游版本做三方合并。成功后会同步补丁基线和 `Cargo.lock`，通过 fmt、Clippy 和测试才开 PR。若补丁确实冲突，或编译、测试不通过，保留原版本、补丁和锁文件，并在日志指出失败位置。不跳过补丁，也不直接推默认分支。

可用 `bash scripts/test_update_cpui.sh` 离线验证补丁重放和回滚。合并前仍请检查右键编辑、选区与剪贴板行为。

## 🏗️ 技术架构

| 层 | 技术 | 职责 |
|----|------|------|
| 桌面界面 | CPUI 0.4.3（原生窗口 + CPU 软件渲染） | 窗口、输入、控件渲染、主题、剪贴板等系统集成 |
| 业务层 | Rust | VNDB API 请求、搜索与排序、文件名生成、配置持久化、打开外链 |

界面与业务逻辑全部编译进同一个原生可执行文件，不包含 WebView、浏览器运行时或 Node.js 依赖。

### 性能实测（Windows，非保证）

同一台 Windows 机器上的实测结果（窗口客户区均为 1200×925 物理像素，即 960×740 逻辑像素）。采样口径：共 3 次启动，每次将窗口调整到相同尺寸并在空闲 5 秒后采样一次（不是两个时点的对比）。

| 指标 | 实测值 |
|------|--------|
| 进程树私有内存 | 201.30 → 4.39 MiB |
| 工作集合计 | 369.98 → 24.07 MiB |
| 进程数 | 7 → 1 |

以上数据仅代表该测试环境，不构成性能保证。

### 错误处理

| 搜索结果 | 处理方式 |
| --- | --- |
| `SearchOutcome::Vn` | 加载当前作品及发行记录 |
| `SearchOutcome::Multiple` | 显示候选列表，选择后按 ID 查询 |
| 没有匹配或 API 返回 404 | 提示未找到作品 |
| API 返回 429 | 提示请求过于频繁，稍后再试 |
| 连接失败或请求超时 | 显示网络错误，单次请求超时为 15 秒 |

### 平台映射

VNDB API 返回的平台代码（如 `win`）自动映射为完整名称：`win → Windows` · `lin → Linux` · `mac → MacOS` · `swi → Switch` · `ps4 → PlayStation 4` 等（共 20+ 平台）。

### 语言解析

- `zh-Hans` → `CHS`（简体中文）
- `zh-Hant` → `CHT`（繁体中文）
- `zh` → `CHS`（默认简体）
- 其他语言代码转为大写，例如 `ja` → `JA`。多语言标签按顺序去重，用 `&` 连接。合并模式下先列非中文，再列中文，例如 `EN&CHS&CHT`

## 🔗 数据来源

所有数据来自 [VNDB](https://vndb.org/) 的 [API v2 (kana)](https://api.vndb.org/kana)。

## 📜 许可证

本项目使用 [Mozilla Public License Version 2.0](https://mozilla.org/MPL/2.0/) (MPL-2.0) 开源协议。

桌面界面框架 [CPUI](https://github.com/DEEIX-AI/cpui) 使用 Apache-2.0 许可；分发二进制时请保留其 `LICENSE` / `NOTICE` 中的版权与许可声明。

---

<p align="center"><a href="https://github.com/100pangci">100pangci</a> &nbsp; · &nbsp; <a href="#project-top">↑ VNDB-GUI-Rs</a></p>
