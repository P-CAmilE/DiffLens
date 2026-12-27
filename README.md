<p align="center">
  <img src="assets/icon.png" width="128" height="128" alt="DiffLens 图标">
</p>

<h1 align="center">DiffLens</h1>

<p align="center">
  <b>看清每一处改动，只提交你选中的代码。</b><br>
  DiffLens 是一款用 Rust 和 CPUI 构建的原生 Git 桌面工具。<br>
  并排审阅代码、追溯提交历史，按文件、变更块或单行选择本次提交的内容。
</p>

<p align="center">
  <a href="LICENSE"><img alt="许可证 GPLv3" src="https://img.shields.io/badge/license-GPLv3-blue.svg"></a>
  <img alt="macOS 14 及以上" src="https://img.shields.io/badge/macOS-14%2B-lightgrey.svg">
  <img alt="Windows x64" src="https://img.shields.io/badge/Windows-x64-lightgrey.svg">
  <img alt="Rust 1.89 及以上" src="https://img.shields.io/badge/Rust-1.89%2B-orange.svg">
  <img alt="CPUI 0.4.3" src="https://img.shields.io/badge/CPUI-0.4.3-orange.svg">
</p>

<p align="center">
  <a href="#启动"><b>快速启动</b></a> ·
  <a href="#功能"><b>功能概览</b></a> ·
  <a href="#工作区布局"><b>工作区布局</b></a> ·
  <a href="#默认快捷键"><b>默认快捷键</b></a>
</p>

![DiffLens 工作区，展示文件变更、并排代码差异和 Git 提交历史](assets/shortcut.png)

## 启动

在本工作区中可以直接打开 `target/release/DiffLens.app`。首次启动后把仓库目录拖进窗口，或从「文件」菜单添加一个或多个项目。用 ⌘/ 查看和更改快捷键，Windows 和 Linux 用 Ctrl+/。

源码构建需要 Rust 1.89 或更新版本、Git，以及与本项目同级的 `../cpui` 源码。macOS 还需 Xcode 命令行工具和 Python 3。构建不依赖上游项目目录。

```sh
cargo run --locked
cargo run --locked -- --single /path/to/repo
cargo run --locked -- --add /path/to/repo /path/to/another
cargo build --release --locked
./scripts/build-macos.sh
```

不带参数打开主窗口。单个目录默认打开独立窗口，多个路径加入主窗口。文件路径在主窗口打开，文件属于仓库时会一并加载仓库。重复打开同一个仓库会激活其独立窗口。macOS 打包脚本仅在构建目录生成本机签名的应用。包内的 `Contents/Resources/difflens` 默认在独立窗口打开当前目录。也可使用 Finder 的「服务 → Open in DiffLens」。

### 从 macOS 构建 Windows x64 单文件版

运行 `./scripts/build-windows-static.sh`，输出为 `target/release/DiffLens-x64.exe`。首次构建需联网，脚本通过 rustup 添加 x64 MSVC 目标，并将校验过的微软静态库与 SDK 缓存在 `target/msvc-sdk`。可用 `DIFFLENS_MSVC_SDK` 指定缓存目录。

发布时只需复制 EXE。程序静态链接 C/C++ 运行库，使用 Windows 自带的系统组件。仓库操作需要 Windows 上可以调用 Git。

应用图标的源文件是方形的 `assets/rust-style.png`。更换后，在 macOS 上运行 `./scripts/build-icons.sh` 生成 `assets/icon.png`、`assets/icon.ico` 和留有 Dock 边距的 `assets/icon-macos.png`，再构建应用。窗口和应用内图标使用 ICO 中的 PNG，Windows 构建会将这组图标嵌入 EXE 的资源表，macOS 打包会从 `icon-macos.png` 生成多尺寸 ICNS。可单独运行 `python3 scripts/check-windows-icon.py target/release/DiffLens-x64.exe` 核对 EXE 里的图标和分段堆清单。

## 功能

