<p align="center">
  <img src="docs/panji.svg" width="76" height="76" alt="盘迹图标">
</p>

<h1 align="center">盘迹 · Panji</h1>

<p align="center">
  <strong>找出这次编译、渲染或打包，多占了多少空间。</strong><br>
  Windows x64 桌面工具，用一张色块图看懂目录大小，按需查找工程缓存、连续图片和重复文件。
</p>

<p align="center">
  <a href="https://github.com/Jasonking-hub/panji/releases/latest"><img src="docs/download.svg" width="238" height="46" alt="打开最新版 Release 下载页"></a>
</p>

<p align="center">
  <a href="https://github.com/Jasonking-hub/panji/releases/latest/download/Panji-windows-x64.zip"><strong>直接下载 Windows x64 ZIP</strong></a>
  &nbsp;·&nbsp; <a href="https://github.com/Jasonking-hub/panji/releases">所有版本</a>
  &nbsp;·&nbsp; <a href="https://github.com/Jasonking-hub/panji/issues">反馈问题</a>
  &nbsp;·&nbsp; <a href="LICENSE">MIT 许可证</a>
</p>

![盘迹的空间分布视图。示例工程共 80 GiB，本次新增的 2.25 GiB 全在星港工程中。](docs/tree.png)

上图使用示例数据。整个工作目录比上次多了 **2.25 GiB**，右侧列表显示增量都来自「星港 · Unreal」。点击蓝色色块就能继续往下查。

## 开始使用

