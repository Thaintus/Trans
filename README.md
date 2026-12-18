<div align="center">

<img src="assets/trans.svg" width="84" height="84" alt="Trans 图标" />

# Trans

**轻量原生 Windows 窗口透明度与桌面悬浮管理工具**

纯 **Rust + 原生 Win32 API** 构建 · 零框架依赖 · 单文件便携运行 · 支持中英双语

[![Release](https://img.shields.io/github/v/release/Thaintus/Trans?display_name=tag&label=Release&color=266cd9)](https://github.com/Thaintus/Trans/releases/latest)
[![Platform](https://img.shields.io/badge/Windows-10%20%2F%2011%20x64-0078d4?logo=windows&logoColor=white)](#快速开始)
[![Rust](https://img.shields.io/badge/Rust-1.82%2B-orange?logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![Native Win32](https://img.shields.io/badge/UI-Native_Win32-1f2937)](#核心特性)
[![Portable](https://img.shields.io/badge/Binary-Single_EXE_%3C1MB-22c55e)](https://github.com/Thaintus/Trans/releases/latest)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

[下载 Windows 版](https://github.com/Thaintus/Trans/releases/latest) · [核心特性](#核心特性) · [快速开始](#快速开始) · [窗口管理](#窗口管理) · [迷你模式](#迷你模式) · [兼容性](#兼容性与注意事项) · [从源码构建](#从源码构建) · [反馈问题](https://github.com/Thaintus/Trans/issues)

</div>

---

## 简介

Trans 是一款面向 **Windows 10 / 11 x64** 的原生窗口透明度工具。拖一下准星或搜一下标题，就能为桌面上的任意窗口单独调节透明程度、置顶或隐藏任务栏图标，并用一个全局快捷键随时全部还原。

程序仅直接调用 `windows-sys` 原生系统接口，不依赖 Electron、WebView2 或任何第三方运行库，单个 `< 1 MB` 的 `Trans.exe` 双击即用，兼顾极低内存占用与高分屏清晰显示。

---

## 核心特性

- **极简原生，单文件便携**：纯 Rust + 原生 Win32 界面，无安装器、无额外 DLL，原生适配 Per-Monitor HiDPI 与 Windows 11 系统圆角，内置中文 / English 界面切换。
- **灵活选窗与多窗独立调节**：支持左上角准星拖拽拾取桌面窗口，或通过搜索框按窗口标题 / 进程 ID（PID）筛选；同时管理多个窗口并独立调节透明度（`0%` 完全不透明 ～ `100%` 完全透明），附带 5 档可自定义预设。
- **全局一键恢复**：默认快捷键 `Ctrl + Shift + R`（可自定义或停用）一键还原全部已管理窗口，即便目标窗口已被调至完全透明也能安全找回。
- **窗口增强与安全还原**：右键菜单一键控制目标窗口**置顶**、**隐藏任务栏按钮**与**独立容器托管（实验性）**；移除窗口或正常退出 Trans 时自动还原所有改动。
- **横 / 竖双形态迷你模式**：一键收拢为贴边竖条或横向悬浮条，普通界面与两种迷你布局各自记住位置与大小，工具栏随窗口宽度自适应显示。
- **隐私模式与日常常驻**：支持列表匿名代号显示与顶部窗口名一键隐藏；支持关闭至系统托盘与当前用户开机自启。

---

## 快速开始

1. 前往 [Releases](https://github.com/Thaintus/Trans/releases/latest) 页面，在 **Assets** 中下载 `Trans.exe`（若旧版正在运行，先从系统托盘右键退出），双击即可启动。
2. **选择窗口**：按住左上角准星拖到目标窗口松开，或在搜索框输入窗口名称 / 进程 ID（PID）添加。
3. **调节透明度**：拖动滑块或点击预设百分比按钮（**`0%` 完全不透明，`100%` 完全透明**）；再次选窗即可为其他窗口分别设置。
4. **随时恢复**：点击「恢复当前」撤销单个窗口，或按默认全局快捷键 **`Ctrl + Shift + R`** 一键恢复全部窗口。

> 默认关闭主窗口后 Trans 会留在系统托盘。右键托盘图标选择**打开**可回到普通界面，选择**退出**会先尝试恢复全部已管理的窗口。

<details>
<summary><b>展开查看：校验下载文件 SHA-256 哈希</b></summary>

在下载目录打开 PowerShell，运行以下命令并与同版本发布页中的 `Trans.exe.sha256` 比对：

```powershell
Get-FileHash .\Trans.exe -Algorithm SHA256
```

</details>

---

## 窗口管理

| 操作目标 | 操作方式 | 说明 |
| :--- | :--- | :--- |
| **切换调节对象** | 单击列表中的窗口 | 顶部与滑块切换为该窗口当前状态 |
| **唤出目标窗口** | 普通模式下双击列表项 | 将对应窗口切回前台 |
| **置顶 / 取消置顶** | 右键列表项 → 选择「置顶」 | 再次右键可取消；列表项图标直观标识当前状态 |
| **隐藏任务栏按钮** | 右键列表项 → 选择「隐藏」 | 窗口仍在桌面显示，已固定的任务栏快捷方式不受影响 |
| **独立容器托管** | 右键列表项 → 选择「启用容器」 | 实验功能，用于应对会自行重置透明度的窗口 |
| **停止管理并还原** | 右键列表项 → 选择「移除」 | 尝试还原对该窗口所做的全部更改 |
| **调节 Trans 自身** | 普通界面右下角滑块 / 窗口名旁图钉 | 分别调节 Trans 自身透明度与自身置顶状态 |

> 窗口管理列表仅保留本次运行记录；重启 Trans 或目标应用销毁并重建窗口后，需重新选窗。

---

## 迷你模式

点击普通界面左下角齿轮旁的**收拢按钮**即可切换至上次使用的迷你布局（首次默认为竖版）；点击迷你工具栏中一横一竖双窗叠放图标可在**竖版**与**横版**之间自由切换。

- **尺寸与记忆**：普通窗口、竖版迷你（客户区最小 `35 × 150` 逻辑像素）与横版迷你（客户区最小 `150 × 35` 逻辑像素）各自独立记住窗口大小与位置。
- **竖版迷你**：适合贴靠桌面侧边。准星位于列表顶部，调节页滑块向上拖动增加透明度；开启「展示图标」后，最窄状态仅显示居中应用图标，拉宽后逐步呈现窗口名称。
- **横版迷你**：适合横向悬浮条摆放。左侧准星添加窗口，双击列表项进入调节页，向右拖动滑块增加透明度；点击左侧打开按钮可唤出窗口，点击右侧返回按钮或按 `Esc` 返回列表。
- **宽度自适应工具栏**：迷你列表最窄时仅保留置顶图钉；拉宽后依次显现横竖切换按钮、展开按钮与 Trans 自身透明度滑条。横版将工具组统一靠右排布，竖版在宽度充足时将展开/切换靠左、置顶/滑条靠右。调节页同样支持切换方向（窗口过窄时需先拉宽）。

点击迷你列表中的**展开按钮**或右键系统托盘选择**打开**，即可随时返回普通界面。

---

## 设置、开机自启与隐私模式

点击普通界面左下角齿轮打开设置面板，可配置界面语言（中 / 英）、关闭至托盘行为、5 个透明度预设档位及全局恢复快捷键（修改预设或快捷键后点击对应「保存」生效）。配置文件保存于：

```text
%APPDATA%\Trans\settings.ini
```

### 开机自启

默认关闭。在「基础配置」中勾选后，当前用户登录 Windows 时将按上次使用的窗口布局自动打开 Trans；取消勾选即可移除启动项。

<details>
<summary><b>展开查看：移动或重命名 Trans.exe 后的启动项说明</b></summary>

- 移动或重命名 `Trans.exe` 后，若设置页显示「开机自启（旧路径）」，先取消勾选再重新勾选即可更新为当前路径。
- 若此前登记自启时使用了自定义文件名、移动后提示启动项被占用，可在原路径用原文件名打开一次 Trans 取消自启，再在新位置重新开启。
- 若曾在 Windows 系统设置「启动应用」中手动禁用了 Trans，需在系统该处重新启用。

</details>

### 隐私模式

- 启用「隐私模式」后，普通列表、迷你列表与迷你调节页都会用匿名代号替代真实窗口名称。
- 搜索候选列表与普通界面顶部的当前窗口名称仍保留真实标题；如需一并隐藏顶部名称，可点击标题旁的**眼睛按钮**快速切换。

---

## 兼容性与注意事项

- **管理员权限应用**：当目标应用以管理员身份运行时，普通权限启动的 Trans 可能无法对其生效。请先恢复已管理窗口并正常退出 Trans，再以管理员身份启动 Trans。
- **独立容器（实验功能）**：部分应用会主动重置窗口透明样式，可右键列表项尝试「启用容器」（仅支持原本不透明的窗口；弹窗、输入法或全屏表现可能因应用而异）。使用完毕请通过「取消容器」或正常退出 Trans 释放，强制结束进程可能导致嵌入窗口随之关闭。详细机制见 [窗口行为与容器机制](docs/window-behavior.md)。
- **完全透明时的输入**：窗口调至 `100%` 透明后仍可能接收鼠标输入；若全局恢复快捷键已停用，可通过系统托盘菜单选择**打开**，再点击**恢复全部**。

---

## 从源码构建

### 环境要求

- Windows 10 / 11 x64
- Rust MSVC 工具链（**1.82 或更高版本**）
- Visual Studio C++ Build Tools 与 Windows SDK

### 编译命令

在仓库根目录执行：

```powershell
cargo build --release --locked --target x86_64-pc-windows-msvc
```

构建产物位于 `target\x86_64-pc-windows-msvc\release\Trans.exe`。若构建时提示找不到资源编译器，可将环境变量 `RC` 设置为 Windows SDK 中 `rc.exe` 的完整路径后重试。

### 项目结构概览

```text
Trans/
├── Cargo.toml / Cargo.lock   # 极简依赖清单（仅 windows-sys）与体积优化配置
├── build.rs                  # 嵌入应用图标、清单与版本资源
├── assets/                   # 应用图标、DPI 清单与第三方图标许可
├── docs/
│   └── window-behavior.md    # 界面绘制、置顶状态同步与独立容器机制说明
└── src/
    ├── main.rs / app.rs      # 应用入口、消息循环与主窗状态协调
    ├── window_control.rs     # 透明度快照、状态管理与整体恢复
    ├── window_container.rs   # 独立容器宿主、嵌入与顶层联动实现
    ├── window_topmost.rs     # 置顶状态读取与后台同步
    ├── window_search.rs      # 窗口枚举、标题与 PID 搜索
    ├── picker_overlay.rs     # 准星拖拽选窗与高亮覆盖层
    ├── mini_list.rs          # 横 / 竖双形态迷你列表与调节页
    ├── settings.rs / settings_panel.rs # 持久化配置与设置面板
    ├── hotkey.rs / tray.rs / taskbar.rs / autostart.rs # 快捷键、托盘、任务栏与自启
    └── ui_theme.rs / localization.rs   # 原生 Win32 矢量绘制与中英双语资源
```

---

## 开源许可

Trans 基于 [MIT License](LICENSE) 开源。

图标致谢：选窗准星与刷新图标来自 [Lucide](https://lucide.dev/)，对应许可文件见 [focus 图标许可](assets/lucide-focus-LICENSE.txt) 与 [rotate-cw 图标许可](assets/lucide-rotate-cw-LICENSE.txt)。