- 并排和单栏 diff、词级高亮、折叠、自动换行、忽略空白、图片比较、冲突处理、Blame、工作区编辑和自动保存。
- 按文件、变更块或行选择提交内容，支持暂存区模式、Amend、撤销、回滚、Stash、提交历史、分支、标签、远程仓库和 Git 图。
- 多项目分组、顶部标签、跨仓库搜索、文件树、布局切换、项目终端、SSH 仓库和外部编辑器。AI 提交说明支持本地命令行工具和兼容 OpenAI 的 API，提交审查使用命令行工具。
- Markdown 渲染与编辑、表格、数学公式、Mermaid、HTML 和 PDF 导出。内置主题、主题导入导出、中英文、快捷键导入导出。

## 工作区布局

- 欢迎页可打开本地仓库、克隆 HTTPS 或 SSH 仓库、连接远程 SSH 工作区，或从最近打开的本地仓库中选择。克隆时选择父目录，Git 在其中新建与仓库同名的子目录。
- 默认采用自适应布局。窗口宽度达到 1600 个逻辑像素时分列显示文件、变更和预览，低于 1600 时文件和变更共用侧栏。文件标题、筛选框和文件操作共用一行。侧栏变窄时，点击放大镜即可输入筛选词，拉宽后自动显示输入框。上下箭头按钮可全部折叠或展开目录。点击标题栏最右端的合并按钮可将文件和变更放进同一侧栏，在同一位置点击分栏按钮可切回独立三栏。选择独立三栏后，通过快捷键收起并重新打开文件和变更仍会保持分栏。合并时再次按当前标签的快捷键可收起侧栏。低于 900 时，预览栏提供侧栏开关，差异默认按单栏显示。
- 双击“文件”“变更”标题或标签、状态栏的“提交历史”“终端”按钮可单独放大对应面板。再次双击可还原原先的布局和标签。双击预览标题栏的文件名或文件标签可放大或还原预览，未打开文件时可双击项目名。单击标签切换文件，右键可固定标签。
- 「视图 → 布局」可选「自适应」「文件与变更合并」「独立三栏」「关闭变更块」和「关闭项目块和变更块」。拖动面板间隙可调整大小，双击恢复默认尺寸。合并侧栏与独立三栏分别记忆宽度。
- 窗口标题栏依次选择仓库、工作区和分支，隐藏文件栏后仍可切换。「主」代表主工作区，其他工作区对应 Git 关联工作树。项目下拉框可以搜索和管理仓库，底部可添加项目。工作区支持按名称、分支或路径模糊搜索。分支下拉框默认展开本地分支、收起远程分支，点击分组标题可切换。输入关键词可跨组模糊搜索，清空后恢复原来的展开状态。用 ↑ / ↓ 选择分支，按回车切换。
- 预览顶部可查看文件路径、增删行数和当前差异位置，跳到上一处或下一处差异。点击右侧概览条的色块可直接跳转。在「更多操作」里可以固定换行、忽略空白、折叠未变更行和逐行追溯。手动选择差异模式后，缩放窗口会保留选择，可在设置中恢复自动切换。
- 提交区默认紧凑显示。聚焦提交说明或输入多行草稿时展开，拖动上边缘可调整编辑高度。
- 从文件、目录或选中行查看历史时，下方提交树会自动打开并按范围筛选。上方变更列表仍可用。点击筛选标签的关闭按钮返回完整提交树。
- 点击状态栏的历史和终端按钮打开底部工具。两者同时打开时，窗口宽度达到 1200 个逻辑像素会左右分屏，更窄时切换标签。右下角的布局按钮可以固定标签或分屏，也可以恢复自适应。点击历史搜索框左侧的按钮可收起分支列表。终端占满面板，每个项目单独保留会话、分屏和面板开关。第一次切到新项目时终端收起，打开后在该项目目录启动 Shell。切回旧项目时可以继续使用原会话。右键菜单和快捷键只切换当前项目的终端标签。
- 在提交树里筛选分支或搜索提交。单击提交查看详情。右侧的「全部」「信息」「文件」与搜索框对齐，普通提交树、独立提交树和文件历史共用同一个选择。点击改动文件在上方预览差异。双击提交或按回车预览首个改动文件。
- 工作区干净时自动收起变更面板，检测到改动后展开。手动开关后，刷新不会反复重置面板。分支比较、修改上次提交、合并等需要操作的状态仍可显示。
- 新添加到项目列表的仓库会在本地 Git 配置中启用 `gc.writeCommitGraph` 和 `fetch.writeCommitGraph`。恢复项目列表、重复打开已列出的仓库或仅在独立窗口浏览文件夹时保留原配置。配置写入失败会提示，仓库仍可打开。
- 状态栏左侧是获取、拉取、推送。拉取和推送按钮按待同步的提交数量向右展开，数量归零时恢复原宽。拉取数量以上次获取的上游信息为准。未设置上游的新分支按首次推送的目标计算，优先使用唯一的远程或 `origin`。同步时在原位显示进度和取消按钮，暂时隐藏其他操作。宽度足够时，可编辑文件会显示光标位置、编码和换行符。右侧提供设置、快捷键、历史、终端和底部布局。提交按钮保留在变更面板内。
- 设置、快捷键、独立提交树等浮窗默认在窗口中居中打开。
- macOS 使用屏幕顶部的系统菜单栏。Windows 的菜单在标题栏分支选择框后，可通过「视图 → 菜单栏」隐藏，按 Ctrl+Shift+B 恢复。拖动标题栏空白处移动窗口。

