# Trans 开发文档

[使用与构建](../README.md) · [窗口行为与容器机制](window-behavior.md) · [开发与验证记录](validation-history.md)

## 从功能查找源码

程序从 [main.rs](../src/main.rs) 进入 [app/startup.rs](../src/app/startup.rs)，创建主窗口并启动消息循环。窗口过程在 [messages.rs](../src/app/messages.rs) 接收 Win32 消息，应用事件由 [actions.rs](../src/app/actions.rs) 处理。

| 要修改的功能 | 主要入口 |
| --- | --- |
| 主窗口和页面 | [应用状态](../src/app/mod.rs) · [控件创建与可见性](../src/app/controls.rs) · [窗口布局](../src/app/layout.rs) · [迷你模式](../src/app/mini.rs) |
| 设置与偏好 | [设置交互](../src/app/preferences.rs) · [配置读写](../src/config/settings.rs) · [快捷键](../src/config/hotkey.rs) · [语言](../src/config/localization.rs) |
| Windows 集成 | [开机自启](../src/platform/autostart.rs) · [托盘](../src/platform/tray.rs) · [任务栏](../src/platform/taskbar.rs) |
| 界面绘制 | [控件](../src/ui/) · [主题与绘制](../src/ui/theme/) · [重绘调度](../src/ui/redraw.rs) |
| 窗口选择与列表 | [目标窗口与列表刷新](../src/app/targets.rs) · [搜索](../src/window/search.rs) · [图标与隐私名称](../src/window/presentation.rs) |
| 窗口状态与恢复 | [透明度控制](../src/window/control.rs) · [窗口事件](../src/window/events.rs) · [置顶](../src/window/topmost.rs) · [独立容器](../src/window/container.rs) |

## 构建与资源

- [构建脚本](../build.rs)从 [Windows 资源](../assets/windows/) 读取清单和资源定义，嵌入[应用图标](../assets/icons/)与 [Lucide 许可](../assets/lucide/)。资源定义中的文件名相对于 `assets/`，版本资源由构建脚本生成。
- [图标生成脚本](../scripts/create-icon.ps1)将 PNG 和 ICO 写入 `assets/icons/`。
- 仅需编译时使用[源码构建命令](../README.md#从源码构建)。[发布脚本](../scripts/build-release.ps1)调用[版本处理脚本](../scripts/release-version.ps1)，默认递增补丁版本并离线构建。成功后，新的 `dist/release-yyyyMMdd-HHmmss/` 目录包含 `Trans.exe` 和 `Trans.exe.sha256`。

## 测试与本地产物

Rust 单元测试与对应模块放在一起。跨控件的检查集中在[窗口缩放测试](../src/app/resize_tests.rs)与[绘制测试](../src/ui/theme/rendering_tests.rs)。

[测试脚本](../scripts/tests/)独立于发布流程。`test-release-version.ps1` 默认将临时数据写入 `target/tests/`。`test-win32.ps1` 和 `test-window-operations.ps1` 需要指定 `-ExePath` 与 `-ArtifactDirectory`，会启动程序并操作窗口。检查结果宜写入各自独立的临时目录。

`test-window-operations.ps1` 默认检查普通模式（`-Scenario Direct`）。其他场景由[容器检查脚本](../scripts/tests/container-checks.ps1)执行，使用专门启动的合成窗口。每次运行都要使用新的输出目录。

| `-Scenario` | 重点检查 |
| --- | --- |
| `Embedded`、`Layered` | 独立托管、初始透明度和色键、反复重置样式、调整大小、隐藏与重现、解除与恢复 |
| `NativeMenu`、`NoRedirection` | 自动跳过不适合嵌入的窗口、手动切换兼容联动、保留菜单及窗口样式。后者只模拟窗口样式，不能代替真实 GPU 画面验证 |
| `Minimized`、`Maximized` | 最小化或最大化时接管、内容交互、退出及还原后的普通尺寸 |
| `TargetClose`、`LinkedClose` | 目标先关闭后能自动移除外框和列表项 |

`target/` 存放可重建的编译缓存与临时输出，`dist/` 存放各次发布包，`.local/` 存放需要单独保留的本地资料。这三个目录均由 Git 忽略。

## 历史专题

历史文档保留当时的版本、命令和文件名，正文中的源码链接指向当前对应实现。当前行为以[项目说明](../README.md)和现有代码为准。

- [2026-11-07 代码审查](archive/code-review-20261107.md) · [圆角逻辑](archive/rounded-corners-review-20261107.md) · [停止响应排查](archive/crash-investigation-20261107.md)
- [2026-11-04 窗口缩放与重绘](archive/code-review-20261104.md)
- [2026-10-16 代码审阅](archive/code-review-20261016.md)
- [窗口透明度实现参考分析](archive/reference-analysis.md)