1. 打开 [最新版 Release](https://github.com/Jasonking-hub/panji/releases/latest)，在 **Assets** 中下载 `Panji-windows-x64.zip`。标有 *Source code* 的文件是源码包。
2. 解压后双击 **`盘迹.exe`**，无需安装。若提示缺少运行时，请安装微软的 [WebView2 Runtime](https://developer.microsoft.com/en-us/microsoft-edge/webview2/#download)。
3. 拖入文件夹，或按 <kbd>Ctrl</kbd> + <kbd>O</kbd> 选择目录。点击文件夹展开，点击文件在资源管理器中定位。
4. 编译或导出完成后，在同一窗口按 <kbd>F5</kbd>。盘迹会标出相对上次扫描的目录增减量。切换扫描根目录或关闭窗口后，对比会重置。

## 外观和更新

左下角「设置」可选择「默认（跟随系统）」「浅色」或「深色」。默认随 Windows 应用模式切换，手动选择立即生效，保存在 `%LOCALAPPDATA%\Panji\theme.json`。

从 v1.2.0 起，盘迹在启动后、运行期间每 6 小时检查一次本项目的 GitHub 正式发布版，也可在设置中手动检查。发现新版时窗口内会提示。**点「一键更新」才会下载、替换程序并重启**，请先处理清单和需要撤销的操作。v1.1.0 及更早版本需要先手动下载一次。

更新需要网络、可写的程序目录和 Windows 自带的 `curl.exe`、`tar.exe`。盘迹按 GitHub 提供的大小和 SHA-256 校验 ZIP，只提取根目录的 `盘迹.exe`，核对程序版本，替换时在原目录保留旧版 `.bak`。若无法创建新版进程，会尝试恢复旧版。也可随时从 [发布页](https://github.com/Jasonking-hub/panji/releases/latest) 手动下载。

<details>
<summary>如何校验下载的 ZIP？</summary>

在 ZIP 所在目录打开 PowerShell，运行下面的命令，将结果与同一版 Release 中的 `SHA256SUMS.txt` 对照。校验值不同请勿运行。

```powershell
Get-FileHash .\Panji-windows-x64.zip -Algorithm SHA256
```

</details>

## 按任务查找文件

| 想查什么 | 在哪里看 | 怎么用 |
| --- | --- | --- |
| 哪个目录增长最快 | 空间分布 | 色块面积代表逻辑大小，刷新后看增减量。 |
| 之前导出的大视频 | 大文件 | 选大小下限，按文件名、路径或扩展名筛选，例如 `.mp4`。 |
| 编译和导入产物 | 工程缓存 | 按工程标记识别缓存和依赖。嵌套目录只列最外层。 |
| 一次渲染产生的上千张图 | 连续图片 | 同目录、同前缀、同扩展名，末尾编号连续至少 24 张归为一组，断号另起一组。 |
| 改过名字的相同文件 | 重复文件 | 选择最小大小后点「开始比对」。先按大小筛选，再完整读取候选文件并计算 BLAKE3。 |

<details>
<summary>查看工程缓存截图和识别规则</summary>

![工程缓存示例，已勾选 Unreal Engine 的两项目录，等待预览](docs/cache.png)

| 工程 | 识别的目录 | 同级标记 |
| --- | --- | --- |
| Unreal Engine | `Intermediate`、`DerivedDataCache` | `*.uproject` 或 `*.uplugin` |
| Unity | `Library` | 同时有 `Assets` 和 `ProjectSettings` 目录 |
| Rust | `target` | `Cargo.toml` |
| Node.js | `node_modules` | `package.json` |
| Python | `__pycache__` | 按目录名识别 |

</details>

## 清理和撤销

扫描、查重、勾选和预览都不会改动扫描对象。只想找出大文件，可以直接在资源管理器中定位。

**右键操作**　右键列表项或空间色块，可进入目录、在资源管理器中定位、复制路径，或将支持的项目加入清单。「删除」单独预览当前项，不会一并删除此前勾选的其他项目。普通文件夹仅支持右键单独回收，确认前请检查完整路径和文件数。扫描根目录、部分系统及用户资料目录、含已识别工程标记或漏扫项的普通目录受保护。连续图片的删除范围仅限本组。

1. **勾选。** 在大文件、工程缓存、连续图片或重复文件中选取项目。可以跨页勾选，重新扫描会清空选择。查重时点「保留此份」会勾选同组其他可清理副本。盘迹会要求当前比对结果的每组至少保留一份。
2. **核对。** 点击「预览清理」，检查合并重叠项后的完整路径、文件数和逻辑大小。缓存会整目录移走，连续图片只处理组内的编号文件。缓存可能有本地改动，连续图片可能是原始素材，不同工程也可能各自需要相同的文件。
3. **回收。** 先备份重要文件、关闭相关工程。核对后勾选确认框，点击「移入回收站」。清理仅支持本地固定磁盘。若文件已变化，刷新后重新选择。若 Windows 询问是否永久删除，请取消。
4. **撤销。** 同一窗口可撤销最近一次成功清理，遇到同名文件会停止还原。关闭窗口、再次清理或撤销失败后，请在系统回收站中检查尚存的项目。操作中断时，部分项目可能已经移动。

> [!IMPORTANT]
> **移入回收站不会立即释放空间。** 请先确认工程能正常打开、素材和成品完整，再从回收站永久删除确实不需要的项目。永久删除后盘迹无法还原。

## 统计和隐私

- **逻辑大小与实际占用有差异。** 同一文件的多个硬链接路径分别计入普通统计，查重会跳过硬链接、不可读或比对时检测到变化的文件。查重默认下限 10 MiB，最低 1 MiB。重复部分按每组扣除一份计算，各视图的数据可能重叠。
- **部分项目会被跳过。** 扫描跳过重解析点、脱机和无法访问的项目。点击「跳过」可看示例。清理还会限制部分系统目录、版本库元数据和工程标记文件。
- **在本机处理。** 界面资源嵌入程序，扫描和比对在本地完成。检查更新时向 GitHub 请求最新版本信息，请求包含盘迹版本，不发送扫描路径、文件名或文件内容。`%LOCALAPPDATA%\Panji\recent.json` 记录最近 6 个扫描目录，点「最近扫描」旁的「清空」可清除路径记录。WebView2 运行数据另存于同目录下的 `WebView` 文件夹。

<details>
<summary>键盘快捷键</summary>

| 按键 | 操作 |
| --- | --- |
| <kbd>Ctrl</kbd> + <kbd>O</kbd> | 选择文件夹 |
| <kbd>Ctrl</kbd> + <kbd>F</kbd> | 聚焦当前筛选框 |
| <kbd>F5</kbd> | 重新扫描并对比 |
| <kbd>Backspace</kbd> | 在空间分布页返回上级 |
| <kbd>Esc</kbd> | 取消扫描或比对、退出预览 |

</details>

## 从源码构建

在 Windows x64 上安装 Rust 稳定版 MSVC 工具链、Visual Studio C++ 构建工具和 Windows SDK。运行程序还需要 WebView2。界面使用 Tao 和 Wry，构建时直接嵌入 HTML、CSS 和 JavaScript。

```powershell
git clone https://github.com/Jasonking-hub/panji.git
Set-Location panji
cargo test --release --locked
cargo build --release --locked
.\target\release\panji.exe
```

发布包将 C 运行库静态链接进程序。在新的 PowerShell 会话中进入仓库目录，运行以下命令即可构建同类版本。

```powershell
$env:CARGO_ENCODED_RUSTFLAGS = @(
    "--remap-path-prefix=$HOME=rust-home"
    "--remap-path-prefix=$PWD=panji"
    "-C"
    "target-feature=+crt-static"
) -join [char]31
cargo build --release --locked --target x86_64-pc-windows-msvc
Remove-Item Env:CARGO_ENCODED_RUSTFLAGS
```

输出文件为 `target\x86_64-pc-windows-msvc\release\panji.exe`。以下命令单独运行默认跳过的回收站集成测试。它会在 `target` 下生成临时样本，实际移入系统回收站并还原。

```powershell
cargo test --release --locked recycle::tests::recycle_and_restore_fixture -- --ignored --exact
```

发布时使用与程序版本一致的 `v主版本.次版本.修订号` 标签，上传根目录含 `盘迹.exe` 的 `Panji-windows-x64.zip`，再设为最新正式版。可用以下测试下载、校验和解压最新正式版，测试不会启动下载的程序。

```powershell
cargo test --release --locked update::tests::github_release -- --ignored --exact
```

## 反馈与许可

欢迎通过 [Issues](https://github.com/Jasonking-hub/panji/issues) 提交问题或功能建议。报告问题时请附盘迹版本、Windows 版本、复现步骤和预期结果。请先隐去路径里的用户名及敏感项目名。

盘迹采用 [MIT 许可证](LICENSE)。随包组件的许可和署名见 [第三方声明](THIRD-PARTY-NOTICES.txt)。