## 默认快捷键

按一次面板快捷键可打开或收起对应面板。提交历史和终端的单击或单次快捷键延迟 100 毫秒生效，其他面板保持即时响应。按住 ⌘（Windows 和 Linux 上为 Ctrl）并快速连按两次同一个数字键可放大该面板，重复操作即可还原。例如，按住 ⌘ 连按两次 4 可放大提交历史。快捷键窗口按功能分组，支持筛选、修改和恢复默认。已保存的自定义键优先。

| 操作 | macOS | Windows |
| --- | --- | --- |
| 项目文件、变更、文件预览、提交树、终端 | ⌘1 至 ⌘5 | Ctrl+1 至 Ctrl+5 |
| 放大或还原单个面板 | 按住 ⌘，连按对应数字两次 | 按住 Ctrl，连按对应数字两次 |
| 查找文件、查找操作 | ⌘P、⇧⌘P | Ctrl+P、Ctrl+Shift+P |
| 刷新 | ⌘R 或 F5 | Ctrl+R 或 F5 |
| 填写提交说明（终端外） | ⌘K | Ctrl+K |
| 在提交说明中提交 | ⌘↩ | Ctrl+Enter |
| 终端内切换标签 | ⌃Tab、⌥1 至 ⌥9 | Ctrl+Tab、Alt+1 至 Alt+9 |
| 设置、快捷键 | ⌘,、⌘/ | Ctrl+,、Ctrl+/ |

## 本次同步

DiffLens 当前版本为 0.21，同步了上游 Rust 版本从 `d5d0137` 到 `d4470aa` 的变更。原有 DiffLens 配置目录保持不变。

放大面板后切换项目，当前面板会保持放大。再次双击即可还原新项目的布局。终端会切换到新项目自己的会话。

- **文件和项目**　单击预览，双击或编辑保留文件标签。每个项目独立维护标签，Control-Tab 切换。支持按代码结构折叠、复制单处变更、拖入仓库内外的文件、为文件树选择外部打开程序。按住 ⌘ 或 Shift 多选可批量移出项目列表，磁盘文件保持不变。可设置目录扫描深度，识别子模块和嵌套仓库，每次最多列出 300 个仓库。
- **Git**　在项目菜单管理工作树，在「Git → Git Flow」初始化、开始和完成功能、发布及热修复分支。推送前可检查提交和文件列表。文件树支持目录历史，Blame 列可定位提交、复制哈希、追溯前一版本。日志增加提交连线、详情切换和 emoji，分支图显示近期分支和更新时间。
- **终端**　项目、分组和标签的菜单均可打开终端。支持项目脚本、脚本首行运行、选择 Shell 和光标样式、链接点击和嵌套分屏。重启后恢复标签、目录和分屏布局，启动新的 Shell，不重放命令。macOS 终端内用 ⌘D 向右分屏、⇧⌘D 向下分屏、⌘[ 或 ⌘] 切换分屏，Control-D 发给 Shell。提示符图标可用已安装的 Nerd Font。
- **主题和搜索**　浅色和深色可独立选择，支持导入单侧主题和合并同名配色。切换项目后重新打开文件搜索会跟随当前项目，操作搜索会随输入刷新。
- **AI 提交说明**　可跟随最近提交、使用 Conventional Commits 或填写自定义要求。配置 API 时填写地址和模型，按需填写密钥。手动触发生成时，待提交的变更和提示上下文会发送到所选服务。macOS 密钥保存在系统钥匙串，Windows 使用凭据管理器。Linux 使用 libsecret，没有密钥环时使用配置目录中权限为 0600 的文件。密钥不会写入 `settings.ini`。macOS 和 Linux 的请求使用 curl。

## macOS 交互

- 从「文件」添加项目时，系统目录面板支持一次选择多个仓库。其他文件和目录选择继续使用 CPUI 的文件对话框。
- 「编辑」菜单支持撤销、重做、剪切、复制、粘贴、全选和查找。「窗口」菜单支持最小化、缩放、全屏、返回主窗口和关闭。可在「文件」中查看「关于 DiffLens」。
- ⌘G 和 ⇧⌘G 查找下一处和上一处，⌘L 跳转到行。⌥← 和 ⌥→ 按词移动，⌥⌫ 删除前一个词，⌘⌫ 删到行首。用触控板在代码区捏合可调整字号。切换代码和终端字体后立即生效。
- 终端中用 ⌘T 新建标签、⌥1 至 ⌥9 选择标签、⌃⌘ 加方向键切换分屏、⌘K 清屏。⌘W 关闭当前终端分屏或标签，其他区域用 ⌘W 关闭窗口。关闭终端时会检查运行中的任务。
- Git Flow 菜单按当前分支、项目自定义前缀和待完成的操作判断能否完成分支。

## 内存与重绘

- Windows 版通过内嵌应用清单请求 [SegmentHeap](https://learn.microsoft.com/en-us/windows/win32/sbscs/application-manifests#heaptype)，Windows 10 版本 2004 及以上支持该选项。终端收起时启动，首次打开终端才查找提示符图标字体。恢复可见终端时直接加载。打开字体设置或解析自定义代码字体也可能触发 CPUI 的字体扫描。
- macOS 应用包通过 `LSEnvironment` 启用 `MallocSpaceEfficient=1`。应用启动后会清除该环境变量，避免影响内置终端、Git 和外部工具。新开的 DiffLens 窗口会单独启用它。直接运行命令行二进制时，需在启动命令前加上 `MallocSpaceEfficient=1` 才能复现相同配置。
- 面板的四个圆角分别绘制，CPUI 只需为每个角分配小块遮罩。文件监听和自动获取触发的状态读取超过 250 毫秒才显示进度，内容变化照常更新，手动刷新立即显示进度。
- macOS 启动时通过 CoreText 获取字体家族名称，按原顺序为 CPUI 终端配置图标字体。进入「设置 → 字体」时才让 CPUI 检查可选的等宽字体，首次打开该页可能增加内存占用。
- 每次处理事件仍会更新工作区状态。绘制指令、裁剪区、缩放比例或字体发生变化时更新 CPUI 自绘区域的版本，静止画面可以复用已有像素。显示缓冲仍由 CPUI 管理。
- 每个工作区的文本布局缓存按估算容量 8 MiB、最多 3,000 条管理，解码图片缓存按 32 MiB、最多 256 条管理。超过预算时优先淘汰近期未使用的条目。超大图片仍可打开和导出，重新绘制时可能需要重新解码。上述预算仅针对缓存，绘制中的资源、字体和系统显示缓冲另计。

## 与原版的差异

- 迁移上游 Rust 版本，复用业务模型和自绘视图，重写桌面运行层和渲染后端。菜单位于应用窗口内。macOS 的常用快捷键已适配 Command，少数提示仍沿用 Ctrl。macOS 导入和导出原版快捷键时区分 ⌃ 和 ⌘。
- 配置独立保存于 macOS 的 `~/Library/Application Support/DiffLens`、Linux 的 `$XDG_CONFIG_HOME/DiffLens`（默认 `~/.config/DiffLens`）或 Windows 的 `%APPDATA%\DiffLens`。可通过 `DIFFLENS_CONFIG_DIR` 指定其他目录。不会自动读写旧版项目列表或偏好。更换界面语言需重启。
- PDF 以 192 DPI 图片页输出，无法选中文字。可导出 HTML 保留可选文本。远程图片和头像使用系统 curl。SSH 需要本机 ssh。使用命令行 AI 工具时需要先安装对应命令。
- 菜单和设置中的“检查更新”已置灰，应用不会检查、下载或安装更新。macOS 包未做 Apple 公证。未安装全局命令。已在 Apple Silicon macOS 上验证构建和运行，并检查 Windows x64 版的导入表。尚未在 Windows 和 Linux 实机上运行验证，也未连接真实远程主机或外部 AI 服务。

## 测试

```sh
cargo test --workspace --locked
cargo clippy -p difflens --all-targets --no-deps --locked -- -D warnings
mkdir -p target/previews
DIFFLENS_SNAPSHOTS=target/previews cargo test --locked -p difflens
```

在 macOS 上可单独生成 Windows 布局预览。该测试在本机使用 CPUI 离屏绘制，开启 Windows 标题栏和菜单，输出 `windows.png` 和 `windows-small.png`，不启动 EXE。Windows 系统集成和实际运行仍需在 Windows 环境中验证。

```sh
mkdir -p target/previews
DIFFLENS_SNAPSHOTS="$PWD/target/previews" cargo test --locked -p difflens windows_title_contains_menus_and_window_controls_even_with_no_sidebar
```

测试使用临时 Git 仓库。代理和模拟 AI 服务测试需要监听本机回环端口，文件自动刷新测试需要系统文件事件权限。CPUI 离屏测试覆盖编辑和窗口菜单、文件夹多选、触控板缩放、字体切换、对话框、中文录入、真实保存与撤销、拖放和提交、多仓库切换、提交图、Markdown、PDF、文件标签与折叠、Git Flow 子菜单与初始化、模拟 API 生成提交说明、项目脚本和 Unix 伪终端分屏恢复。设置截图目录后会输出可供检查的 PNG。

## 来源与目录

- `crates/core`、`crates/ui`、`Tests` 和 `themes` 迁自 [ihou](https://github.com/ihou) 的上游项目，源代码版本为 `d4470aa0dcef8f14e9592e9e90fc8af71d48ab2e`，项目使用 GPL-3.0-only，见 LICENSE。
- `emoji/gemoji.txt` 随上游项目迁入，授权见 `emoji/LICENSE`，随 macOS 应用分发。
- `src` 包含 CPUI 应用、菜单、事件转换、文字布局、绘制、导出及测试，`macos` 提供 Finder 服务和系统桥接。
- 窗口、菜单、输入法、剪贴板、常规文件选择器、单实例通信、字形布局和 CPU 绘制接入 CPUI 0.4.3。编辑器、Git 图和终端等复杂视图通过 CPUI 自绘区域呈现。
- [CPUI](https://github.com/DEEIX-AI/cpui/tree/19c602dc654202816065bfb40c6338cb064e9786) 使用 Apache-2.0，见 licenses 目录。
