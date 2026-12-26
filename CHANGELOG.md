# Changelog / 更新日志

All notable changes are documented here. 本文件记录所有重要变更。
中英对照（中文在前，English after）.

## [Unreleased]

- **修复 Windows 10 上 MSI 安装器误报系统版本过低（#670）。** `VersionNT64` 在部分 Windows 10/11 环境会受兼容性设置影响，错误报告为旧版本，导致 MSI 拒绝安装。现在安装器改读注册表中的 Windows 主版本与 Build，允许 Windows 10 Build 14393（1607）及更高版本，同时保留 Windows Server 2016+ 支持；README 已注明系统要求。
- **Fixed the MSI installer rejecting Windows 10 as too old (#670).** Compatibility settings can make `VersionNT64` report an older version on Windows 10/11. The installer now reads the Windows major version and build from the registry, allowing Windows 10 Build 14393 (1607)+ and Windows Server 2016+; the README states the requirement.

## [0.8.9] - 2026-12-25

- **有壁纸时菜单更清楚了。** 右键菜单、下拉菜单和终端里的补全列表经常盖在文字上，原来的半透明底色会让下面的终端输出透出来，看不清菜单项；现在它们使用接近实色的底色。设置等弹窗的透明效果不变。
- **Menus are readable over a wallpaper.** Context menus, dropdowns and the terminal's completion list usually open on top of text, and their translucent base let the terminal output underneath show through the items. They now use a nearly solid base; settings and other dialogs keep their transparency.

- **串口可以断开而不丢日志了（#663）。** 右键串口标签页，在「关闭标签页」上方新增「断开连接」：立即释放 COM 端口给其他程序使用，标签页、已捕获的内容和正在进行的会话日志都保留；之后在同一菜单点「重新连接」或按 Enter，就用原来的串口参数接着输出。关闭标签页才会真正结束会话。
- **Serial sessions can disconnect without losing the log (#663).** Right-click a serial tab and choose "Disconnect", just above "Close tab", to release the COM port for other programs while the tab, the captured output and any running session log stay in place. "Reconnect" in the same menu, or Enter, resumes with the original port settings and carries on below the existing output. Only closing the tab ends the session.

- **修复部分 Windows 10 上主窗口顶部和左侧的黑边（#665）。** 软件渲染在创建窗口时只取一次绘图句柄并一直沿用；在部分 Windows 10 系统上，这个句柄会停留在带系统边框时的坐标，于是整个界面向右偏 8px、向下偏 31px，顶部和左侧露出黑边，右侧和底部的内容被裁掉。现在窗口显示后，以及最大化、还原等导致内容区位置变化时，会重新获取句柄。
- **Fixed the black band along the top and left of the main window on some Windows 10 systems (#665).** The software renderer fetched its drawing handle once, at window creation, and kept it; on some Windows 10 systems that handle stayed at the position the content has under the native frame, shifting the whole interface 8px right and 31px down, leaving black at the top and left and cutting off the right and bottom. The handle is now fetched again once the window is shown and whenever the content area moves within it, such as on maximize and restore.

- **收起分组后不再留下空白，分组可以上下移动了（#654）。** 收起含有子分组的分组时，被隐藏的子分组仍然各占一行高度，下一个分组前会空出一大片；现在完全收拢。分组右键菜单新增「上移」「下移」，在同一级内调整顺序，子分组跟着父分组一起走；顺序会保存，并包含在完整备份里。没有手动移动过的分组仍按字母排序，新建的分组排在已移动过的同级分组后面。
- **Collapsing a folder no longer leaves a gap, and folders can be reordered (#654).** Subfolders hidden under a collapsed folder each kept their row height, leaving a blank stretch before the next folder; the list now closes up fully. A folder's right-click menu gains "Move up" and "Move down", which reorder it within its level and take its subfolders along; the order is saved and travels in full backups. Folders you never move stay alphabetical, and a new folder goes after siblings you have arranged.

- **按 ↑ 翻历史命令不再被补全弹窗打断（#661）。** 用 ↑ 调出的历史命令如果只有一个单词，命令补全会跟着弹出并抢走后续的 ↑/↓，历史就翻不下去了。现在只有亲手输入或删改文字时才会弹出补全；↑/↓、Ctrl+P/Ctrl+N 以及 shell 自己的 Tab 补全带出来的内容不再触发弹窗。
- **Browsing history with ↑ is no longer interrupted by the completion popup (#661).** Recalling a single-word command also opened the completion popup, which then took every following ↑/↓ and left history stuck. The popup now opens only when you type or erase text yourself; words brought in by ↑/↓, Ctrl+P/Ctrl+N or the shell's own Tab completion no longer trigger it.

- **可以在应用内备份和恢复全部配置了（#604）。** 设置 → 备份与恢复：把连接（含分组、跳板关系、SFTP 书签）、已保存的身份、快捷命令和偏好设置导出成一个 JSON 文件，或上传到 WebDAV。默认不包含密码和私钥；勾选后会用你自己设的口令加密。恢复前先显示预览和冲突，默认保留现有内容，确认后才覆盖；本机路径这类设置不会备份。
- **Back up and restore the whole profile in the app (#604).** Settings → Backup & restore exports connections (with groups, jump links and SFTP bookmarks), saved logins, quick commands and preferences to one JSON file or to WebDAV. Passwords and keys are left out unless you opt in, and are then encrypted with a passphrase you choose. Restore shows a preview with any conflicts first and keeps what you have unless you confirm overwriting; settings tied to one machine, such as local paths, are not backed up.

- **内置终端和智能体可以编辑、删除和重置了（#612）。** 设置 → 本地终端 / AI 智能体 会列出所有内置和自动检测到的启动项，都可以编辑或删除；删除后不再出现在快速连接和「+」菜单里，但仍留在设置列表中，可一键恢复。「重新检测并恢复」会清除该页的改动并重新检测，自定义项保留，现在也可以编辑。
- **Built-in shells and agents can be edited, removed and reset (#612).** Settings → Local shells and AI agents list every built-in and detected launcher with Edit and Remove. A removed one leaves Quick connect and the + menu but stays in the settings list with Restore. "Re-scan & reset" clears that page's changes and detects again; custom launchers are kept and can now be edited too.

- **重新显示服务器的登录信息（#644）。** Ubuntu / Debian 登录时的系统概览和「上次登录」信息之前会被 Shell 探测抢先读走，终端里看不到；现在恢复显示。
- **The server's login banner is back (#644).** The system summary and "Last login" lines that Ubuntu and Debian print at login were consumed by the shell probe before the terminal could show them; they appear again.

- **较慢的服务器也能跟随 cd 了（#606）。** 首次执行命令较慢的云主机会超过原先 1 秒的探测时限，整场会话都会丢失 Shell 集成，SFTP 也不跟随终端目录。现在时限放宽到 5 秒，响应快的主机不受影响。
- **Slow servers keep shell integration (#606).** Cloud hosts whose first command is slow could miss the old one-second probe limit, which dropped shell integration for the whole session and stopped SFTP from following cd. The limit is now five seconds; fast hosts are not slowed down.

- **退出 Vim 等全屏程序后不再丢失之前的滚动历史。** Vim 退出时的清屏会把进入 Vim 之前的终端历史一起清掉，现在会保留。
- **Leaving Vim and other full-screen programs keeps the scrollback.** The screen clear Vim sends on exit also wiped the terminal history from before it was opened; that history now stays.

- **窗口放大后输出不再挤在同一行。** 用过 vim、less、apt 之后再放大窗口，后面的输出可能反复覆盖最底下一行；现在会重置残留的滚动区域。
- **Output no longer piles up on one line after enlarging the window.** After vim, less or apt had run, enlarging the window could leave later output overwriting the bottom line; the leftover scroll region is now reset.

- **按 Ctrl+C 不再冒出 `^[[42;3R` 之类的乱码。** 中断程序后才送达的终端查询回复会被丢弃，不再显示在命令行里。
- **Ctrl+C no longer leaves text such as `^[[42;3R` at the prompt.** Replies to terminal queries that would arrive after the program was interrupted are dropped instead of being typed into the shell.

- **开启「右键复制或粘贴」后，在 Vim 里也能右键粘贴。** 之前 Vim 等开启鼠标支持的程序会抢走右键；现在该选项优先。选项关闭时右键仍交给程序，Shift+右键始终打开菜单。
- **Right-click paste works inside Vim when "Right-click copy or paste" is on.** Programs with mouse support used to take the right button first; the setting now wins. With it off, right-click still goes to the program, and Shift+right-click always opens the menu.

- **Linux Wayland 下会记住窗口大小。** 之前每次启动或从托盘恢复都会退回默认的 1440×900；现在会恢复上次的大小，包括使用分数缩放时。
- **The window size is remembered on Linux Wayland.** Every start and every restore from the tray fell back to 1440×900; the last size is now restored, including with fractional scaling.

- **导入的分组不再出现没有名字的空行（#647）。** 分组名里只有零宽空格等不可见字符时，会被当作空名称忽略。
- **Imported groups no longer show nameless rows (#647).** A group name made only of invisible characters, such as zero-width spaces, is now treated as empty and ignored.

- **最高透明度下弹窗不再“浮字”。** 壁纸透明度拉满时，设置 / 确认弹窗、菜单、下拉框和编辑器会保留一层随深 / 浅模式变化的玻璃底色（深色约 62%–68%，白天约 52%–58%），不再完全透明把文字直接压在壁纸上；「弹窗与菜单保持不透明」开关仍可一键改成完全实色。
- **Dialogs no longer float on the wallpaper at maximum transparency.** With the wallpaper transparency slider at its highest, settings/confirm dialogs, menus, dropdowns and editors keep a mode-aware glass base (about 62–68% in dark mode, 52–58% in light mode) instead of going fully transparent and leaving text on top of the image; the "Opaque dialogs & menus" switch still pins them fully solid.

- **透明模式下的高亮随深色 / 白天模式自适应。** 有壁纸时，终端查找匹配块、拖选高亮、设置搜索命中、侧栏 / SFTP 列表选中项等高亮不再用固定不透明度的强调色块，而是变成随当前模式变化的文字色浅层（深色模式偏白、白天模式偏黑），在任何壁纸上都清楚可见；终端选中与查找块的透明度也按模式分开调整。终端输出高亮和编辑器语法高亮继续使用各自的深 / 浅两套配色。没有壁纸时外观与原来完全一致。
- **Transparency-mode highlights follow dark/light mode.** With a wallpaper, terminal find matches, drag selections, settings search hits and selected rows in the sidebar/SFTP lists no longer use fixed-opacity accent blocks; they become mode-aware text-colour washes (lighter in dark mode, darker in light mode) that stay visible on any image, and the terminal selection/find blocks get separate alphas per mode. Terminal output highlighting and editor syntax highlighting keep their existing dark/light palettes. Without a wallpaper the look is unchanged.

- **背景透明度改为全 UI 统一控制。** 之前「壁纸遮罩透明度」滑块只影响设置弹窗，真正改变观感的是另一个「底层遮罩不透明度」，系统信息等独立窗口还各自叠了自己的色块，各处不一致。现在只保留一个「壁纸遮罩透明度」滑块：主窗口的面板 / 终端 / SFTP / 侧栏、设置弹窗、系统信息、进程、编辑器等所有页面共用同一层背景遮罩，拖动一次整窗一起变透明；旧的底层遮罩值会自动迁移过来，原有观感保持不变。弹窗、菜单、下拉框和编辑器也默认跟随该透明度，设置页新增「弹窗与菜单保持不透明」开关，壁纸影响文字可读性时可一键恢复实色底。
- **Background transparency is one setting for the whole UI.** The "Wallpaper transparency" slider used to only affect the settings dialog while a separate "Backdrop layer opacity" was what actually changed the look, and detached windows such as system information stacked washes of their own. There is now a single "Wallpaper transparency" slider: the main window's panels/terminal/SFTP/sidebar, the settings dialog and the system-info, process and editor windows all share one background layer, so dragging it changes every page at once; the old backdrop value is migrated automatically and the existing look is preserved. Dialogs, menus, dropdowns and editors follow the same transparency by default, and a new "Opaque dialogs & menus" switch restores a solid surface when the wallpaper hurts readability.

- **壁纸透明细节统一。** 保持所有普通表面（侧栏、资源面板、卡片、输入框、标签与状态条、终端）在有壁纸时统一全透明，只共享同一层壁纸底洗；悬停/选中不再突然变成不透明色块，改用随深浅模式变化的文字色半透明叠加；当前标签底色在有壁纸时也用轻微透明叠色而不是接近不透明的面板色。Signal 皮肤的顶部信号条和激活标签原先仍是实的米色，现在有壁纸时也和其余表面一样让壁纸透出来（信号曲线和细线保留）。编辑器保持实色，与弹窗/菜单一致。
- **Wallpaper transparency details unified.** Every ordinary surface (sidebars, resource panel, cards, inputs, tab and status strips, terminal) stays fully transparent over a wallpaper behind the one shared backdrop wash; hover/active states no longer jump to opaque surface blocks but use a translucent text-colour wash tuned per mode, and the active tab uses a faint translucent tint instead of a near-opaque panel colour. The Signal skin's top signal strip and active tab — previously still solid cream — now let the wallpaper through like every other surface (the trace and its hairline stay). Editors keep a solid surface like dialogs and menus.

- **侧边栏分组数量清楚了。** 会话分组的数字角标原来用半透明的 `bg-root` 做底；有壁纸时该底色变透明，数字只剩浅灰字浮在分组条上很难辨认。现在角标底色改为跟随当前模式的文字色浅底、数字用正文主色加粗，深色和白天模式下都清晰可见。
- **Sidebar group counts are readable again.** The count pill used `bg-root` at 70% opacity; with a wallpaper that surface is transparent, leaving a faint grey numeral on the group band. The pill now uses a wash of the current text colour with a primary-coloured, semibold numeral, so it stays clear in both dark and light modes.

- **界面高亮文字颜色会随深色/白天模式调整。** 警告、成功、危险、洋红和删除菜单等原先写死的亮色改为主题令牌，白天模式用更深的红/橙/绿/紫保证浅色面板上的对比度，深色模式保留亮度；传输方向箭头、隧道状态点、SFTP 选中/拖放高亮及弹窗记录颜色同步跟随；终端浅色 ANSI 高亮（输出高亮规则用的 9–14 号亮色）也换成更深、对比度达标的色值。
- **UI highlight colours now follow the dark/light mode.** Warning, success, danger, magenta and delete-menu colours that used to be hardcoded now come from theme tokens: light mode uses deeper red/amber/green/purple for readable contrast on light panels while dark mode keeps the brighter values; transfer arrows, tunnel status dots, SFTP selection/drop highlights and popup records follow the same tokens, and the light ANSI highlight slots (9–14, used by output highlighting) are darkened to meet contrast on the light background.

- **壁纸在整窗统一可见了。** 之前面板会按皮肤叠一层霜化甚至实色：经典皮肤霜化 71% 以上，信号舱 / 极光墨 / 液态铬的终端直接是实色，于是窗口里最大的一块区域（终端正文）反而看不到自定义背景，而窗口边缘的缝隙能看到，看上去很不统一。现在选了壁纸时所有普通表面（终端、侧栏、资源面板、标签栏、状态条、底部命令栏、快捷命令）都不再铺自己的底色，整窗就是一张壁纸加共享的那层遮罩，各区域透出的程度完全一致；弹窗、菜单、编辑器仍保持自己的实色底以保证可读。觉得壁纸太抢眼时，用「界面 › 壁纸遮罩透明度」把图压暗即可。
- **The wallpaper reads the same everywhere.** Ordinary surfaces used to stack their own frost or fill per skin — 71%+ frost in the classic skin, an outright solid terminal fill in Signal Room / Aurora Ink / Liquid Chrome — so the largest area in the window (the terminal body) was the one place a custom background never appeared while the gaps at the window edges showed it. With a wallpaper active no ordinary surface paints its own fill any more (terminal, sidebars, resource panel, tab and status strips, command bar, quick commands): the window is the image plus the shared backdrop wash, at one consistent level everywhere. Dialogs, menus and editors keep solid fills so their text stays readable. If the image gets too busy, dim it with Interface › Wallpaper transparency.

- **点开智能体先选工作目录，并记住每个智能体用过的目录。** 以前点侧栏或标签栏启动菜单里的 Claude Code、Codex 等，只能按设置里的那一个默认目录打开，想换个仓库就得先去改设置。现在点击内置智能体会先弹出目录选择框：列出该智能体最近用过的目录（按智能体分开记录，最近用的排在最前，最多保留 8 个），默认选中上次用的那个，回车或「在此启动」就在该目录开始；也可以点历史项，或用「浏览…」调系统选目录框挑一个新目录，选过的目录下次会出现在列表里。自定义智能体（有自己的启动目录）和本地 shell 保持原行为。
- **Pick a folder when launching an agent, remembered per agent.** Clicking Claude Code, Codex or any other detected agent in the sidebar or the tab bar's launch menu used to open it in the single default folder from Settings. A click now opens a folder picker listing that agent's recent folders (kept separately per agent, most recent first, at most eight), with the last one preselected: Enter or "Start here" launches there, while a recent row or "Browse…" (the system folder dialog) picks another folder that shows up in the list next time. Custom agents with their own start folder and the local shells behave as before.

- **目录弹窗的记录与设置页同步了。** 启动智能体时选过的目录（弹窗里的历史记录）现在也会显示在「设置 › AI 智能体」里，按智能体分组，可以逐条移除或整组清除；设置页的修改直接作用于同一份记录，下次打开弹窗即同步生效，弹窗里新记录的目录也会立刻出现在设置页。
- **The launch popup's recorded folders now sync with Settings.** Folders picked for an agent (the popup's history) are listed in Settings › AI agents grouped by agent, where each entry or a whole agent's records can be removed; pruning there feeds the same store the popup reads, and a folder recorded by the popup appears in Settings immediately.

- **SFTP 侧边停靠的工具栏更清爽，长地址也能看全了（#616）。** 左侧/右侧停靠时，返回上一级和上传不再都是「↑」，上传在侧边改为无蓝底的图标按钮（底侧样式不变）；刷新按钮从折叠菜单移到第一行；地址栏变窄后，光标移到末尾也能滚动看到完整路径。SFTP 面板与折叠的资源面板停在同一侧时共用一列：SFTP 折叠后它的图标并入资源面板的窄条，展开后直接占用资源面板原来的那一列，工具栏上的按钮可重新展开资源面板。
- **The side-docked SFTP toolbar is clearer and long paths scroll into view (#616).** When docked left or right, go-up and upload no longer both show "↑" — upload becomes an icon button without the filled background there (the bottom dock keeps its style); refresh moves from the overflow menu to the first row; and narrow path fields now scroll with the caret so the end of a long path is visible. When the SFTP panel is docked on the same side as a collapsed resource panel the two share one column: folding SFTP folds its icon into the resource strip, unfolding it takes over the resource panel's column with a button in its toolbar to bring the resource panel back.

- **快捷命令可以带参数了（#251）。** 命令里写 `#{名称}` 就是一个待填参数：`tail -f /var/log/#{service}.log` 在运行时先弹出参数窗，填好 `service` 再发送；同一个参数出现多次只问一次，留空的字段保持 `#{名称}` 原样，不会悄悄变成空串。命令框、历史记录和"发送到全部"走同一条执行路径，所以带参数的模板在哪都能用。`${HOME}`、`awk '{print $1}'` 这类 shell/awk 花括号不会被误认成参数。
- **命令框里可以直接挑远端路径（#251）。** 命令栏新增文件夹按钮，打开后可浏览当前会话的远端目录：点文件夹进入、点文件把完整路径插到命令输入框，也可以"使用此文件夹"插入当前目录。选择器复用 SFTP 通道读取目录，但不会移动、刷新或改动文件面板和左侧目录树。SFTP 还没连上时会直接说明原因。
- **Quick commands can take parameters (#251).** `#{name}` in a saved command is a field to fill: `tail -f /var/log/#{service}.log` opens a small dialog, asks for `service`, then sends the resolved command. A repeated name is asked once, and a blank field keeps the `#{name}` text instead of silently becoming empty. The command bar, the history and "All sessions" share the same path, so templates work everywhere. Shell and awk braces such as `${HOME}` and `awk '{print $1}'` are not mistaken for parameters.
- **Pick a remote path right from the command bar (#251).** A folder button opens a browser for the session's remote folders: clicking a folder descends into it, clicking a file inserts its full path into the command input, and "Use this folder" inserts the current one. The picker reads folders over the SFTP channel without moving, refreshing or otherwise touching the file panel or its tree, and says so when SFTP is not connected yet.

- **明确 Windows 最低版本（#639）。** Windows 8.1 / Server 2012 R2 双击会提示「无法定位程序输入点 SystemParametersInfoForDpi」：该 API 是 Windows 10 1607 才引入的，GUI 依赖栈（winit / Slint）启动时就要用到，项目代码无法绕过。README 现已写明需要 Windows 10（1607）或更高（含 Server 2016+），MSI 安装器也会在安装前检测系统版本并给出说明，不再让用户装完才发现打不开。
- **Windows minimum version is now stated (#639).** On Windows 8.1 / Server 2012 R2 the app fails at launch with "entry point not found: SystemParametersInfoForDpi" — that API arrived in Windows 10 1607 and the GUI stack (winit / Slint) imports it, so no project-level workaround exists. The README now states Windows 10 (1607)+ / Server 2016+, and the MSI installer checks the OS version up front instead of letting the install finish and the app fail to start.


- **所有外观皮肤都能换背景了。** 之前 signal / aurora / chrome 三套皮肤会用不透明底色盖住壁纸，只有经典皮肤能看到自定义背景。现在选了壁纸时三套皮肤都让出底色、保留各自的装饰（信号条、极光光斑、液态 chrome 高光），壁纸在全部皮肤下都可见；不选壁纸时皮肤外观与原来一致。
- **Every appearance skin supports a wallpaper.** signal, aurora and chrome used to paint an opaque base over the wallpaper, so only the classic skin showed a chosen background. With a wallpaper active the three skins now drop their base fill and keep their decoration (signal strip, aurora blobs, liquid-chrome sheen), so the wallpaper shows in all of them; without one the skins look exactly as before.

- **深浅主题可以跟随系统了（#646）。** 设置 › 壁纸与主题 顶部新增"深浅模式"三选：跟随系统 / 浅色 / 深色。选"跟随系统"后，应用会在系统切换深色或浅色外观时自动跟着变（每两秒探测一次，已开的终端、编辑器与进程窗口一起重新着色，不需要重启或手动点击）；侧栏的深浅按钮仍是快捷方式，点一下就把偏好固定到当前模式。启动时也已按该偏好解析。
- **The light/dark theme can follow the system (#646).** Settings › Wallpaper & theme now has a three-way "Light / dark" choice: System, Light or Dark. With System, the app follows the OS appearance as it changes (a two-second probe recolours open terminals, the editor and the process window without a restart or a click); the sidebar toggle still pins light or dark when used. The saved preference is honoured at startup too.


- **终端按键与远端协商补齐全了。** Alt+Backspace 以前只删一个字符，现在按 xterm / Ubuntu 终端的约定发 `ESC DEL`（readline 删除前一个词）；Ctrl+Backspace 发 `^H`，Ctrl+Space 发 NUL，Ctrl+/ 发 `^_`，Alt+Enter 发 `ESC CR`，Ctrl+Alt+字母不再丢掉 ESC 前缀。实现了 DECSET `?1004` 焦点上报：vim、tmux、neovim 请求后，窗口失焦 / 重新聚焦会收到 `CSI O` / `CSI I`。命令框也按会话适配：远端开启了 bracketed paste 时，整条命令作为一次粘贴载荷发送再单独回车，多行命令和 heredoc 不会再执行到一半；"发送到全部"会按每个会话自己的模式分别编码。按键序列不再写死成 xterm 一张表，而是按连接告知的终端能力来选：会话启动时按它声明的 `TERM` 读取本机 terminfo 里的按键能力（Home/End、PgUp/PgDn、Delete/Insert、F1–F12、Shift+方向键/Home/End/Delete 以及方向键的应用模式形式，查不到才退回内置的 xterm-256color 值），所以 `linux`/`vt100`/`screen`/`tmux-256color` 会话拿到的是各自终端描述里写的字节；运行时再叠加协商状态：程序发了 `CSI > 4 ; n m` 开启 modifyOtherKeys（也回答 `CSI ? 4 m` 查询）或在备用屏运行时，修饰键走 xterm 的 CSI 形式（`ESC [ 1 ; 3 D` 等）；普通提示符下没有协商过扩展键，Option+←/→ 就发 readline 的 meta 键（`ESC b` / `ESC f`，Option+Delete 发 `ESC d`），此前 Option+← 发出的 xterm 序列 zsh 的 terminfo 不认，会把 `;3D` 直接打进命令行。macOS 的 ⌘←/→ 改为发 Home/End 本身，由 Rust 按本会话 `TERM` 的 `khome`/`kend` 编码；⌘⌫ 仍发 readline 的 Ctrl+U。
- **Terminal input matches xterm on the chords TUIs rely on.** Alt+Backspace sent a plain DEL and deleted a character; it now sends `ESC DEL` as xterm / GNOME Terminal do (readline deletes the previous word). Ctrl+Backspace sends `^H`, Ctrl+Space sends NUL, Ctrl+/ sends `^_`, Alt+Enter sends `ESC CR`, and Ctrl+Alt+letter keeps its ESC prefix. DECSET `?1004` focus reporting is implemented, so vim, tmux and neovim receive `CSI O` / `CSI I` when the window loses or regains focus. The command bar adapts per session: where the remote enabled bracketed paste the command travels as one paste payload followed by Enter, so a multi-line command or heredoc cannot run halfway through, and send-to-all encodes for each target separately. Key sequences are no longer a hardcoded xterm table: at session start the client reads the key capabilities from the local terminfo entry for the `TERM` the session announces (Home/End, PgUp/PgDn, Delete/Insert, F1–F12, Shift+arrows/Home/End/Delete and the application-cursor forms, falling back to the built-in xterm-256color values only when the entry is missing), so `linux`, `vt100`, `screen` and `tmux-256color` sessions get the bytes their own terminal description names. At run time this is layered with negotiation: when a program enables modifyOtherKeys with `CSI > 4 ; n m` (and receives the current level for `CSI ? 4 m`) or runs on the alternate screen, modified chords use xterm's CSI form (`CSI 1 ; 3 D`, …); at a plain prompt that never negotiated extended keys, Option+←/→ send readline's meta keys (`ESC b` / `ESC f`, and `ESC d` for Option+Delete) — the xterm sequence Option+← used to send is not in zsh's terminfo, so zsh typed `;3D` into the prompt. On macOS ⌘←/→ now send Home/End themselves, encoded from the session's terminfo `khome`/`kend`, and ⌘⌫ keeps sending readline's Ctrl+U.

- **鼠标移动不再把点击和拖拽挤在后面（#625）。** 标签页会把鼠标的每一个采样都发出去，高回报率鼠标一秒上千个；远端是逐条处理输入、同时还在重绘桌面的，这些位置等排到队时早已过时，而用户真正在等的点击排在了它们后面——看上去就是"光标跟手了，但每次点击、每次拖拽都要等一等"。现在裸移动按每秒 100 次节流（与系统客户端一致，也远超任何窗口能表现的次数），只保留最新的位置、丢弃排队期间已过时的位置；带按键、滚轮或键盘的事件永远立即发送，点击不会为了等下一个时间片而停在本地。`RUST_LOG=debug` 下每秒会记录实际发出的移动次数与被丢弃的过时次数，便于对照链路延迟判断瓶颈在哪一侧。
- **Pointer moves no longer push clicks and drags behind them (#625).** The tab sent every mouse sample — a high-polling mouse is a thousand a second — and the far side handles input one event at a time while it is also repainting the desktop, so those positions were stale by the time they were read and the click the user was waiting for queued behind them: the cursor follows the mouse, but every click and every drag waits. Bare moves are now paced at 100 per second (what the system client asks for, and more than any window can show), keeping only the newest position and dropping the ones that went stale while they queued; anything carrying a button, a wheel notch or a key is sent at once, so a click never sits in the client waiting for the next slot. With `RUST_LOG=debug` the session logs the moves actually sent and the stale ones dropped each second, which tells a flooded wire apart from a slow link.

- **老配置文件不会再因为缺少认证方式字段而加载失败。** `auth` 字段是后来才加的，却一直是必填项：写在这个字段出现之前的配置文件一读就整条丢掉，会话列表里凭空少了几个主机。现在缺这个字段时按密码登录读入，也就是那些配置当年的实际含义。
- **Config files written before the authentication field existed load again.** `auth` is required and always has been since it was introduced, so a config from before that point failed to deserialize and its sessions silently vanished from the list. A missing field now reads as a password logon, which is what those sessions meant.

- **发布流程补齐了 RPM 打包。** 0.8.8 的更新日志里提到了 `.rpm` 安装包，应用内更新也会去找它，但发版流程里那一节从来没进主干：生成、上传产物、附到 GitHub Release 三步都缺，所以发布页上根本没有这个文件。现在三步都在，Linux 构建会顺带产出 `meatshell-<版本>-linux-<架构>.rpm`。
- **The release workflow builds the RPM again.** The 0.8.8 notes announced `.rpm` packages and the in-app updater looks for them, but the workflow steps that generate, upload and attach the file never reached the main branch, so no release ever carried one. All three are back: a Linux build now also produces `meatshell-<version>-linux-<arch>.rpm`.



## [0.8.8] - 2026-12-14

- **智能体可以在指定目录里启动了（#629）。** Claude Code、Codex 这类智能体以前总是在用户主目录打开（Windows 上是 `C:\Users\<用户名>`），想让它对着某个仓库工作，每次都得先 `cd` 过去。设置 → AI 智能体 新增"所有智能体的启动目录"：选好一个文件夹后，从标签栏的启动菜单或快速连接里打开的智能体都直接在该目录里跑；留空仍是用户主目录，行为与之前一致。自定义智能体自己填了启动目录时用它自己的，没填才跟随这个默认值。
- **Agents start in a folder you choose (#629).** Claude Code, Codex and the rest always opened in the user's home folder (on Windows, `C:\Users\<name>`), so pointing one at a repository meant a `cd` in every new tab. Settings → AI agents has a "Start folder for every agent" row: pick a folder once and every agent launched from the tab bar's menu or Quick connect starts there. Left empty it stays the home folder, exactly as before. A custom agent with its own start folder keeps it; only a blank one follows the default.

- **提供 RPM 安装包（#626）。** Fedora / RHEL / openSUSE 用户现在可以直接下载 `meatshell-<版本>-linux-x86_64.rpm` 或 `-linux-aarch64.rpm`，用 `sudo dnf install ./meatshell-*.rpm` 安装。包内文件与 .deb 相同（程序、H.264 解码库、启动器、图标、文档），由发版流程用同一个二进制生成；运行库依赖从二进制自动读取，FreeRDP 设为推荐依赖。以 RPM 安装后，应用内一键更新会下载对应的 .rpm 并通过 `pkexec dnf install` 安装（没有 dnf 时用 `rpm -U`），只弹一次管理员密码；发行版自己打的同名包不受影响，仍交给系统包管理器。
- **RPM packages (#626).** Fedora / RHEL / openSUSE users can download `meatshell-<version>-linux-x86_64.rpm` or `-linux-aarch64.rpm` and install it with `sudo dnf install ./meatshell-*.rpm`. It carries the same files as the .deb (the program, the H.264 decoder, launcher, icon and docs) and is built by the release workflow from the same binary; library requirements are read from the binaries, and FreeRDP is a recommended dependency. Installed from the RPM, the in-app one-click update downloads the matching .rpm and installs it with `pkexec dnf install` (`rpm -U` where dnf is missing), behind one administrator prompt; a distribution's own package of the same name is left to the system package manager.

- **远程桌面卡片不再提供"用系统客户端打开"。** 桌面现在由标签页自己绘制（EGFX 之后画质和响应都跟得上），那个按钮成了只会在外部客户端里再开一个窗口的退路，容易被理解成"桌面其实还得靠外部程序"。会话断开或失败时，卡片上只保留重连、连接和断开。
- **The remote desktop card no longer offers "Open in system client".** The tab paints the desktop itself now (and since EGFX it keeps up), so the button only opened a second window in an external client and read as if the desktop still needed one. Connecting, reconnecting and disconnecting are what the card keeps, in the states where each applies.


- **服务器端文件可以拖到文件夹里移动、也可以复制粘贴了（#611）。** 之前只能在本地与远端之间拖拽，远端内部搬文件得靠"重命名"手打路径。现在把远端行拖到同列表里的文件夹行上就是移动（目标文件夹会高亮；勾选多行则整批移动，目标已存在同名项时拒绝覆盖而不是赌服务器行为）；右键菜单新增"复制"，把它放到应用的远端剪贴板里，"粘贴"就写进当前目录或右键的文件夹（同会话就地复制，跨会话仍走原有的跨会话复制），同名时自动变成 `a (1).txt` 而不是覆盖。快捷键为 ⌘/Ctrl+C、⌘/Ctrl+V；粘贴优先用远端剪贴板，但在文件管理器中重新复制过本地文件后（OS 剪贴板内容变了）自动回落到本地上传，保持 #508 的行为。

- **远程桌面连不上时，卡片会说清是哪一步出的错。** 之前失败只剩 `登录远程桌面失败: [CredSSP] CredSSP`——IronRDP 的 Display 只写到阶段名，真正的原因（密码被拒、证书不被接受、账户没有登录权限）留在错误链的下一层，用户拿不到任何线索。现在整条错误链都展开；会话没填用户名而服务端要求先登录（NLA）时，直接指出要补哪一项。
- **远程桌面改走图形流水线（EGFX + H.264），拖窗口、滚页面不再像放幻灯片。** 之前远端按经典位图更新逐块发原始像素，画面一动就是成片的未压缩数据。现在客户端在 Client Core Data 里声明支持 EGFX 并注册对应通道，服务器用编码传输；解码结果仍写进同一块缓冲区，标签页其余部分不用动。只注册通道而不声明标志时服务器根本不会把画面交给它，所以两处必须同时打开。另外补上了 H.264 解码器：服务器对普通桌面作业优先选 AVC 而不是 RemoteFX，没有解码器时客户端只能把 AVC 能力集从声明里剔除，会话看起来就像"EGFX 从没协商成功"；现在 AVC444 也能广告，两条视图都能解。解码库用的是 Cisco 官方的 OpenH264 预编译件（2.7.0），随安装包放在程序旁边，运行时加载并按官方公布的 SHA-256 校验——他们的二进制才带 H.264 专利覆盖，自己从源码编译的只有 BSD 许可；找不到时退回 RemoteFX，不影响连接。
- **画面不再堆积。** 远端每画完一次就通知一次，而一次拖拽或滚动产生的通知远多于窗口的重绘次数；每一次都是一整帧的拷贝加一次纹理上传，排起队来就是"桌面很快、看到的却是几帧前的画面"。现在同一时刻只允许一次发布在途，中间被跳过的那几次不丢内容——发布时读的是当前缓冲区。

- **A failed remote desktop says which step failed.** The card used to show only `logging on to the remote desktop failed: [CredSSP] CredSSP` — IronRDP's `Display` stops at the stage and leaves the reason (a refused password, a certificate the server will not accept, an account that may not log on here) in the source chain, so the user had nothing to go on. The whole chain is shown now, and a session with no user name against a server that requires NLA is told exactly which setting to fill in.
- **The remote desktop uses the graphics pipeline (EGFX with H.264), so dragging a window or scrolling a page is no longer a slideshow.** The far side used to repaint in classic bitmap updates, one rectangle of raw pixels at a time. The client now advertises EGFX in the Client Core Data and registers the matching channel, so the server sends coded output, and the decoded result still lands in the very same buffer, leaving the rest of the tab untouched. Registering the channel without the flag routes nothing to it, so both are switched on together. The H.264 decoder is there as well: a server prefers AVC over RemoteFX for ordinary desktop work, and without a decoder the client has to drop the AVC capability sets from its advertisement — which leaves a session looking like "EGFX never negotiated". AVC444 is advertised now too, and both of its views decode. The library is Cisco's prebuilt OpenH264 (2.7.0), shipped next to the app and loaded at runtime with a SHA-256 check against Cisco's published hashes: their binaries carry the H.264 patent coverage, a source build carries only the BSD license. Without it the session falls back to RemoteFX and still connects.
- **Frames are no longer queued up behind each other.** The far side announces a finished repaint, and a drag or a scroll produces far more of those announcements than the window redraws; each one is a whole-frame copy plus a texture upload, and a queue of them is precisely "the desktop is fast but what you see is a few frames old". Only one publish may now be in flight, and a skipped announcement loses nothing, because the publish reads the buffer as it stands.

- **打包版不再往 `error.log` 里写键盘诊断。** 为定位 #312 加的 `[KEY_DIAG_312]` 曾是无条件 WARN：macOS 上按下物理 Control 本身就是一个 C0 键码（U+0010–U+0018），所以一次普通的 Ctrl+C 会写三条 WARN，而打包版会把 WARN 以上持久化到 `error.log`。现在默认静默，需要取证时以 `MEATSHELL_KEY_DIAG=1` 启动即可拿到同样的日志；过滤逻辑本身未改动，真正的 Ctrl+W 仍由随后的字母事件产生 `^W`。
- **The packaged build no longer writes keyboard diagnostics to `error.log`.** The `[KEY_DIAG_312]` lines added while chasing #312 were unconditional WARN calls: on macOS a physical Control press *is* a C0 keycode (U+0010–U+0018), so an ordinary Ctrl+C produced three WARN lines, and packaged builds persist WARN+ to `error.log`. They are silent by default now; start with `MEATSHELL_KEY_DIAG=1` to get the same evidence back. The filter itself is unchanged — a real Ctrl+W still comes from the following letter event as `^W`.
- **macOS 调试构建不再每次链接都报 `__eh_frame section too large`。** `ui/*.slint` 全部编译进 Rust，debug 二进制的函数数让 `__eh_frame` 超过 ld64 的 16 MB 上限。`build.rs` 现在为 macOS 传给链接器 `-no_compact_unwind`，也就是 ld64 本来就会回退到的那条路（改用 DWARF CFI 解析栈帧），异常语义不变；链接参数走 `cargo:rustc-link-arg` 而不是 `RUSTFLAGS`，避免为一个只影响链接的标志让依赖（尤其是 Skia）整体重编。
- **macOS debug builds no longer print `__eh_frame section too large` on every link.** Every `ui/*.slint` compiles into Rust, and the resulting function count pushes `__eh_frame` past ld64's 16 MB ceiling. `build.rs` now passes `-no_compact_unwind` to the linker on macOS — the very fallback ld64 was taking on its own, which lets the DWARF CFI carry the unwinding, so exception semantics are unchanged. The flag travels as `cargo:rustc-link-arg` rather than through `RUSTFLAGS`, so a link-only setting does not force a rebuild of every dependency (Skia included).- **服务器端文件可以拖到文件夹里移动、也可以复制粘贴了（#611）。** 之前只能在本地与远端之间拖拽，远端内部搬文件得靠"重命名"手打路径。现在把远端行拖到同列表里的文件夹行上就是移动（目标文件夹会高亮；勾选多行则整批移动，目标已存在同名项时拒绝覆盖而不是赌服务器行为）；右键菜单新增"复制"，把它放到应用的远端剪贴板里，"粘贴"就写进当前目录或右键的文件夹（同会话就地复制，跨会话仍走原有的跨会话复制），同名时自动变成 `a (1).txt` 而不是覆盖。快捷键为 ⌘/Ctrl+C、⌘/Ctrl+V；粘贴优先用远端剪贴板，但在文件管理器中重新复制过本地文件后（OS 剪贴板内容变了）自动回落到本地上传，保持 #508 的行为。

- **Server-side files can be moved by dragging and copied by paste (#611).** Dragging used to work only between the local and the remote side; moving something inside the server meant retyping a path in Rename. A remote row dragged onto a folder row of the same list now moves there — the target folder lights up, a checked set travels as one batch, and a name already taken at the destination is refused instead of betting on what the server's `rename` does. The context menu gained Copy, which stashes the entries in the app's remote clipboard; Paste then writes them into the current folder or the right-clicked one (same session copies in place, another tab still uses the existing cross-session copy), duplicating to `a (1).txt` on a name clash rather than overwriting. Shortcuts are ⌘/Ctrl+C and ⌘/Ctrl+V; Paste prefers the remote clipboard but falls back to the local upload (#508) once the OS clipboard has changed, so copying files in Finder still works.

- **修复内嵌远程桌面在 Windows 上鼠标几乎无法移动的问题（#625）。** 之前标签页让客户端把远端的指针合成进画面帧里，自己再把系统光标藏起来；而指针只有在远端重绘画面时才会跟着走，标准箭头更是完全不画（Windows 要求客户端用「自己的默认指针」），于是桌面出来了、指针却几乎不动。现在标签页自己画指针：远端发来指针位图就按热点画在鼠标位置上，要求默认指针时显示系统箭头，远端隐藏指针时不画，三者始终只有一个光标；指针位置直接取本地的鼠标坐标，不再等远端重绘，因此跟随鼠标即时移动，点击落点也与看到的箭头一致。
- **Fix the mouse almost never moving in the embedded remote desktop on Windows (#625).** The tab used to have the client composite the far side's pointer into the frame and hid the OS cursor; but such a pointer only travels when the desktop repaints, and the standard arrow was not painted at all (Windows asks the client to use its own default pointer), so the desktop appeared while the pointer barely moved. The tab now draws the pointer itself: a bitmap from the far side is drawn at the mouse position anchored by its hotspot, the system arrow is shown when the far side asks for the default pointer, and nothing is drawn when the desktop hides it — always exactly one cursor. Its position comes straight from the local mouse, so it follows immediately instead of waiting for a repaint, and clicks land on the pixel the arrow points at.
- **系统信息弹窗与进程窗口的外观保持一致。** 修复标题栏 logo 与「系统信息 - IP」文字未垂直居中的问题；无边框平台同样加入透明边距、圆角面板和随亮色 / 暗色主题调整的投影，右下角手柄可拖动调整窗口大小。
- **The system-information window now matches the process window.** The title-bar icon and the "System information - IP" text are vertically aligned, and on frameless platforms the window gets the same transparent margin, rounded surface and theme-aware shadow, with a working bottom-right resize grip.

- **进程窗口支持搜索，并新增内存列、命令悬浮提示与窗口阴影。** 分离的进程监视窗口新增“内存(MB)”列（RSS 换算，保留一位小数）；命令列被省略时，鼠标悬停会弹出完整内容；顶部搜索框可按应用名模糊匹配、PID 或监听端口过滤（多个关键词用英文逗号分隔，任一命中即显示），无匹配时给出提示。无边框窗口的可视区域四周留出透明边距并绘制投影，阴影颜色随亮色 / 暗色主题调整，使进程窗口与主界面明显区分。为支持按端口和更完整的应用名搜索，**进程窗口打开时**采样扩展到 160 个进程（CPU 相同时按内存排序）并读取 `ss` / `netstat` 的监听端口；窗口关闭后自动回到原来的 CPU 前 40 个轻量采样，不再扫描端口。
- **Searchable process window with a memory column, command tooltips and a window shadow.** The detached process monitor gains a "MEM (MB)" column (RSS, one decimal); hovering a truncated command shows its full text, and a search box at the top filters by app name (`mysql` matches `mysqld`), PID or listening port (separate several searches with commas; any match is shown), with a dedicated empty-state message. The frameless window now keeps a transparent margin and draws a drop shadow coloured for the light or dark theme, so it reads as a distinct floating panel. **While the process window is open**, the sample grows to 160 processes (ties broken by memory) and listening ports are read from `ss` / `netstat`; closing it switches the session back to the original lightweight top-40 CPU sample without any port scan.

- **修复远程程序开启鼠标上报后右键、中键不会转发的问题（#603）。** 远程 TUI 开启鼠标上报（`?1000` / `?1002` / `?1003`）时，之前只有左键会转发：右键总是弹出 MeatShell 自己的菜单（或按设置执行右键复制 / 粘贴），中键总是执行粘贴，所以 Herdr 等程序收不到右键。现在右键和中键的按下、松开都会按程序要求的编码发给远程，按住右键 / 中键拖动也会报告实际按住的键（`34` / `33`）。需要本地菜单时按 Shift+右键，与 xterm 一致；程序未开启鼠标上报时行为不变。
- **Fix right and middle clicks never reaching programs that track the mouse (#603).** With mouse reporting on (`?1000` / `?1002` / `?1003`) only the left button was forwarded: a right-click always opened MeatShell's own menu (or the opt-in right-click copy / paste) and a middle-click always pasted, so Herdr and similar TUIs never saw a right-click. Right and middle presses and releases now go to the remote in the encoding it asked for, and a right / middle drag reports the button actually held (`34` / `33`). Shift+right-click still opens the local menu, as in xterm; nothing changes when the program has not turned mouse reporting on.


## [0.8.7] - 2026-12-07

- **液态铬的斜向高光会流动了。** 之前那是一整块固定的 104° 反光：静态渐变虽然贴近设计稿，但"液态"材质不动就只剩平涂感。现在高光画在一块比窗口宽 480px 的金属板上，板子在 16 秒内左右往复滑动，斜向阴影随之缓慢漂移。代价做了控制：不用逐帧 `animate`（那会让软件渲染整窗每秒重绘 60 次），而是以 160ms 一步（约 6 fps）推进，窗口失焦即停（#499 同一套空闲守卫），全屏终端里不绘制。
- **Liquid Chrome's reflection flows.** The skin used to paint one fixed 104° sheet: true to the design board, but a material called "liquid" that never moves reads as flat paint. The reflection is now painted on a plate 480px wider than the window, and the plate oscillates left↔right over 16s, so the diagonal shadow drifts with it. The cost is bounded: no per-frame `animate` (which would repaint the whole window 60 times a second in the software renderer) — it steps every 160ms (≈6 fps), stops when the window loses focus (the same idle guard as #499), and is not drawn in full-screen terminals.

- **三套皮肤不再把另一套明暗模式的颜色带到当前模式。** 液态铬在深色模式下，窗底和面板沿用了浅色铝材的渐变，侧栏、卡片、设置窗口里的内嵌区域会亮成一片白；现在深色下改为与 `skin-root` / `skin-panel` 同一梯度的深灰（`#1c1f24 → #16181b`、`#23272d → #1d2025`）。极光墨的窗底固定为深色薄层，浅色模式下会变成一个黑窗口配浅色卡片，现在随模式取色；它的内嵌面板和选中标签原本用白色薄纱，浅色下等于没有，现在浅色改用深色薄纱，顶边 1px 高光也改画成暗线。新增 `tests/ui_skin_palette.rs`：按住渲染结果断言四套皮肤 × 明暗两色的表面亮度，写死单模式的表面色会在这里失败。
- **The three skins stop carrying the other mode's colours.** In dark mode Liquid Chrome kept the light aluminium gradients, so the rail, cards and the inset areas inside Settings lit up near-white; dark now uses the same ladder as `skin-root` / `skin-panel` (`#1c1f24 → #16181b`, `#23272d → #1d2025`). Aurora Ink pinned its window base to a dark veil, which turned the light theme into a black window with pale cards, so that base follows the mode now; its inset surfaces and the active tab used a white veil that does nothing on the light washes, so light gets a dark veil instead, and the 1px top highlight becomes a dark rule there too. `tests/ui_skin_palette.rs` asserts the rendered luminance of every surface across the four skins in both modes, so a surface that hard-codes one mode fails the test.
- **修复连接串口后终端短暂无响应、回车像是不起作用的问题（#619）。** `$PATH` 命令索引原本只由启动时的后台线程建立，但终端命令补全浮层和命令栏下拉会在界面线程上调用同一个会阻塞的索引函数：索引还没建好时，界面线程就卡在扫描里（Windows 上 `PATH` 里若有断开的映射网络盘或无法访问的共享目录，一次 `read_dir` 可能卡几十秒）。这个扫描还发生在终端缓冲区的锁内，于是串口会话的输出泵也一起停住——刚连上串口时按回车看不到任何反应，必现；0.8.6 之前的版本没有该索引，所以不会出现。现在界面线程只读取已经建好的索引（`command_names_if_ready`），索引未就绪时补全先只显示历史记录，不再等待或触发扫描。
- **Fix the terminal going unresponsive right after a serial session connects, making Enter look dead (#619).** The `$PATH` command index is built by a background thread at startup, but the in-terminal completion popup and the command-bar dropdown called the same blocking accessor on the UI thread: while the index was still being built the UI thread sat inside the scan (on Windows a disconnected mapped drive or unreachable UNC entry in `PATH` can stall a `read_dir` for tens of seconds). That scan also ran while holding the tab's terminal buffer lock, so the serial session's output pump stalled with it — pressing Enter right after connecting showed nothing, every time; 0.8.6 added the index, which is why earlier versions were unaffected. The UI now only reads an index that is already built (`command_names_if_ready`) and shows history-only completions until it is ready, never waiting for it or starting it.
- **修复串口输出里出现孤立的 `ESC ]` 时终端长时间不再刷新（#619）。** OSC 52（远程程序复制到剪贴板）需要缓冲最长约 3 MiB 的序列，但 0.8.6 把「可能成为 OSC 52」的半个前缀（例如 `ESC ]`、`ESC ] 5`）也算作大缓冲。串口调试数据里若出现一个永远不会以 BEL / `ESC \` 结束的孤立 `ESC ]`，此后最多 4 MiB 的输出都会被扣在缓冲区里不显示——115200 波特率下相当于终端好几分钟没有任何反应，看起来就像回车不响应。现在只有已经确认是 `ESC ] 52 ;` 开头的序列才使用大缓冲，其余 OSC 仍按 4 KiB 上限处理并尽快回退（与 0.8.5 一致）；真正的 OSC 52 写入在前 5 个字节内就能确认，跨包拆分也不受影响。
- **Fix the terminal not repainting for a long time when a stray `ESC ]` shows up in serial output (#619).** OSC 52 (remote programs copying to the local clipboard) needs up to ~3 MiB of buffering, but 0.8.6 also granted the large budget to a half-typed candidate prefix such as `ESC ]` or `ESC ] 5`. If serial debug data contained a lone `ESC ]` that never terminates with BEL / `ESC \`, up to 4 MiB of subsequent output was withheld from the screen — on a 115200-baud line that is several minutes of a frozen-looking terminal, which reads as Enter not responding. Only a sequence already confirmed as `ESC ] 52 ;` gets the large buffer now; every other OSC keeps the 4 KiB cap and recovers quickly, as in 0.8.5. A real OSC 52 write confirms its prefix within the first five bytes, so a payload split across reads is unaffected.
- **修复串口标签页「按 Enter 重连」时旧连接没有收到关闭指令的问题（#619）。** 断开后按 Enter 重连会替换掉该标签页的会话句柄，但旧句柄只是被丢弃、没有收到 Close，串口端口因此由旧任务的退出时机决定何时释放；重连时若端口仍被占用就会打开失败，标签页停在「已断开」，之后每次 Enter 都只是在重复一次失败的重连。现在替换前会显式关闭旧会话，串口端口先释放再重新打开。
- **Fix the replaced session not being told to close when Enter reconnects a serial tab (#619).** Reconnecting a disconnected tab replaces the tab's session handle, but the old handle was only dropped, never sent Close, so when the serial port was released depended on the old task's exit timing. If the replacement opened the port while it was still held, the open failed, the tab stayed "Disconnected", and every later Enter just repeated the failing reconnect. The old session is now closed explicitly before the replacement is spawned, so the COM port is free before the reopen.

- **修复开启 SGR 鼠标上报后按住左键拖动的状态码错误、且不发送松开事件的问题（#615）。** 远程程序开启 `?1002` / `?1006` 后，按住左键拖动被报成 `35`（无按键移动），正确应为 `32`（左键拖动）；松开左键时也不会发出松开序列（SGR 下的小写 `m`）。因此 micro 无法拖动选择文本，Pi 等 TUI 也无法完成点击展开。现在拖动按「按键 + 32」上报，只在 `?1002` / `?1003` 模式下发送移动事件，每次转发的按下都会配对发送松开。
- **Fix left-button drags reporting the wrong code and never sending the release under SGR mouse tracking (#615).** With `?1002` / `?1006` on, a left drag was reported as `35` (motion with no button) instead of `32` (left drag), and letting go sent no release (the lowercase `m` in SGR), so micro could not drag-select text and TUIs such as Pi could not complete a click. Drags are now reported as button + 32, motion is only sent in `?1002` / `?1003` mode, and every forwarded press is paired with its release.
- **修复远程主机未安装 sudo 时 MCP `run_command` 误报「sudo 认证失败」的问题（#617）。** 使用 `sudo` / `run_as` 时若远程没有 sudo，原本返回退出码 126 和 `meatshell: sudo authentication failed`，容易让人以为保存的 SSH 密码错了。现在会先检查 sudo 是否存在，不存在时返回退出码 127 和 `meatshell: sudo executable not found on remote host`；sudo 确实拒绝时仍返回 126，并在后面附上 sudo 自己的错误信息（密码错误、不在 sudoers 中等），便于区分原因。
- **Fix MCP `run_command` reporting a missing sudo as an authentication failure (#617).** With `sudo` / `run_as` on a host without sudo, the call returned exit 126 and `meatshell: sudo authentication failed`, which reads as a wrong saved SSH password. sudo's presence is now checked first: without it the call returns exit 127 and `meatshell: sudo executable not found on remote host`. When sudo really does refuse, the exit is still 126, now followed by sudo's own message (incorrect password, not in sudoers, …) so the cause is clear.

## [0.8.6] - 2026-12-05

- **粘贴图片 / 文件时自动上传并粘贴路径（#605）。** 剪贴板里是截图、复制的图片或在资源管理器中复制的文件（没有文本）时，按 Ctrl+Shift+V、中键或右键粘贴，会通过当前标签页的 SFTP 连接上传到远端 `~/.cache/meatshell/paste/`（目录 0700、文件 0600，超过 7 天的自动清理），再把远端路径粘贴进终端，远端的 Claude Code、Codex 等 AI 工具可直接识别图片，tmux 中同样可用。本地终端会保存为本地临时文件。单个文件上限 50 MB，一次最多 10 个；上传进度和错误显示在 SFTP 状态栏。
- **Pasting an image or files uploads them and pastes the path (#605).** When the clipboard holds a screenshot, a copied picture or files copied in the file manager (and no text), pasting with Ctrl+Shift+V, middle-click or right-click uploads them over the tab's SFTP connection to `~/.cache/meatshell/paste/` on the server (folder 0700, files 0600, pruned after 7 days) and pastes the remote path, so Claude Code, Codex and similar agents on the server attach the image; it works the same inside tmux. Local shells get a local temp file. Up to 50 MB per file and 10 files at a time; progress and errors show in the SFTP status line.

- **远程程序可以复制到本地剪贴板（OSC 52，#605）。** tmux 复制模式、Claude Code、Codex、Neovim 等在 SSH 中通过 OSC 52 复制的内容，现在会写入本地剪贴板，不必退出程序再手动选择。只允许写入，读取剪贴板的请求一律不响应；单次最多约 3 MiB。可在 设置 › 输入「允许远程程序复制到剪贴板」中关闭（默认开启）；tmux 需要 `set -g set-clipboard on`。
- **Remote programs can copy to the local clipboard (OSC 52, #605).** Text copied over SSH with OSC 52 by tmux copy-mode, Claude Code, Codex, Neovim and others now lands on the local clipboard, without leaving the program to select it by hand. Writes only: requests to read the clipboard are never answered; up to about 3 MiB per copy. Turn it off under Settings › Input, "Let remote programs copy to the clipboard" (on by default); tmux needs `set -g set-clipboard on`.

- **MCP 运维能力增强：执行上下文、受控 sudo 与操作审计（#614）。** `run_command`（及 `meatshell cli exec`）新增 `cwd`、`env`、`stdin`：可在指定目录、带环境变量执行，并给交互式提示（如 `Y/n`）提供输入；写完输入后总会关闭标准输入，等待输入的命令不再卡到超时。`sudo` / `run_as` 可以 root 或指定账户运行，需在 设置 › MCP 中另行开启（默认关闭）；会话保存的密码通过标准输入交给 sudo，不会出现在命令行或返回结果中。新增操作审计日志（默认开启）：每次 MCP / CLI 对远程主机的操作都按主机记录在 `sessions.json` 旁的 `mcp-audit.jsonl`，请求已脱敏、不记录命令输出，并以 SHA-256 哈希链防篡改；可用新的 MCP 工具 `list_audit_log` 或 `meatshell cli audit --host <主机>` 查看。
- **MCP operations: execution context, controlled sudo and an audit log (#614).** `run_command` (and `meatshell cli exec`) gain `cwd`, `env` and `stdin`: run in a given folder with environment variables, and answer interactive prompts such as `Y/n`; input is always closed afterwards, so a command waiting for input no longer hangs until the timeout. `sudo` / `run_as` run as root or a named account, behind a separate Settings › MCP switch (off by default); the session's saved password is piped to sudo on stdin and never appears in the command line or the result. A new audit log (on by default) records every MCP / CLI operation against a host in `mcp-audit.jsonl` beside `sessions.json`, with the request redacted, no command output, and a SHA-256 hash chain that exposes edits; review it with the new `list_audit_log` MCP tool or `meatshell cli audit --host <host>`.

- **快速连接支持多级分组（#590）。** 分组可以嵌套，如「项目 / 开发」「项目 / 测试」：右键分组 › 新建子分组，或在分组名中用 `/` 分隔。列表按树形缩进显示，标题只显示本级名称，数量包含子分组；折叠分组会收起整个子树，搜索结果会保留匹配项的上级分组。重命名分组会连同子分组、会话、展开状态和颜色一起移动；只有子树内没有会话时才可删除。旧配置无需迁移，MCP / CLI 的分组过滤也会包含子分组。
- **Nested groups in Quick Connect (#590).** Groups can nest, e.g. "Project / dev" and "Project / test": right-click a folder › New subgroup, or separate names with `/`. The list is indented as a tree, headers show the folder's own name, and counts include subfolders; collapsing a folder hides its whole subtree, and search keeps the parents of a match. Renaming a folder moves its subfolders, sessions, open state and colours with it; a folder can be deleted only when nothing is filed beneath it. Existing configs need no migration, and the MCP / CLI group filter includes subfolders.

- **快速连接列表层级更清晰，支持标签颜色（#561）。** 分组标题改为带底色的色带，名称加粗，文件夹图标随展开 / 折叠变化，并显示会话数量；会话在分组下缩进并带层级引导线。右键会话或分组可从 8 种颜色中选择标签颜色（或无颜色）：分组颜色会着色色带、图标和引导线，会话自身颜色会着色图标并在左侧显示色条。
- **A clearer Quick Connect list with label colours (#561).** Folder headers sit on a tinted band with a bold name, an open/closed folder icon and a session count; sessions are indented under their folder on a guide line. Right-click a session or folder to pick one of 8 label colours (or none): a folder's colour tints its band, icon and guide, a session's own colour tints its icon and marks its left edge.

- **切换壁纸显示模式时预设遮罩透明度。** 选择「透明」时壁纸遮罩透明度设为 20%，选择「毛玻璃」时设为 60%，之后仍可用滑块调整。
- **Wallpaper display modes preset the transparency.** Choosing Transparency sets wallpaper transparency to 20%, Frosted glass to 60%; the slider still adjusts it afterwards.

- **终端提示输入密码时可直接选用「认证管理」里的密码。** 当 `sudo`、`ssh`、`git`、`passwd` 等命令停在密码提示（行尾冒号、且前面写着 password / passphrase / 密码 / 口令）时，光标下方会浮出一个「认证管理」小面板，列出设置里保存的密码条目；点一下就填入该密码并回车，不必再手打。面板只认光标所在那一行，注释行、密码文件内容、正在输入的命令行、以及 vim/htop 这类全屏界面都不会误弹；Esc 关闭，且只接受鼠标点击填入——按键仍然全部交给 shell，所以手动输密码、直接回车都不会被打断。密钥与 SSH Agent 类型的条目不会出现在列表里（它们没有可填的密码）。
- **Pick a saved credential when the terminal asks for a password.** When `sudo`, `ssh`, `git` or `passwd` stops at a password prompt (the line ends in a colon and names a password / passphrase / 密码 / 口令), a small Credentials panel opens under the cursor listing the logins saved in Settings; one click types that password and presses Return. Recognition only looks at the cursor's own line, so log lines, `passwd` file rows, a command being typed and full-screen programs such as vim or htop never trigger it. Esc closes it, and only a click fills — every keystroke still goes to the shell, so typing a password by hand or pressing Enter is never intercepted. Key and SSH-agent entries are left out: they have no password to fill.

- **RDP 会话变成可管理的标签页（#558）。** 以前打开 RDP 只是把账号交给系统远程桌面（Windows 的 mstsc、Linux/macOS 的 FreeRDP）就结束，独立窗口一关就再没有痕迹。现在 RDP 会话和 SSH 一样有自己的标签页：卡片上显示地址、登录账户、正在使用的客户端和当前状态，可一键重连或断开；标签页的状态圆点跟随客户端变化（客户端窗口被关掉就转黄），关闭标签页会同时结束远程桌面进程，不会在任务栏里留下孤立窗口。桌面画面仍由系统客户端在自己的窗口中绘制，本版不做窗口嵌入。
- **RDP sessions are managed tabs now (#558).** Opening an RDP session used to hand the account to the system remote desktop (mstsc on Windows, FreeRDP on Linux/macOS) and stop there, so the standalone window left no trace once it was closed. An RDP session now owns a tab like SSH does: the card shows the endpoint, the logon account, the client in use and the current state, with one-click reconnect and disconnect; the tab's status dot follows the client (it turns amber when the desktop window is closed), and closing the tab ends the remote desktop process instead of leaving an orphan window behind. The desktop itself is still painted by the system client in its own window — embedding those pixels is not part of this change.

- **命令栏输入时给出 OneKey 式补全（#583）。** 在命令栏敲命令时，下拉提示除了历史记录，还会列出本机 `$PATH` 里以所输内容开头的已安装命令（输入 `cle` 会补到 `clear`），这些行左侧带一个终端图标以便区分；匹配大小写不敏感，只补全命令名本身（输入空格后不再混入命令），`$PATH` 索引在启动时后台建立一次，Tab 补全到高亮项。
- **OneKey-style completion while typing in the command bar (#583).** The suggestion popup now lists installed `$PATH` commands that start with what you typed (`cle` → `clear`) next to matching history, marked with a terminal glyph on their row. Matching is case-insensitive, only the command word is completed (typing a space stops the command suggestions), the `$PATH` index is built once in the background at startup, and Tab completes the highlighted row.

- **终端里也能弹出命令补全候选（#583）。** 在终端自己的提示符行敲命令时，光标下方会像 IDE 一样弹出候选列表（输入 `cle` 列出 `clear`、`clears` 等），第一行默认选中；↑/↓ 切换，Tab 或鼠标点击接受，Esc 关闭，关闭后继续输入会重新弹出。接受时只把缺少的后缀发给 shell，因此 shell 的行编辑状态不被破坏，本地与远端会话都适用。为避免误报，只有“提示符 + 单个命令词 + 光标右侧空白”的行才会弹出；识别 `$`、`#`、`%`、`❯`、`➜`、`λ`、`»`、`➤` 结尾的提示符（含 powerlevel10k 的双行样式），带路径与 git 状态装饰的提示符、注释行、重定向行以及 vim/htop 等全屏程序一律不弹。输入完整命令名（如 `cd`）或已经带有参数（如 `git checkout`）时也不打扰。
- **An IDE-style completion popup inside the terminal (#583).** Typing a command on the shell's own prompt line now opens a candidate list under the cursor (`cle` lists `clear`, `clears`, …) with the best row selected; ↑/↓ move, Tab or a click accepts, Esc closes, and typing again reopens it. Accepting sends only the missing suffix to the PTY, so the shell's own line editing is never disturbed, and it works for local and remote sessions alike. A popup only appears for "prompt + one bare command word + blank to the right of the cursor"; prompts ending in `$`, `#`, `%`, `❯`, `➜`, `λ`, `»` or `➤` are recognised (including powerlevel10k's two-line style), while decorated prompts carrying a cwd or git state, comment lines, redirections and full-screen programs such as vim or htop never open one. A complete command name (`cd`) or a word followed by arguments (`git checkout`) is left alone.

- **远端 GPU 实时监控。** 已连接的 Linux 服务器若安装了 NVIDIA 驱动，侧栏会新增一行 GPU：进度条显示所有显卡中最高的利用率，右侧显示显存总用量，多卡时追加 `×N`。系统信息窗口新增 GPU 状态表，逐卡显示型号、利用率、显存和显存占用。没有 NVIDIA 工具或查询失败时整块自动隐藏，不影响 CPU / 内存监控；`nvidia-smi` 连续无输出时停止调用，不会在无可用驱动的主机上反复占用资源，但 60 秒后会自动重试，驱动升级或模块重载恢复后 GPU 行会自己回来。兼容 NVIDIA 容器镜像和精简系统：会从 `/usr/local/nvidia/bin` 等路径查找工具，缺少 `timeout` 时也能采样。
- **Live remote GPU monitoring.** For a connected Linux server with NVIDIA drivers, the sidebar gains a GPU row: the bar shows the highest utilization across cards, the label shows total VRAM, and multi-GPU servers append `×N`. The system-info window gains a GPU status table with per-card name, utilization, VRAM and VRAM usage. Without NVIDIA tooling, or when the query fails, the row hides itself and CPU/memory monitoring is unaffected; repeated empty `nvidia-smi` output stops the query instead of respawning it on hosts with no usable driver, but a retry runs automatically after 60 seconds so the row returns once a driver upgrade or module reload finishes. NVIDIA container images and minimal systems are supported: the tool is looked up in paths such as `/usr/local/nvidia/bin`, and sampling still works without `timeout`.
- **可切换外观皮肤：信号舱 / 极光墨 / 液态铬。** 壁纸与主题 › 主题 中新增三套皮肤，选中即同时切换材质与配色，默认主题逐像素不变。**信号舱**：深墨底 + 钠橙强调色，标题栏下一条 18px 的吞吐信号带（画当前会话的网络采样，带一条缓慢扫过的光带），资源面板的 CPU 改画成环形表，标签页去掉方框、改为文字下 2px 光条。**极光墨**：琥珀 / 苔绿 / 品红三层光晕，面板 68% 半透明让光透进来，而不是把壁纸糊成白雾。**液态铬**：浅色铝材，对角高光加一道窄反射，卡片包边做成上亮下暗的 1px 金属边。
- **Switchable appearance skins: Signal Room / Aurora Ink / Liquid Chrome.** Three skins in Wallpaper & theme › Theme; picking one changes the material and the palette together, and the default theme stays pixel-identical. **Signal Room**: deep ink with a sodium accent, an 18px throughput strip under the title bar (it plots the active connection's network samples and carries a slow sweep of light), the resource panel's CPU drawn as a ring gauge, and tabs that drop the box for a 2px light under the label. **Aurora Ink**: amber, moss and rose washes with the panels at 68% so the light comes through instead of a white haze. **Liquid Chrome**: light aluminium with a diagonal specular band and cards edged in 1px metal, bright on top, shadowed below.

- **macOS 不再往 .app 包内写数据（#587）。** 之前从 `/Applications` 运行时，会话、`secret.key`、`known_hosts`、日志和单实例用的 `ipc.sock` 都写在 `meatshell.app/Contents/MacOS/` 下：包内出现 socket 导致 `codesign --verify --strict` 失败，而每次升级都会整体替换 .app，包内数据随之丢失（只靠 Application Support 里的镜像才保住会话）。现在 .app 内的程序一律使用 `~/Library/Application Support/dev.meatshell.meatshell`，日志在其下的 `log/`，`Contents/` 保持只读。旧版本留在包内的配置会在首次启动时迁移过去：用户目录还没有会话时整体复制，`known_hosts` 中缺少的条目会补齐，包内原文件不做改动。数据目录位于 .app 内或不可写时，启动日志会给出警告。
- **macOS no longer writes data inside the .app bundle (#587).** Run from `/Applications`, MeatShell kept its sessions, `secret.key`, `known_hosts`, logs and the single-instance `ipc.sock` in `meatshell.app/Contents/MacOS/`: the socket made `codesign --verify --strict` fail, and every upgrade replaces the whole bundle, so that data was lost (sessions only survived through the mirror in Application Support). A bundled build now always uses `~/Library/Application Support/dev.meatshell.meatshell`, with logs in its `log/` folder, and leaves `Contents/` read-only. Data an older build left in the bundle is carried over on first launch: the whole profile when the per-user folder has no sessions yet, plus any `known_hosts` entries it lacks; the bundle's own files are left as they are. The startup log warns when the data folder is inside an .app or cannot be written.

- **停靠面板不再互相遮挡（#582）。** 侧栏停在左/右、快捷命令停在底部时，两边的面板都按整条边排布，在角上重叠：快捷命令盖住了左侧的资源面板和快速连接卡片，卡片内容被截在下面。收起侧栏后，左侧卡片又会压到底部的折叠图标栏上。现在先为四边的折叠图标栏留出位置，左右两侧的面板占满中间的高度，顶部和底部的面板只排在左右面板之间；同一条边上多个面板的分隔线也按各自的范围计算。
- **Docked panels no longer cover each other (#582).** With a sidebar on the left or right and quick commands docked at the bottom, each stack was laid out along its whole edge, so they overlapped in the corner: quick commands covered the left resource panel and the quick-connect card, cutting off its list. With the sidebar folded, the left card ran down over the bottom tool strip as well. Every edge's folded tool strip is now reserved first, the left and right stacks fill the height between them, and the top and bottom stacks only span the width between the side stacks; dividers between panels on one edge are measured within that edge's span.

- **通过符号链接启动时不再读到另一套会话库（#588）。** 把程序链接到 PATH（例如 `/usr/local/bin/meatshell`）后用 `mcp serve` 启动，数据目录会按链接所在位置推导，在 `/usr/local/bin/config` 新建一份只含当时会话的旧副本，之后 GUI 里新建的会话在 MCP 客户端里一直看不到，也没有任何提示。现在推导数据目录（以及 `data-dir.txt` 旁注文件）前先解析出程序的真实路径，链接启动和直接启动使用同一份会话库。自动选择数据目录时，`list_sessions` / `get_session` 的结果会附带当前使用的 `data_dir`；数据目录落在 PATH 中的文件夹时，启动日志会给出警告。
- **Starting through a symlink no longer reads a different session store (#588).** With the binary linked onto PATH (such as `/usr/local/bin/meatshell`) and started as `mcp serve`, the data folder was worked out from the link's location: a stale copy appeared in `/usr/local/bin/config` holding only the sessions of that first launch, and sessions created later in the app never showed up in the MCP client, with no warning. The executable's real path is now resolved before the data folder (and the `data-dir.txt` sidecar) is derived, so a link and a direct launch share one store. When the data folder is chosen automatically, `list_sessions` / `get_session` results include the `data_dir` in use, and the startup log warns when the data folder sits in a folder on PATH.

- **Kali 提示符里的 `㉿` 不再显示成空格（#559）。** Kali 默认的 zsh 提示符 `┌──(root㉿主机名)` 中，用户名和主机名之间的 `㉿`（U+327F）在内置终端字体和原有的回退字体里都没有字形，于是显示成两格空白。现在各平台的回退字体列表末尾加入了带该符号的韩文字体（Windows 为 Malgun Gothic，macOS 为 Apple SD Gothic Neo，Linux 为 Noto Sans CJK / NanumGothic），这类符号可以正常绘制。
- **The `㉿` in Kali's prompt no longer shows as a blank (#559).** In Kali's default zsh prompt `┌──(root㉿hostname)`, the `㉿` (U+327F) between user and host has no glyph in the bundled terminal font or in any of the previous fallback fonts, so it showed as a two-cell gap. Each platform's fallback list now ends with a Korean font that has it (Malgun Gothic on Windows, Apple SD Gothic Neo on macOS, Noto Sans CJK / NanumGothic on Linux), so these symbols are drawn.
- **修复 `clear` 之后向上滚动又看到清屏前的内容。** `clear` 和 Ctrl+L 在终端没有 E3 能力时只发送 `CSI 2J`、不发送 `CSI 3J`，而 MeatShell 之前只在该序列下丢弃自己保存的回滚历史和 resize 重放流，于是清屏后向上滚动会把清屏前的输出重新显示出来。现在两种序列都会丢弃；判断放在喂给解析器之后，tmux / vim 这类全屏程序每帧用 `CSI 2J` 重绘时不会清掉普通屏的历史，也不会截断它的重放流。
- **Fix pre-clear output coming back when scrolling up after a `clear`.** `clear` and Ctrl+L send only `CSI 2J` when the terminal has no E3 capability (no `CSI 3J`), and MeatShell dropped its own scrollback history and resize replay stream only for `CSI 3J`, so scrolling up after clearing showed the pre-clear output again. Both sequences now drop them; the check runs after feeding the parser, so full-screen programs that repaint with `CSI 2J` every frame (tmux, vim) lose neither the normal screen's history nor its replay stream.

- **修复 alt+tab 切走再切回后终端不响应滚轮和点击。** 按住鼠标键时切换窗口，Windows 会直接断开鼠标捕获而不发送松开事件，winit 只重置捕获计数、不补发 Released，于是 Slint 的鼠标 grab 一直挂在按下时的元素上：之后的滚轮和点击都被路由给它、不再做命中测试，终端对两者都不再响应。现在窗口失焦时会派发 `PointerExited` 清掉 grab 和 hover 状态，鼠标移回来即恢复。
- **Fix the terminal ignoring the wheel and clicks after alt+tab.** Switching windows while a mouse button is held makes Windows break the mouse capture without sending a release, and winit only resets its capture count instead of synthesizing the Released event, so Slint's mouse grab stays on the element that was pressed: later wheel and click events are routed to it without hit-testing, and the terminal stops reacting to both. Losing window focus now dispatches `PointerExited`, clearing the grab and hover state; the next mouse move restores them.

## [0.8.5] - 2026-11-25

- **设置搜索。** 设置侧栏顶部新增搜索框，可搜索所有页面的设置项：名称、说明、分组标题、页面名称以及下拉选项 / 按钮文字，中英文均可搜索，与界面语言无关；多个词同时匹配。输入时右侧显示结果列表，每条标注所在页面；点击结果或按回车打开第一条，会跳转到对应页面、滚动到该设置并短暂高亮。
- **Search in Settings.** A search box at the top of the Settings sidebar finds any setting on any page by its name, description, section heading, page name or option / button text, in English or Chinese whatever the UI language; several words must all match. Results replace the page while you type, each tagged with its page; click one, or press Enter for the first, to jump to that page with the setting scrolled into view and briefly highlighted.

- **壁纸显示模式：透明 / 毛玻璃。** 壁纸与主题 › 沉浸式 中新增“壁纸显示模式”。“透明”（默认）保持壁纸清晰，透过半透明面板显示；“毛玻璃”将整个窗口背后的壁纸模糊，并按浅色 / 深色主题叠加对应色调，亮色壁纸不再在面板间隙处刺眼。模糊副本在加载壁纸时一次生成（约 200 KB），不增加渲染开销；独立的编辑器、进程和系统信息窗口同样生效。
- **Wallpaper display mode: Transparency / Frosted glass.** Wallpaper & theme › Immersive gains a "Wallpaper display mode". Transparency (the default) keeps the wallpaper sharp behind the translucent panels; Frosted glass blurs it behind the whole window and tints it light or dark to match the theme, so a bright wallpaper no longer glares between panels. The blurred copy is made once when the wallpaper loads (about 200 KB), so drawing costs nothing extra, and the detached editor, process and system info windows follow the mode too.

- **底层遮罩不透明度。** 透明模式下新增“底层遮罩不透明度”滑块（0–80%，默认 40%）：在所有面板下方铺一层与主题背景同色、覆盖整个窗口的遮罩，面板保持原有透明度。调高可压住与主题不搭的壁纸，例如深色模式下的浅色壁纸。
- **Backdrop layer opacity.** In Transparency mode a new "Backdrop layer opacity" slider (0–80%, default 40%) lays one layer in the theme's background colour under all panels, across the whole window, while the panels keep their own transparency. Raise it to tone down a wallpaper that clashes with the theme, such as a light wallpaper in dark mode.

- **扁平面板布局（#584）。** 壁纸与主题 › 面板 中新增“扁平面板”开关：关闭时保持圆角悬浮卡片和卡片间距；开启后去掉圆角和间距，面板之间改用 1px 细线分隔，侧栏、终端和欢迎页都会随之调整。默认关闭。感谢 @zcz-09。
- **Flat panel layout (#584).** A "Flat panels" switch in Wallpaper & theme › Panels: off keeps the rounded floating cards with gaps between them; on drops the rounding and gaps and divides the panels with 1px lines, across the sidebars, the terminal and the welcome page. Off by default. Thanks @zcz-09.

- **文件夹上传 / 下载改为并发传输（#580）。** 传输文件夹时先列出全部文件，所有文件立即以“排队中”出现在传输面板，再最多 4 个同时传输，大量小文件的文件夹明显更快。每个文件可单独取消，单个文件失败不会中断其余文件，结束后汇总结果。感谢 @MyMaskKing。
- **Folder uploads and downloads transfer files concurrently (#580).** A folder transfer now lists every file first, shows them all as queued rows in the transfer panel straight away, then moves up to 4 at a time, so folders full of small files finish much faster. Each file can be cancelled on its own, one failed file no longer stops the rest, and the results are summed up at the end. Thanks @MyMaskKing.

- **右上角工具栏图标统一，不再有常亮的按下状态（#579）。** 设置、传输、主题、会话同步、命令栏、置顶、更新七个图标统一为 16px 和同一套中性色：深色模式下不再有孤立的琥珀色太阳图标，命令栏按钮也不会因为命令栏默认开启而一直显示成按下的灰块（隐藏时图标变暗）。悬停与弹窗打开改用淡强调色底，并带 120ms 过渡。感谢 @A-noble。
- **macOS 上右上角图标不再偏高（#579）。** 有原生标题栏时，标签栏上方还留着悬浮卡片的 10px 内边距，之前只按标题栏高度计算，七个图标比标签栏中线高出 10px、压在标签栏上沿。现在按卡片内边距一起计算，图标与标签文字同一条中线，设置 / 传输弹窗也随之下移对齐。
- **Consistent top-right toolbar icons, no permanently pressed button (#579).** The seven icons (settings, transfers, theme, session sync, command bar, pin, updates) now share one 16px size and one neutral colour: the lone amber sun is gone, and the command bar button no longer looks pressed just because the bar is on by default (its glyph dims while the bar is hidden). Hover and open-popup states use a faint accent wash with a 120ms fade. Thanks @A-noble.
- **The top-right icons no longer sit too high on macOS (#579).** With a native title bar the tab strip is another 10px down — the floating-card inset above it — but the icons were placed from the title-bar height alone, so all seven rode 10px above the strip's centre line and crossed its top edge. They are now centred on the strip, and the Settings / Transfers popups follow them down.

## [0.8.4] - 2026-11-22

- **最近连接。** 欢迎页的会话列表上方显示最近连接过的会话；Home 以侧栏显示时，没有打开任何标签的主区域会显示最近连接列表，一键重连。每行显示会话类型、地址和相对时间（如“3 分钟前”），悬停出现 × 可单独移除，也可清空全部；最多保留 20 条。面板透明度跟随 壁纸与主题 中的面板不透明度。
- **Recent connections.** The welcome page shows the sessions you connected to recently above the session list, and with Home shown as a sidebar the empty main area lists them, one click to reconnect. Each row shows the session type, address and a relative time ("3 min ago"); a × on hover removes one entry and Clear removes them all. Up to 20 are kept, and the panel follows the panel opacity set on the Wallpaper & theme page.

- **SSH 支持 X11 转发（#565）。** 会话编辑窗口 › 高级 中可开启 X11 转发，远端图形程序会显示在本机的 X 服务器上（Windows 下如 VcXsrv、Xming）。可指定 `DISPLAY` 和 `.Xauthority` 文件，留空则使用环境变量。远端只拿到随机生成的假 cookie，本机真实的 X 授权信息不会发送给服务器。感谢 @nilxbit。
- **X11 forwarding for SSH sessions (#565).** Turn it on in the session editor's Advanced section and remote graphical programs open on your local X server (VcXsrv or Xming on Windows). `DISPLAY` and the `.Xauthority` file can be set, or left blank to use the environment. The server only ever sees a random stand-in cookie; your real X credentials never leave this machine. Thanks @nilxbit.

- **文件列表新增全选（#566）。** 远程列表和双栏本地列表的表头新增全选框：未选、部分选中显示横线、全部选中显示对勾，点击即可全选或取消全选，筛选时只作用于当前显示的文件。远程列表获得焦点时 Ctrl+A（macOS 为 Cmd+A）效果相同。之后下载、删除、上传、复制等批量操作都作用于选中的项目。
- **Select all in the file lists (#566).** The remote list and the split view's local list have a select-all box in the column header: empty, a dash when some rows are checked, a tick when all are. A click checks every row, or clears them, and only the rows the filter shows count. Ctrl+A (Cmd+A on macOS) does the same when the remote list has focus. Download, delete, upload and copy then act on the checked items.

- **连接后可自动收起 Home 侧栏（#573）。** 设置中开启“连接后自动收起 Home 侧栏”后，当前终端连接成功时会话列表自动收起，点击 Home 图标可再次展开。默认关闭。感谢 @chan-commits。
- **Optionally collapse the Home sidebar after connecting (#573).** With "Auto-collapse Home after connecting" on in Settings, the session list collapses once the active terminal connects; click Home to expand it again. Off by default. Thanks @chan-commits.

- **面板与终端改为悬浮卡片（#560）。** 停靠的面板和终端区域四周留出统一间距、带圆角，边界更清楚；分隔条只在悬停或拖动时显示。深色模式下卡片使用略亮的填充色（#2D3440），面板边缘不再与背景混在一起。
- **Panels and the terminal are floating cards (#560).** Docked panels and the terminal area get one even gap and rounded corners, so their edges are clear; dividers only show on hover or while dragging. In dark mode the cards use a lighter fill (#2D3440) so panel edges no longer blend into the background.

- **Ubuntu 26.04（Wayland）下从 dock 启动会多出一个图标。** 在默认的自动渲染器模式下，启动时不会预先创建 Slint 后端，于是 `set_xdg_app_id` 返回 `NoPlatform` 且错误被丢弃，窗口因此没有 Wayland `app_id`，GNOME 无法把它与已固定的 `meatshell.desktop` 关联，就在 dock 里新建了一个图标。现在启动时总是先创建后端再设置 app id，设置失败也会写进日志。感谢 @suinxinliulang。
- **Extra dock icon when the app is started from the dock on Ubuntu 26.04 (Wayland).** In the default automatic renderer mode the Slint backend was not created before the app id was set, so `set_xdg_app_id` failed with `NoPlatform`, the error was discarded and every window was created without a Wayland `app_id`: GNOME could not match it to the pinned `meatshell.desktop` entry and added a second icon. The backend is now always created first and a failure to set the id is logged. Thanks @suinxinliulang.

- **老旧服务器只支持 SHA-1 MAC 时握手失败。** SSH 与 SFTP 连接在 SHA-2 MAC 之后追加 `hmac-sha1-etm@openssh.com` 与 `hmac-sha1` 作为最后的回退，面向只提供 MD5 / SHA-1 MAC 的老旧交换机、NAS 等设备，它们此前会在密钥交换后报 “No common MAC algorithm”。现代 SHA-2 仍排在前面，服务器支持时不会降级；仅提供 `hmac-md5` 的设备仍无法连接（russh 没有 MD5 MAC）。
- **Handshake failed when an old server only offered SHA-1 MACs.** SSH and SFTP connections now append `hmac-sha1-etm@openssh.com` and `hmac-sha1` after the SHA-2 MACs as last-resort fallbacks, so older switches, NAS boxes and network gear that advertise only MD5 / SHA-1 MACs no longer fail with "No common MAC algorithm" after key exchange. Modern SHA-2 stays first, so a server that supports it never downgrades. Devices offering only `hmac-md5` still cannot connect, because russh has no MD5 MAC.
- **macOS 上 App Store 版 Bitwarden 的 SSH Agent 无法使用（#528）。** 新增 App Store 版（沙盒）Bitwarden 的套接字路径 `~/Library/Containers/com.bitwarden.desktop/Data/.bitwarden-ssh-agent.sock`。同时，能连接但没有任何密钥的 Agent 会被跳过并继续尝试下一个：macOS 下 `$SSH_AUTH_SOCK` 指向系统自带的 launchd Agent，它通常是空的，此前会挡住 Bitwarden 并报“SSH Agent 中没有密钥”。无需再手动设置 `SSH_AUTH_SOCK`。感谢 @BH2WFR 排查。
- **Bitwarden's SSH agent from the Mac App Store was not found (#528).** meatshell now also looks for the sandboxed App Store build's socket at `~/Library/Containers/com.bitwarden.desktop/Data/.bitwarden-ssh-agent.sock`. An agent that answers but holds no keys is now skipped for the next one: on macOS `$SSH_AUTH_SOCK` is launchd's own agent, which is usually empty and used to hide Bitwarden with "The SSH agent has no keys". Setting `SSH_AUTH_SOCK` by hand is no longer needed. Thanks @BH2WFR for tracking it down.
- **macOS 上 RDP 报“当前环境没有图形显示”而无法连接（#570）。** macOS 应用本来就没有 `DISPLAY` / `WAYLAND_DISPLAY`，此前一律被拦下。现在 macOS 优先使用 FreeRDP 3 的原生 SDL 客户端（`sdl-freerdp` / `sdl-freerdp3`，`brew install freerdp` 即自带），无需 XQuartz；只有 XQuartz 提供了 `DISPLAY` 时才会再尝试 X11 版 `xfreerdp`。Linux / BSD 不变。
- **RDP failed on macOS with "no graphical display here" (#570).** A macOS app never has `DISPLAY` / `WAYLAND_DISPLAY`, so every connect was refused. macOS now uses FreeRDP 3's native SDL client first (`sdl-freerdp` / `sdl-freerdp3`, included in `brew install freerdp`), no XQuartz needed; the X11 `xfreerdp` is only tried when XQuartz provides `DISPLAY`. Linux and BSD are unchanged.

- **修复在终端按 Ctrl+C 后 SFTP 面板跳回用户目录的问题（#577）。** 手动浏览 SFTP 面板后，在终端按 Ctrl+C 重绘的提示符会被当作一次目录上报，面板被拉回 shell 所在目录（如 `/root`）。现在 Ctrl+C 不再移动面板；执行命令或 `cd` 后仍会像以前一样跟随。
- **Fix Ctrl+C in the terminal sending the SFTP panel back to the home folder (#577).** After browsing the SFTP panel by hand, the prompt redrawn by Ctrl+C counted as a new directory report and pulled the panel back to the shell's folder (such as `/root`). Ctrl+C no longer moves the panel; running a command or `cd` still makes it follow as before.

- **修复一次拖入多个文件时，同名冲突逐个询问的问题（#572）。** 一次拖放的所有文件和文件夹现在只询问一次“替换 / 保留两份 / 取消”，选择适用于整批。
- **Fix one name-conflict prompt per item when dropping several files at once (#572).** A drop of several files and folders now asks "replace / keep both / cancel" once, and the answer applies to the whole drop.

- **修复 Windows 上在双栏之间拖动文件后界面像是卡死的问题（#575）。** 拖动结束时弹出的对话框会出现在窗口后面且不响应，现在等拖动完全结束后再打开，对话框会显示在最前面。
- **Fix the window seeming frozen after dragging files between the split-view halves on Windows (#575).** The dialog opened as the drag ended came up behind the window and inactive; it now opens once the drag has fully finished, in front.

- **修复清空回滚历史的程序（如 Grok CLI）中选区消失的问题（#560）。** 程序清空回滚历史时，仍在屏幕上的选区现在会保留。
- **Fix the selection vanishing in programs that clear the scrollback, such as Grok CLI (#560).** A selection still on screen now survives the scrollback being cleared.

- **跳板机下拉框可滚动、可搜索（#567）。** 会话较多时列表不再超出窗口，可按名称或主机筛选。感谢 @chan-commits。
- **The jump host dropdown scrolls and can be searched (#567).** Long session lists no longer run off the window, and you can filter by name or host. Thanks @chan-commits.

- **修复设置页和会话窗口底部内容被遮挡的问题。** 可滚动的设置页面和会话编辑窗口现在能完整滚动到底部。感谢 @nilxbit。
- **Fix the bottom of scrollable settings pages and the session dialog being cut off.** They now scroll all the way to the end. Thanks @nilxbit.

## [0.8.3] - 2026-11-15

- **新增认证管理，多个会话可共用同一套登录信息（#526）。** 设置 › 认证管理 中保存一次用户名和登录方式（密码 / 键盘交互 / 私钥文件及私钥密码，或 SSH Agent），可编辑、删除，并显示每个认证被多少个会话使用。SSH 会话在编辑窗口中选择认证后，自身的登录字段会隐藏并跟随该认证；修改认证会同步到所有使用它的会话，密码和私钥加密保存且只存一份。删除认证时，相关会话各自保留一份登录信息，不会因此无法连接。导出文件保持独立完整，导入时不会关联本机的认证。
- **Saved credentials shared by sessions (#526).** Settings › Credentials stores a username and login method once (password / keyboard-interactive / key file and passphrase, or SSH agent), with edit, delete and a count of the sessions using each one. An SSH session that picks a credential hides its own login fields and follows it; editing the credential updates every session that uses it, and the secrets are encrypted at rest and stored once. Deleting a credential leaves its sessions with their own copy of the login, so nothing stops working. Exports stay self-contained and imports never link to local credentials.

- **支持通过 Bitwarden 等 SSH Agent 中的密钥登录（#528）。** 会话编辑窗口和认证管理新增“SSH Agent”认证方式，会话不保存任何密码或私钥。支持 Bitwarden、1Password、KeePassXC 和 OpenSSH Agent（Windows 下使用 Agent 管道，其他系统依次使用 `$SSH_AUTH_SOCK` 和 Bitwarden 自带的套接字）。会先逐个试探密钥，只有服务器接受的密钥才请求签名，因此 Bitwarden 只会弹出一次确认；等待批准最长 120 秒。RSA 密钥使用服务器支持的 rsa-sha2-256 / rsa-sha2-512 签名。
- **Log in with keys from an SSH agent such as Bitwarden (#528).** The session editor and Settings › Credentials gain an "SSH agent" method; the session stores no password or key. Bitwarden, 1Password, KeePassXC and the OpenSSH agent work (the agent pipe on Windows, else `$SSH_AUTH_SOCK`, then Bitwarden's own socket). Keys are offered without a signature first, so the agent is only asked to sign, and Bitwarden only prompts, for the key the server accepts; approval may take up to 120 s. RSA keys sign with the rsa-sha2-256 / rsa-sha2-512 the server supports.

- **新增终端配色方案，深色、浅色模式各选一套。** 内置 34 套 iTerm2-Color-Schemes 配色，并可导入、删除 `.itermcolors` 文件。配色决定终端背景、文字、光标、选区和 16 色 ANSI，终端跟随浅色 / 深色切换；“默认”保留原有颜色。选区颜色过亮时自动调淡，保证文字可读。新的 设置 › 终端配色 页面提供深色 / 浅色切换、实时预览、搜索和导入。
- **Terminal colour schemes, one for dark mode and one for light.** 34 built-in schemes from iTerm2-Color-Schemes, plus importing and deleting `.itermcolors` files. A scheme sets the terminal background, text, cursor, selection and the 16 ANSI colours, and the terminal follows the light/dark switch; Default keeps the existing colours. Selection colours that are too bright are toned down so the text stays readable. The new Settings › Terminal colors page has dark/light chips, a live preview, search and import.

- **支持 PowerShell 7、Git Bash、Nushell 及自定义本地终端（#533，#538）。** 自动检测 PowerShell 7（pwsh）、Nushell（nu）以及 Windows 下的 Git Bash，并显示在快速连接的 “system” 分组和新建标签菜单中；Git Bash 通过 Git 的安装目录查找，不会误用 WSL 的 `bash.exe`。设置 › 本地终端 中可按名称、程序、参数和启动目录添加任意终端。
- **PowerShell 7, Git Bash, Nushell and custom local shells (#533, #538).** PowerShell 7 (pwsh), Nushell (nu) and, on Windows, Git Bash are detected and listed in Quick connect's "system" group and the new-tab menu; Git Bash is found through the Git installation, never WSL's `bash.exe`. Settings › Local shells adds any other shell by name, program, arguments and start folder.

- **可在设置和右键菜单中选择外部编辑器（#553）。** 新增 设置 › SFTP › 外部编辑器：选择或填写程序路径和可选的启动参数（`{file}` 代表文件位置，不写则放在最后），“外部程序编辑”用它打开下载的副本，保存后仍自动上传；留空则使用系统默认程序。“外部程序查看 / 编辑”改为鼠标悬停展开的二级菜单，可选系统默认程序，或“选择程序…”只对当前文件使用其他程序（Windows 下弹出系统“打开方式”对话框，不会修改文件关联）。程序直接启动、不经过 shell，文件名无法注入命令。
- **Choose the external editor, in Settings and from the menu (#553).** New Settings › SFTP › External editor: a program (browse or type it) and optional arguments (`{file}` marks where the file goes, otherwise it is appended). "Edit externally" opens the downloaded copy in it and still uploads every save; left empty, the system default app is used. "Open externally" and "Edit externally" open hover submenus: the default app, or "Choose program…" for that file only (on Windows the system "Open with" dialog, which never changes file associations). Programs start directly, never through a shell, so a file name cannot inject commands.

- **终端支持右键复制或粘贴（可选，#557）。** 设置中开启后，在终端中右键：有选区时复制，否则粘贴；Shift+右键打开原来的菜单。多行粘贴仍按设置确认。感谢 @chan-commits。
- **Opt-in right-click copy or paste in the terminal (#557).** When enabled in Settings, a right-click copies the selection, or pastes when nothing is selected; Shift+right-click opens the usual menu. Multi-line paste confirmation still applies. Thanks @chan-commits.

- **传输列表的单行显示中加入每个任务的实时速度（#539）。** 感谢 @old-rubick。
- **Per-transfer speed in the single-line transfer rows (#539).** Thanks @old-rubick.

- **工具栏图标移入标题栏。** Windows / Linux 下右上角的工具栏图标现在位于标题栏中、窗口控制按钮左侧，不再浮在标签栏上方，标签栏不再为它们预留空间；设置与最小化按钮之间的间距加大，更不容易误点。macOS 保持不变。
- **Toolbar icons move into the title bar.** On Windows and Linux the top-right toolbar icons now sit in the title bar next to the window controls instead of floating over the tab row, which no longer reserves room for them; a wider gap between Settings and Minimize makes them harder to mis-click. macOS is unchanged.

- **优化预设主题配色。** 悬停、浮层和边框颜色带上一点预设强调色，不再发灰，选中项更醒目；暖黄暗色的强调色加深，按钮白字更清楚。选择预设或自定义颜色时自动关闭沉浸式配色，主题立即生效。
- **Refined preset themes.** Hover, raised and border shades take a little of the preset's accent instead of going grey, and the selected item stands out more; the Warm Yellow dark accent is deeper so white button text reads better. Picking a preset or custom colour switches immersive colours off so the theme applies straight away.

- **路径栏支持补全：本地和远端路径都可以按 Tab 或点击候选文件夹补全。** 在路径框里输入时，下方会列出匹配的文件夹（大小写不敏感，最多 8 个，隐藏目录需以 `.` 开头才显示）；↑/↓ 选择，Tab 补全并继续列出子目录，Enter 或单击直接进入，补全后光标停在路径末尾可直接继续输入；路径栏为空时按 Tab 列出当前目录。本地补全在后台线程读盘，远端补全向服务器临时列一次目录但不改变面板位置与状态；结果按 tab 缓存，改前缀不会重复请求。
- **Path fields complete folders now, locally and remotely.** Typing in a path box lists the matching folders below it (case-insensitive, at most eight; hidden folders only when the fragment starts with a dot). ↑/↓ moves the selection, Tab completes and keeps drilling into the chosen folder, Enter or a click navigates there (the caret lands at the end of the completed folder, ready to keep typing), and Tab on an empty box lists the current folder. Local completion reads the folder on a background thread; remote completion asks the server for one directory listing without navigating the panel or touching its status, and the answer is cached per tab so changing the fragment costs no extra round trip.

- **双栏右栏新增“筛选名称”，两栏列表从此对齐。** 双栏且面板足够宽时，右侧远端列表上方和左侧一样出现筛选框：输入即按名称过滤（大小写不敏感），沿用当前排序列，切换目录后仍然生效，且不需要重新连服务器（过滤的是已读到的完整列表）。过滤时清空勾选，避免看不见的勾选项继续留在计数里。左右两行筛选框同时出现/收起，所以两栏的列头和文件行从同一高度开始。
- **The remote half of the split view has its own name filter, and the two listings now line up.** When the split view is on and the panel is wide enough, a filter box sits above the right listing just like the local one: typing filters names (case-insensitively), follows the current sort column, survives navigation, and costs no extra SFTP round trip because the full listing is already in memory. Changing the filter clears the checked set so hidden checks cannot keep the toolbar count alive. Both filter rows appear and disappear together, so the two column headers and file rows start at the same height.

- **双栏界面整理：双栏开关不再混在“文件 / 隧道”标签里，远端地址栏移入右栏。** “文件”和“隧道”是同级标签，双栏只是文件视图的一种显示方式，现在和折叠按钮一起放在工具栏右端；开启双栏后工具栏只保留标签、勾选操作和双栏开关，远端路径、收藏、位置、复制/粘贴、上级、刷新、上传都移到右侧列表上方的地址栏，与左侧本机地址栏同高，不再一上一下。
- **Tidier split view: the Split view toggle no longer sits among the Files / Tunnels tabs, and the remote path bar moves into the right pane.** Files and Tunnels are peers, while splitting is a view mode for the file list, so the toggle now sits at the right end of the toolbar next to the collapse button. With the split view on, the toolbar keeps only the tabs, the checked-item actions and the toggle; the remote path, bookmark, places, copy/paste, up, refresh and upload controls move into a path bar above the right listing, level with the local pane's own bar instead of one row higher.

- **本机“位置”下拉的小改进：最近项可单独移除、收藏可上下排序、可打开所在文件夹。** 最近列表悬停出现 ×，只删这一条（“清除最近访问”仍在）；收藏行悬停出现 ↑ / ↓ 调整顺序（顺序会保存，决定菜单里的先后）；菜单底部新增“打开所在文件夹”，用系统文件管理器打开左侧当前目录。
- **Local places menu polish: remove one recent entry, reorder bookmarks, open the folder in the file manager.** Recent rows show a × on hover that drops just that entry (the bulk "Clear recent" stays); bookmark rows show ↑ / ↓ to reorder them (the order is saved and drives the menu); a new "Open in file manager" item at the bottom opens the folder the pane is showing.
- **本机侧列表支持隐藏文件开关、点列头排序和按名称筛选。** 路径栏新增“眼睛”按钮切换隐藏/系统项（Windows 属性、Unix 点文件），默认隐藏，AppData、$RECYCLE.BIN 不再占满列表；名称、大小、修改时间列头可点击，按升序 → 降序 → 默认（文件夹在前、自然名称序）循环，当前排序列高亮并带箭头；面板够宽时路径栏下多一行筛选框，输入即按名称过滤（大小写不敏感），切换目录保留。隐藏开关与排序列随布局保存。
- **The local list gained a hidden-files toggle, clickable column headers and a name filter.** The path bar has an eye button for hidden/system entries (Windows attributes, dotfiles on Unix), off by default so AppData and $RECYCLE.BIN no longer flood the list. Name/size/modified headers cycle ascending → descending → default (folders first, natural name order), with the active column highlighted and arrowed. Wide panes get a filter row under the path bar: typing filters by name (case-insensitive) and survives navigation. The hidden-files and sort preferences are saved with the layout.

- **上传到远端时遇到同名文件会先询问（替换 / 保留两份 / 取消），不再静默覆盖。** 拖拽、粘贴、上传按钮、选择文件上传走同一套判断：目标目录已有同名项时只弹一次；“替换”覆盖同名文件（文件夹则合并），“保留两份”以“名称 (1)”上传（远端自动找空闲名字），取消则不上传并在状态栏提示。若确实覆盖了已有文件，完成提示会标注“（已覆盖）”。
- **Uploading onto an existing remote name now asks first (replace / keep both / cancel) instead of overwriting silently.** Drag-and-drop, paste, the upload button and the file picker all go through the same check: one prompt per batch, "Replace" overwrites the files (folders merge), "Keep both" uploads as "name (1)" (the worker picks the first free remote name), and cancelling stops the upload with a status-line note. When a replacement did happen, the completion message says "(overwritten)".

- **修复连接部分旧系统时报错 “wrong server signature” 的问题（#564）。** CentOS 5/6、旧的网络设备等仍在使用 1024 位 RSA 主机密钥，此前会在握手阶段被拒绝。SSH 库 russh 升级到 0.61 后可以正常连接；小于 1024 位的 RSA 主机密钥仍会被拒绝，与 OpenSSH 一致。已保存的会话、已信任的主机和私钥文件不受影响。此次升级同时包含安全公告 RUSTSEC-2026-0154 的修复。
- **Fix "wrong server signature" when connecting to some older systems (#564).** CentOS 5/6, older network gear and similar still use 1024-bit RSA host keys, which were refused during the handshake. With the SSH library russh upgraded to 0.61 they connect; RSA host keys under 1024 bits are still refused, as in OpenSSH. Saved sessions, trusted hosts and key files are unaffected. The upgrade also contains the fix for advisory RUSTSEC-2026-0154.

- **修复批量上传时部分文件报错 “open sftp upload channel” 的问题（#554）。** 每个文件都会单独打开一个 SFTP 通道，数量一多就超出服务器的 MaxSessions 限制。现在每个连接最多同时传输 4 个文件，其余按顺序排队、显示“排队等待中”，排队期间可以取消；单个文件仍保持高速传输，传输时也可以继续浏览目录。
- **Fix some files failing with "open sftp upload channel" in batch uploads (#554).** Every file opened its own SFTP channel, and a large batch went past the server's MaxSessions limit. Each connection now transfers at most 4 files at a time; the rest wait in order, show "Queued" and can be cancelled while waiting. Each file still transfers at full speed, and browsing keeps working during transfers.

- **修复 tmux 中显示中文时调整窗口大小导致程序闪退的问题（#544）。** 宽字符（中文 / emoji）在右边缘被截断时终端解析库会崩溃，现已升级修复；之后如再发生崩溃，原因会先写入 error.log。
- **Fix a crash when resizing while tmux shows Chinese text (#544).** The terminal parser crashed when a resize cut a wide (CJK / emoji) glyph at the right edge; it is upgraded, and any crash is now written to error.log first.

- **修复日志洪流时在回滚视图中选择文本，选区不断下滑的问题。** 回滚历史达到 10 万行上限后，选区和查找位置现在会随淘汰的旧行一起移动，始终停留在原来的文字上。
- **Fix the selection sliding down while selecting in scrollback during a log flood.** Once the 100,000-line scrollback is full, the selection and the find position now move with the evicted lines and stay on their text.

- **修复日志洪流时拖动滚动条卡顿数秒的问题。** 界面线程现在能及时拿到终端缓冲区，拖动保持流畅，输出解析速度不受影响。
- **Fix the scrollbar stalling for seconds during a log flood.** The UI thread now gets the terminal buffer promptly, so dragging stays smooth without slowing output.

- **修复 壁纸与主题 页面底部的遮罩滑块被遮挡的问题。**
- **Fix the Overlay slider being hidden at the bottom of the Wallpaper & theme page.**

## [0.8.2] - 2026-11-08

- **标签页菜单可记录会话日志，查找显示数量并支持跳转（#535）。** SSH、Telnet、串口和本地终端标签页的右键菜单新增“开始记录会话日志...”：选择保存位置（默认为会话日志目录下的 `<名称>_<时间戳>.log`），先写入当前屏幕内容，记录期间该项变为“停止记录会话日志”。查找栏现在同时搜索回滚历史和当前屏幕，显示“当前/总数”（无匹配时显示“无结果”），可用 Enter / Shift+Enter 或上下按钮跳转，两端循环并自动滚动到匹配处，当前匹配项高亮更明显。
- **Session log from the tab menu, and find shows a count and steps through matches (#535).** The tab context menu of SSH, Telnet, serial and local tabs gains "Start session log...": pick where to save (the session-log folder and `<name>_<timestamp>.log` are proposed), the current screen is written first, and while recording the item reads "Stop session log". The find bar now searches scrollback as well as the screen, shows "current/total" (or "No results"), and steps with Enter / Shift+Enter or the up/down buttons, wrapping at both ends and scrolling the match into view; the current match gets a stronger highlight.

- **RDP 会话支持更多 FreeRDP 选项（#530）。** 会话编辑窗口新增：FreeRDP 服务器兼容模式（Linux / macOS）、旧版 TLS、管理员会话（/admin）、智能缩放、证书策略（忽略 / 首次信任 / 拒绝不受信任）、网络类型、声音重定向、剪贴板共享、图形加速（GFX），以及每行一个的高级 FreeRDP 参数（支持中文别名，如 `网络=局域网`、`音频=开`）。感谢 @andnnl。
- **More FreeRDP options for RDP sessions (#530).** The session editor gains FreeRDP server compatibility (Linux / macOS), legacy TLS, administrative session (/admin), smart sizing, a certificate policy (ignore / trust on first use / reject untrusted), a network profile, sound redirection, clipboard sharing, graphics acceleration (GFX), and advanced FreeRDP arguments, one per line, with Chinese aliases such as `网络=局域网` and `音频=开`. Thanks @andnnl.

- **默认启用 VT100 线条绘制（#543）。** nvtop、mc 等 ncurses 程序用 `ESC ( 0` 绘制的边框、坐标轴和进度条不再显示成 q x l k m 字母（温度 `35°C` 也不再显示成 `35fC`），与 xterm、Windows Terminal、PuTTY 一致。已有会话同样默认开启，如有需要可在会话设置中关闭。`reset` 命令现在也会恢复普通字符集，TUI 异常退出后终端不会一直显示成线条字符。
- **VT100 line drawing is on by default (#543).** Borders, axes and bars that ncurses programs such as nvtop and mc draw with `ESC ( 0` no longer show up as the letters q x l k m (and `35°C` no longer as `35fC`), matching xterm, Windows Terminal and PuTTY. Existing sessions get it too; it can still be turned off in the session settings. `reset` now also restores the normal character set, so a TUI that crashes cannot leave the terminal drawing letters as lines.

- **大量日志输出时渲染更流畅、内存占用更低。** 持续输出时以 60 Hz 渲染（原为 30 Hz），每帧原地更新而不再重建所有文字元素；回滚历史改用紧凑存储，10 万行彩色日志的内存从约 72 MB 降到约 40 MB，彩色日志的处理速度约提升一倍。
- **Smoother rendering and lower memory under heavy log output.** Sustained output renders at 60 Hz (was 30 Hz) and updates text in place instead of rebuilding every text element each frame; scrollback uses a compact layout, so 100k coloured log lines take about 40 MB instead of 72 MB, and coloured log streams are processed about twice as fast.

- **本机侧支持收藏和最近访问（#532 后续）。** 左侧路径栏新增 ☆（面板较窄时隐藏）：点一下收藏当前文件夹，已收藏时高亮；“位置”下拉里多出“收藏”和“最近”两段，收藏可悬停删除，最近可一键清空。打开的本地文件夹会按时间倒序记入最近（去重、最多 15 条），收藏最多 50 条；两者都对整台机器生效，换会话、重启后仍在。Windows 下同一目录的不同大小写/结尾斜杠按同一个处理。
- **Local bookmarks and recent folders in the split view (follow-up to #532).** The left path bar gained a ☆ (hidden when the pane is too narrow): click it to bookmark the current folder, highlighted while bookmarked; the places menu now has Bookmarks and Recent sections, bookmarks can be removed on hover and Recent cleared in one click. Opened local folders are remembered newest-first (de-duplicated, 15 at most), bookmarks are capped at 50, both apply to the whole machine and survive restarts and session switches. On Windows the same folder is recognised regardless of case or a trailing separator.

- **双栏会记住上次的状态、本机目录和分隔比例，本机侧新增“位置”下拉（#532）。** 上次开着双栏，下次打开就还是双栏；左侧回到上次所在的文件夹（U 盘拔掉或网络盘不可用时自动回到主目录并提示），拖动过的分隔条比例也一并记住。左侧路径栏原来的“主目录”按钮换成“位置”下拉：主目录 / 桌面 / 下载 / 文档，以及本机的各个盘符（带卷标），点一下即可跳转。盘符枚举在后台线程完成，断线的网络驱动器不会卡住界面。
- **The split view remembers its state, its local folder and the divider share, and the local side has a places menu (#532).** If the split view was open, it opens that way next time; the left pane returns to the folder it was showing (a removed USB stick or an unmounted network drive falls back to the home folder with a note), and the divider's share is remembered too. The local path bar's home button became a places menu: Home, Desktop, Downloads, Documents, and every drive on this machine (with its volume label), one click each. Drives are enumerated off the UI thread, so a dead network drive cannot stall the window.

- **修复双栏本地面板可能冻结窗口、以及复制含环目录会无限递归的问题（#520 后续）。** 本地路径解析不再在界面线程访问文件系统：输入指向已断开的网络盘或休眠 NAS 的路径时窗口不再卡住，找不到/不是文件夹的错误改由后台列目录线程报告。从资源管理器拖入的文件夹复制现在会跳过已复制过的物理目录（符号链接或 Windows 联接点成环时不再无限递归），拒绝把文件夹复制到它自己的子目录里，并有 32 层深度上限兜底。
- **Fix the local pane freezing the window and copying link loops forever (follow-up to #520).** Resolving a typed local path no longer touches the filesystem on the UI thread, so a mapped drive that has gone away or a sleeping NAS cannot hang the window; the background listing thread reports "no such folder / not a folder" instead. Folder copies from the file manager now skip physical folders they have already copied (a symlink or Windows junction loop can no longer recurse), refuse to copy a folder into its own subfolder, and stop at a 32-level depth cap as a backstop.

- **修复登录后终端只显示“Last login”、没有提示符也无法输入的问题（#524）。** Shell 集成初始化命令以前在 `Last login:` 提示后立即输入，若登录脚本启动了菜单、`read` 或堡垒机选择界面，命令会被当作它们的输入，终端看起来就卡死了。现在会等 shell 在提示符上安静下来后再输入，不会输入到 `Password:`、`Select [1-3]:` 之类的提问中；即使初始化没有完成，输出也会在 5 秒内正常显示。
- **Fix the terminal showing only "Last login" with no prompt and no input (#524).** The shell-integration setup used to be typed right after the `Last login:` banner, so a menu, `read` or bastion picker started by the login scripts took it as input and the terminal looked frozen. It is now typed only once the shell sits quietly at a prompt, never into questions such as `Password:` or `Select [1-3]:`, and output is shown within 5 s even if the setup never completes.

- **修复连接 macOS 主机后 “Last login” 之后没有任何输出的问题（#541）。** 0.8.1 加入的 zsh 按键绑定让初始化命令超过了 macOS 终端单行 1024 字节的限制，命令被截断而没有执行。现在 bash 和 zsh 只接收各自需要的部分，两者都保持在限制以内。
- **Fix macOS hosts showing nothing after "Last login" (#541).** The zsh key bindings added in 0.8.1 pushed the setup line past macOS's 1024-byte terminal line limit, so it was cut off and never ran. Bash and zsh now each receive only their own part, both well under the limit.

- **修复 Shift + 方向键、选区和登录脚本提问相关的问题（#542）。** Shift / Alt / Ctrl 与方向键、Home/End、PageUp/PageDown、Delete、F1–F12 组合时不再丢失修饰键，Shift + 左/右 可在 TUI 中选择文本；按 Esc 或在启用鼠标的程序中左键单击会清除终端选区；登录脚本询问 `(y/n)`、`[Y/n]`、`yes/no` 等问题时不再输入 Shell 集成命令，在提问处打字只会暂缓初始化，回车后在真正的提示符出现时继续。
- **Fix Shift+arrow keys, selection clearing and login-script questions (#542).** Shift / Alt / Ctrl combined with the arrow keys, Home/End, PageUp/PageDown, Delete and F1–F12 keep their modifier, so Shift+Left/Right select text in TUIs; Esc, or a left click in a mouse-aware program, clears the terminal selection; and the shell-integration setup is no longer typed into login-script questions such as `(y/n)`, `[Y/n]` or `yes/no` — typing at such a question only delays the setup until Enter, after which it goes out at the real prompt.

- **修复展开高级选项后会话窗口底部按钮被遮挡的问题（#525）。** “测试连接 / 取消 / 创建”现在固定在窗口底部，不再随内容一起被裁掉。
- **Fix the session dialog's buttons disappearing with advanced options open (#525).** Test connection / Cancel / Create are now pinned to the bottom of the dialog instead of being clipped off with the content.

- **SFTP 删除会删除所有勾选项，支持 Del 键，并优先显示修改时间（#531）。** 右键已勾选的行会显示“删除选中项”并删除全部勾选项；文件列表中按 Del（macOS 上为 Cmd+Backspace）删除勾选项或高亮行，不再转发给终端；普通宽度的面板也能看到修改时间列。
- **SFTP deletes every checked entry, supports the Del key and shows Modified sooner (#531).** Right-clicking a checked row offers "Delete checked items" and deletes the whole selection; Del (Cmd+Backspace on macOS) in the file list deletes the checked entries or the highlighted row instead of going to the terminal; and an ordinary-width panel now has room for the Modified column.

- **修复串口按键卡顿、松开后仍继续响应的问题（#534）。** Windows 串口的写入不再等待读超时，按住方向键松开后光标会立即停下，回车也不再迟钝。
- **Fix serial keystrokes lagging and replaying after release (#534).** Writes to Windows COM ports no longer wait behind the read timeout, so the cursor stops as soon as a held arrow key is released and Enter responds at once.

- **修复快捷命令中名为 “default” 的分组重复出现的问题（#534）。** 任何大小写的 “default” 现在都视为默认分组，列表中只显示一个，保存在其中的命令也能正常显示。
- **Fix a quick-command group named "default" appearing twice (#534).** "default" in any case now means the built-in group, so the list shows it once and the commands saved under it are visible.

- **修复 WSL 损坏时 MeatShell 启动后长时间不显示窗口的问题（#537）。** 判断是否显示 WSL 时改为读取注册表，不再在启动时运行 `wsl.exe`。
- **Fix MeatShell taking minutes to show its window when WSL is broken (#537).** Whether to list WSL is now read from the registry instead of running `wsl.exe` at startup.

- **修复 macOS 上 SFTP 文件列表在文件名列上无法滚动的问题（#540）。** 触控板滚动只在指针确实位于终端输出上时才交给终端。
- **Fix the SFTP file list not scrolling over the file names on macOS (#540).** Trackpad scrolling now goes to the terminal only while the pointer is actually over the terminal output.

- **修复 macOS 上“打开下载目录”和 SFTP “用外部程序打开”无反应的问题。** 现在使用 macOS 的 `open` 命令。感谢 @qingbinzeng。
- **Fix "Open download folder" and SFTP "Open externally" doing nothing on macOS.** They now use macOS's `open` command. Thanks @qingbinzeng.

## [0.8.1] - 2026-10-30

- **SSH 保活可在设置中调整（#515）。** 新增“设置 → 连接”页：可开关 SSH 保活，设置发送间隔（5–300 秒，默认 30 秒）和断开前允许的连续无响应次数（2–10 次，默认 3 次）。保活可防止空闲连接被 NAT、防火墙或校园网关静默回收；服务器连续无响应时会直接提示连接已关闭并可按 Enter 重连，不必等到按键才发现。设置同时作用于终端、SFTP、跳板机和 MCP 连接，对新建连接生效。
- **Configurable SSH keepalive (#515).** A new Settings → Connection page turns SSH keepalives on or off and sets the interval (5–300 s, default 30 s) and how many keepalives in a row may go unanswered before disconnecting (2–10, default 3). Keepalives stop NAT, firewalls and campus gateways from silently dropping idle connections; when the server stops answering, the tab now reports the closed connection with Enter to reconnect instead of waiting for a keypress. The setting covers terminal, SFTP, jump-host and MCP connections and applies to new connections.

- **配色主题预设与沉浸式配色开关。** “设置 → 壁纸”更名为“壁纸与主题”，新增配色主题选择：默认、纯白、雾灰、钛灰、钴蓝、鼠尾草绿、暖黄、樱花粉、VS Code、IDEA、Xcode、JetBrains、Cursor、Claude Code，以及用一个颜色生成配色的“自定义”。每个预设都有深色和浅色两套，随深浅模式切换，独立窗口同步使用。新增“沉浸式配色”开关（默认开启）：关闭后壁纸仍作为背景，但不再改变界面颜色或自动切换深浅模式。
- **Color theme presets and an immersive colors switch.** Settings → Wallpaper is now "Wallpaper & theme" with a color theme picker: Default, White, Mist Gray, Titanium Gray, Cobalt Blue, Sage Green, Warm Yellow, Sakura Pink, VS Code, IDEA, Xcode, JetBrains, Cursor, Claude Code, and Custom, built from one color of your choice. Every preset has dark and light variants that follow the light/dark switch, and detached windows use it too. A new "Immersive colors" switch (on by default) keeps a wallpaper as the backdrop without recoloring the interface or flipping light/dark when turned off.

- **从资源管理器拖文件到双栏会按落点区分去向。** 拖到左侧本机面板即复制到该目录（重名自动保留两份），拖到右侧远程面板或终端区域则照旧上传到远程当前目录；复制在本机后台线程完成，结果写在左侧状态栏。
- **Files dropped from Explorer go where you drop them in the split view.** Dropping on the local half copies the file into that folder (keeping both on a name clash); dropping on the remote half or the terminal uploads it to the remote directory as before. The copy runs on a background thread and reports the result in the local pane's status line.

- **SFTP 双栏支持拖拽互传。** 双栏模式下，把文件或文件夹从左侧本机列表拖到右侧远程列表即可上传，反向拖动即可下载；被拖动的行若是多个勾选项之一，则整组一起传输。拖动时鼠标旁显示条目名（多选时显示数量），接收文件的那一半会蓝色高亮；拖回同一侧则取消，不会有任何传输。远程行拖出面板外仍然是原来的“拖到资源管理器”。
- **Drag files between the split view's panes.** In the local/remote split view, drag a file or folder from the local list onto the remote list to upload it, or the other way round to download it; a row that is one of several checked items drags the whole checked set. While dragging, the item name (or a count for a multi-item drag) follows the cursor and the receiving half is highlighted in blue; dropping back on the same side cancels with no transfer. Dragging a remote row outside the panel still starts the existing drag-to-Explorer/Finder.

- **SFTP 新增双栏（本地/远程）模式。** 面板工具栏新增“双栏”按钮：左侧显示本机文件夹，右侧仍是远程目录，两边都可浏览、多选，左右默认各占一半，拖动中间分隔条可调整宽度，双击分隔条恢复居中。本地侧点击“上传”或右键“上传到服务器”，可把勾选的条目（或点击的那一行）连同整个文件夹传到右侧当前目录；远程侧右键“下载到本地文件夹”或“下载选中项到本地文件夹”，则把文件或文件夹直接下载到左侧当前目录，重名时统一询问替换还是保留两份，下载完成后左侧列表自动刷新。工具栏原有的路径栏、书签、排序等仍管理右侧的远程目录。感谢 @qux-bbb（#520）。
- **Split (local/remote) view for SFTP.** A new "Split view" button in the panel toolbar shows this machine's folders on the left while the remote directory stays on the right; both sides can be browsed and multi-selected, they start at an even split, the divider between them can be dragged, and double-clicking it restores the middle. On the local side, "Upload" (or the right-click "Upload to server") sends the checked entries — or the clicked row — including whole folders into the remote folder on the right; on the remote side, "Download to local folder" / "Download checked to local folder" writes files and folders straight into the local folder on the left, asking once whether to replace or keep both when names collide, and the local list refreshes itself when the download finishes. The toolbar's path bar, bookmarks and sorting keep driving the remote side as before. Thanks @qux-bbb (#520).

- **SFTP 支持粘贴上传（#508）。** 在资源管理器、访达或 IDE 中复制文件或文件夹后，在 SFTP 面板右键“粘贴”即可上传到当前目录（右键文件夹时上传到该文件夹）；文件列表获得焦点时也可直接按粘贴快捷键。其他按键仍会交给终端，不会丢失输入。
- **Paste to upload in SFTP (#508).** Copy files or folders in Explorer, Finder or an IDE, then right-click › Paste in the SFTP panel to upload them to the current folder (or to the folder you right-clicked); the paste shortcut also works while the file list has focus. Other keys still go to the terminal, so no keystroke is lost.

- **本地终端里的 ssh 连接可一键加入会话列表（#501）。** 右键本地终端标签页选择“加入会话列表”，MeatShell 会读取该标签页中正在运行的 ssh 命令（支持 user@host、-p、-l、-i、-J、-o 选项及 ~/.ssh/config 别名），保存为会话并打开编辑窗口。已有相同会话时直接使用；密码不会被保存，首次连接时再输入。
- **Add a local tab's ssh connection to the session list (#501).** Right-click a local terminal tab and choose "Add to session list": MeatShell reads the ssh command running in that tab (user@host, -p, -l, -i, -J, -o options and ~/.ssh/config aliases), saves it as a session and opens it in the session editor. An existing matching session is reused; no password is saved, so the first connect asks for it.

- **Telnet 支持保存账号密码并自动登录（#507）。** Telnet 会话的编辑窗口新增“用户名”和“密码”，连接后自动回应设备的登录提示（login:、Username:、用户名：等）和密码提示。每种提示只回应一次，登录失败时交还给用户手动输入；留空的项由用户自己输入。
- **Telnet username and password auto-login (#507).** Telnet sessions gain Username and Password fields; MeatShell answers the device's login prompt (login:, Username:, 用户名：…) and password prompt with them. Each prompt is answered once, a failed login hands control back to you, and a blank field is left for you to type.

- **导入 FinalShell 配置时一并导入端口转发。** 本地、远程和 SOCKS5（动态）端口转发都会随会话导入。感谢 @Venshao。
- **FinalShell import brings port forwards along.** Local, remote and SOCKS5 (dynamic) port forwards are now imported with each session. Thanks @Venshao.

- **“设置 → MCP”显示可一键复制的客户端配置。** 页面给出本机的 mcpServers 配置 JSON，右上角带复制按钮；启动命令会按安装方式生成（Windows、macOS、.deb、AUR、AppImage、Flatpak 均可直接使用）。
- **Copyable MCP client config in Settings → MCP.** The page shows the mcpServers JSON for this installation with a copy button in the corner; the launch command matches how MeatShell is installed (Windows, macOS, .deb, AUR, AppImage and Flatpak all work as pasted).

- **修复 `sudo -s` 切换 root 后文件管理器不再跟随终端目录的问题（#513）。** 感谢 @old-rubick。
- **Fix the file manager no longer following the terminal after `sudo -s` (#513).** Thanks @old-rubick.

- **修复 zsh 中 Home、End、PageUp、PageDown、Delete 键无效的问题（#519）。** 未使用 oh-my-zsh 等配置（例如只装了 starship）时，这些键没有反应或输出 `~` 等字符。现在会为尚未绑定的按键补上默认绑定，已有的绑定保持不变。
- **Fix Home, End, PageUp, PageDown and Delete in zsh (#519).** Without a framework such as oh-my-zsh (for example with only starship), these keys did nothing or typed characters such as `~`. Keys that are not already bound now get the usual bindings; existing bindings are left alone.

- **修复 macOS 上独立窗口内容被窗口按钮遮挡的问题（#360）。** “进程”“系统信息”和编辑器窗口顶部现在留出标题栏，红绿灯按钮不再压在第一行上。资源面板和 SFTP 面板的空白处也改为普通光标，只在拖动时显示移动光标。
- **Fix macOS window buttons covering detached windows' content (#360).** The Processes, System information and editor windows now keep a title strip at the top, so the traffic-light buttons no longer sit on the first row. The empty areas of the resource and SFTP panels also show the normal cursor, switching to the move cursor only while dragging.

- **修复通过 Claude 桌面端远程桥接调用 MCP 会话工具时报错的问题。** 桥接层会丢弃 `session_id` 参数，导致会话相关工具全部提示缺少参数；现在同时接受 `saved_session_id`。
- **Fix MCP session tools failing through Claude desktop's remote bridge.** The bridge drops the `session_id` argument, so every session tool reported it missing; `saved_session_id` is now accepted as well.

## [0.8.0] - 2026-10-23

- **中国大陆用户可通过下载镜像一键更新。** 界面为中文且系统时区为中国大陆时区（按 Asia/Shanghai 等时区名判断，新加坡、香港、台北等其他 UTC+8 地区仍直连 GitHub）时，一键更新可通过镜像下载。“设置 → 软件更新”新增“下载镜像”列表，内置 v4、v6、cdn、axisnow.gh-proxy.org 四个镜像，可添加或删除，右侧显示各下载源（含 GitHub）的测速结果。默认自动选择最快的源，也可点击某一行固定使用；失败时依次换用其他源，最后回到 GitHub。镜像只负责传输，所有下载仍按 GitHub 发布的 SHA-256 校验。
- **Download mirrors for one-click updates in mainland China.** With the Chinese UI and a mainland China time zone (matched by name such as Asia/Shanghai, so Singapore, Hong Kong, Taipei and other UTC+8 regions stay on GitHub), one-click updates can download through mirrors. Settings → Updates gains a "下载镜像" list with v4, v6, cdn and axisnow.gh-proxy.org built in; mirrors can be added or removed, and every source, GitHub included, shows its speed-test result. The fastest source is picked automatically, or a row can be clicked to fix it; on failure the other sources are tried in turn, GitHub last. Mirrors only carry bytes: every download is still verified against the SHA-256 published on GitHub.

- **更新提示改为工具栏图标。** 新版本提示条已移除，右上角工具栏新增更新图标：检测到新版本时图标右上角显示红点，点击即打开“设置 → 软件更新”。
- **Update notice moved to a toolbar icon.** The update banner is gone. A new update icon in the top-right toolbar shows a red dot when a newer version is available, and opens Settings → Updates when clicked.

- **Linux 的 .deb、/usr/local、Flatpak 与 AUR 安装支持一键更新。** .deb 安装包在校验后通过 `pkexec apt-get install` 安装；install-linux.sh 安装到 `/usr/local/bin` 的版本只需一次管理员授权即可替换；Flatpak 包更新后自动重新打开；AUR 的 meatshell-bin 在 AUR 跟上新版本后，于终端标签页中运行 paru、yay 或 makepkg，完成后可直接重启。
- **One-click updates for Linux .deb, /usr/local, Flatpak and AUR installs.** The .deb is verified and installed with `pkexec apt-get install`; an install-linux.sh copy in `/usr/local/bin` is replaced after a single administrator prompt; the Flatpak bundle reopens itself after updating; and the AUR meatshell-bin package, once the AUR has the release, updates by running paru, yay or makepkg in a terminal tab, followed by a Restart button.

- **macOS 支持将 SFTP 文件拖到访达（#504）。** 与 Windows 版相同：拖出的文件由访达决定保存位置，文件夹连同子目录一并复制并保留修改时间，失败时删除不完整的文件，每次拖动在“传输管理”中显示为一行。
- **Drag SFTP files out to Finder on macOS (#504).** As on Windows: Finder picks the destination, folders arrive with their subfolders and modification times, partial files are removed on failure, and each drag shows up as one row in the Transfers manager.

- **检查更新不再受 GitHub API 匿名访问限额影响（#512）。** 版本信息改为读取每个版本附带的 `latest.json`，不再占用同一 IP 共享的 GitHub API 查询次数；只有旧版本没有该文件时才查询 API，达到限额时提示可重试的时间，而不是显示“status code 403”。感谢 @yanmuq。
- **Update checks no longer hit GitHub's anonymous API limit (#512).** Versions are read from the `latest.json` attached to each release, which does not use the GitHub API quota shared by an IP address; the API is only asked for releases without that file, and when it is rate limited the message says when to retry instead of showing "status code 403". Thanks @yanmuq.

- **修复跳板机设置无法保存的问题（#509）。** 新建或编辑会话时选择的跳板机在保存后丢失，连接也不经过跳板机。
- **Fix jump hosts not being saved (#509).** A jump host picked when creating or editing a session was lost on save, and the connection went direct.

- **修复双击会话会连接两次的问题（#511）。** 双击会话列表中的一行会打开两个终端标签页，或两个完全重叠的远程桌面窗口；在单会话的 Windows 上，其中一个连接还会把另一个挤下线。现在双击只连接一次。
- **Fix double-clicking a session connecting twice (#511).** Double-clicking a row in the session list opened two terminal tabs, or two RDP windows stacked exactly on top of each other, and on single-session Windows one connection logged the other off. A double-click now connects once.

- **修复 Windows 上远程桌面连接 Ubuntu 时窗口立即关闭的问题。** 已保存的密码改为像远程桌面“记住我”一样存入 Windows 凭据管理器，不再写入 .rdp 文件。此前在 Ubuntu 的 GNOME 远程桌面登录界面之后，连接会被拒绝并立即关闭，而手动输入同一密码却能成功。
- **Fix RDP windows closing at once when connecting to Ubuntu on Windows.** The saved password is now stored in Windows Credential Manager, as Remote Desktop's own "Remember me" does, instead of in the .rdp file. Previously the connection to Ubuntu's GNOME Remote Desktop was rejected right after its login screen and the window closed, although the same password typed by hand worked.

- **修复 SFTP 面板停靠在左侧或右侧时终端文字被遮挡的问题（#505）。** 终端列数原先按整个终端视图的宽度计算：面板在右侧时文字被面板遮挡，在左侧时文字超出窗口右边缘。现在按终端区域本身的宽度计算。
- **Fix terminal text hidden when the SFTP panel is docked left or right (#505).** Columns were counted from the whole terminal view's width, so with the panel on the right the text ran under it, and on the left it ran off the window edge. Columns now follow the terminal area itself.

## [0.7.9] - 2026-10-19

- **SFTP 文件和文件夹可直接拖到 Windows 资源管理器（#504）。** 在 SFTP 文件列表中按住某一行拖出窗口，即可放到资源管理器或桌面；若该行是多个勾选项之一，则拖出所有勾选项。文件由资源管理器直接从 SFTP 读取并显示其自带的进度与取消界面，不会先下载到临时目录；文件夹会连同子目录一并复制，保留文件大小和修改时间。拷贝期间界面保持流畅。每次拖动在“传输管理”中显示为一行，结束时标记为完成、失败或已取消，也可在其中取消。目前仅支持 Windows。
- **Drag SFTP files and folders straight into Windows Explorer (#504).** Drag a row out of the SFTP file list onto Explorer or the desktop; if the row is one of several checked rows, all checked items go. Explorer reads the files directly over SFTP with its own progress and cancel dialog, nothing is staged in a temp folder first, and folders arrive with their subfolders, file sizes and modification times. The UI stays responsive during the copy. Each drag shows up as one row in the Transfers manager, which ends as done, failed or cancelled and can be cancelled from there. Windows only for now.

- **支持自定义快捷键。** “快捷键”对话框中的所有快捷键（切换标签页、新建窗口、专注模式、全屏、复制、粘贴、查找、命令历史、字体缩放等）均可修改：点击按键，按下新的组合键即可。冲突的组合键和不带修饰键的按键会被拒绝；绑定普通的 Ctrl+字母时会提示该按键将不再发送到终端；可以单独或全部恢复默认，修改会自动保存。Ctrl+C 也作为“中断当前命令（发送 ^C）”列出，可将其改绑到其他组合键，再把 Ctrl+C 留给“复制”。
- **Customisable keyboard shortcuts.** Every shortcut in the Shortcuts dialog (tab switching, new window, zen mode, fullscreen, copy, paste, find, command history, font zoom, …) can be changed: click the key chip and press the new combination. Combinations already in use and keys without a modifier are refused, binding a plain Ctrl+letter warns that the shell will no longer receive it, and each shortcut or all of them can be reset to the defaults; changes are saved automatically. Ctrl+C is also listed as "Interrupt running command (send ^C)", so it can be moved to another combination to free Ctrl+C for Copy.

- **SFTP 路径书签和最近访问目录（#500）。** 路径栏旁新增 ☆ 按钮，可收藏当前目录；旁边的菜单列出该会话的书签和最近打开的 15 个目录，点击即可跳转，也可删除书签或清除最近访问。书签和最近访问按会话保存，同一会话的多个标签页共享；只有目录真正打开成功后才会记入最近访问。
- **SFTP path bookmarks and recent folders (#500).** A ☆ button next to the path bar bookmarks the current folder, and the menu beside it lists the session's bookmarks and its 15 most recently opened folders: click one to jump there, remove a bookmark, or clear the recent list. Both are saved per session and shared by every tab of that session; a folder only counts as recent once it has actually opened.

- **Alt+Enter 切换终端全屏（#495）。** Alt+Enter（macOS 为 ⌥↩）将窗口切换为无边框全屏，并隐藏标题栏、标签栏、工具栏、停靠面板和状态栏，让终端占满屏幕，效果类似 Xshell 的全屏模式。仅在终端标签页中可进入；切换到非终端标签或系统退出全屏时自动退出。
- **Alt+Enter toggles terminal fullscreen (#495).** Alt+Enter (⌥↩ on macOS) switches the window to borderless fullscreen and hides the title bar, tab strips, toolbar, docked panels and status strip so the terminal fills the screen, like Xshell's full-screen view. It only starts from a terminal tab and ends automatically when the active tab is no longer a terminal or the OS leaves fullscreen.

- **支持按会话选择终端类型（#498）。** SSH 和 Telnet 会话的高级设置中新增“终端类型”选项（默认 xterm-256color，可选 xterm、vt100、screen-256color 等）。SSH 在申请 PTY 时发送该类型，Telnet 会按 RFC 1091 响应服务器的 TERMINAL-TYPE 请求，本地终端将其设为 TERM 环境变量。现有会话行为不变。
- **Per-session terminal type (#498).** SSH and Telnet sessions get a "Terminal type" option under Advanced (xterm-256color by default; xterm, vt100, screen-256color, …). SSH sends it in the PTY request, Telnet answers the server's TERMINAL-TYPE request (RFC 1091) with it, and local shells export it as TERM. Existing sessions are unchanged.

- **SFTP 文件列表支持按住 Shift 点击进行范围多选。** 按住 Shift 点击某行或其复选框，会勾选从上一次点击的行到当前行之间的所有条目，并像文件管理器一样替换之前的选择。
- **Shift+click range selection in the SFTP file list.** Shift+clicking a row or its checkbox checks every entry between the last clicked row and this one, replacing the previous selection like a file manager does.

- **macOS 版本额外提供 .dmg 安装包，一键更新优先使用 .dmg（#503）。** 每个版本除 .zip 外还会发布可拖入“应用程序”文件夹的 .dmg。从本版本起，一键更新会优先下载 .dmg，失败时自动改用 .zip；.zip 仍会继续发布，0.7.8 及更早的版本照常更新。安装到“应用程序”文件夹后，一键更新也能直接替换应用。
- **macOS releases add a .dmg, and one-click updates prefer it (#503).** Each release now ships a drag-to-Applications .dmg alongside the .zip. From this version, one-click updates download the .dmg first and fall back to the .zip if anything goes wrong; the .zip keeps being published, so 0.7.8 and earlier update as before. Installing into Applications also lets one-click updates replace the app in place.

- **修复传输结束后 CPU 占用一直居高不下的问题（#499）。** 传输按钮的呼吸灯动画在第一次传输（例如“外部编辑”背后的下载和回传）结束后不会停止，导致窗口持续重绘；使用 GPU 渲染、配置较低的电脑上尤为明显，直到关闭程序才恢复。现在动画只在有传输进行时运行，结束后窗口不再重绘。
- **Fix CPU usage staying high after a transfer (#499).** The Transfers button's pulse animation never stopped after the first transfer (for example the download and re-upload behind "Edit externally"), so the window kept redrawing; this was most noticeable with GPU rendering on modest hardware and lasted until the app was closed. The animation now only runs while a transfer is active, and the window goes back to idle afterwards.

- **Linux .deb 安装包按其他发布文件的格式命名。** 文件名改为 `meatshell-<版本>-linux-<架构>.deb`，包版本即发布版本（0.7.9，而不是 0.7.9-1）。
- **Linux .deb packages are named like the other release files.** They are now `meatshell-<tag>-linux-<arch>.deb`, and the package version is the release version (0.7.9, not 0.7.9-1).

## [0.7.8] - 2026-10-18

- **应用内一键更新（#390、#497）。** 检测到新版本后，“设置”中的更新按钮可直接下载并安装：先下载并校验 SHA-256，再点击“安装并重启”，程序会关闭所有窗口、替换为新版本并自动重新打开。MSI 安装版交由 Windows Installer 升级（感谢 @yanmuq，#497）；Windows 便携版（.zip）、Linux AppImage 与 .tar.gz、macOS .app 会直接替换自身文件，替换失败时自动回滚。便携版的 `config/` 与 `log/` 数据目录不会被改动。通过 .deb、Flatpak 或 AUR 安装的版本会提示使用系统包管理器更新；安装在无写入权限位置（如 Program Files、`/usr/local/bin`）的版本仍打开发布页面。
- **One-click in-app updates (#390, #497).** When an update is available, the update button in Settings downloads it and verifies its SHA-256; "Install and restart" then closes every window, replaces MeatShell with the new version and reopens it. MSI installs are upgraded through Windows Installer (thanks @yanmuq, #497); the Windows portable .zip, Linux AppImage and .tar.gz, and macOS .app replace their own files and roll back if the swap fails. A portable build's `config/` and `log/` folders are never touched. Installs from .deb, Flatpak or AUR are told to update with their package manager, and installs in folders the user cannot write to (Program Files, `/usr/local/bin`, …) still open the release page.

- **文本文件可在主界面的编辑器标签页中打开（#494）。** 设置 → SFTP 新增“在标签页中打开文件”：关闭（默认）时仍使用单独的编辑器窗口；开启后文件以编辑器标签页的形式在窗格中打开，拖动标签即可与终端分屏。重复打开同一文件会切换到已有标签，未保存的修改会在标签上标记，关闭前会确认是否放弃；来源终端关闭后无法再保存。
- **Open text files as editor tabs in the main window (#494).** Settings → SFTP gains "Open files in a tab": off (default) keeps the separate editor window; on opens files as editor tabs in a pane, which can be dragged to split beside a terminal. Opening the same file again switches to its tab, unsaved edits are marked on the tab and closing asks before discarding them; Save is disabled once the originating terminal is closed.

- **新建标签页菜单支持一键启动终端与 AI 智能体（#427）。** 参照 Warp，每个窗格标签栏的“+”旁新增“⌄”菜单，列出本地终端（PowerShell、CMD、WSL 配置等）以及本机已安装的命令行智能体，如 Claude Code、Codex、Gemini CLI、Qwen Code、Copilot CLI、OpenCode、Kimi CLI、Cursor CLI。选择智能体即在该窗格打开本地终端标签页并启动它（Windows 使用 PowerShell，其他平台使用登录 shell）；智能体退出后终端保留，可继续使用。欢迎页作为侧栏时菜单同样可用。快速连接列表中也新增与“system”相同、不可编辑的“agents”分组，列出这些智能体。未被自动识别的智能体可通过菜单中的“自定义…”（设置 → AI 智能体）手动添加：填写名称、启动命令和可选的启动目录。
- **Launch terminals and AI agents from the new-tab menu (#427).** Following Warp, a "⌄" next to each pane's "+" lists the local shells (PowerShell, CMD, WSL profiles, …) and the agent CLIs installed on this machine, such as Claude Code, Codex, Gemini CLI, Qwen Code, Copilot CLI, OpenCode, Kimi CLI and Cursor CLI. Picking an agent opens a local terminal tab in that pane running it (PowerShell on Windows, the login shell elsewhere); the shell stays open after the agent exits. The menu is also available when the welcome page is docked as a sidebar. Quick connect also lists the agents in a read-only built-in "agents" group, like "system". Agents meatshell does not detect can be added by hand from "Customize…" in the menu (Settings → AI agents) with a name, a command and an optional start folder.

- **SFTP 可切换为 root 身份（#438）。** 服务器出于安全考虑禁止 root 远程登录时，普通用户无法读写部分目录。参照 WinSCP 的“SFTP 服务器”设置，SSH 会话的高级选项中新增“SFTP 权限”：默认以登录用户身份工作；选择“root（通过 sudo）”后，SFTP 面板通过 sudo 运行 sftp-server（自动查找常见安装路径），浏览、上传、下载及打包下载均以 root 身份进行；也可填写自定义 SFTP 服务器命令（例如 `sudo -u www-data …/sftp-server`）。支持免密 sudo；sudo 需要密码时使用会话保存的登录密码，通过标准输入传给 `sudo -S`，不会出现在命令行中。sudo 不可用、密码被拒绝或找不到 sftp-server 时会给出明确提示。
- **SFTP can work as root (#438).** When a server refuses root logins, a regular account cannot read or write some folders. Following WinSCP's "SFTP server" setting, SSH sessions get an "SFTP privileges" option under Advanced: the login user (default); "Root, via sudo", which runs sftp-server through sudo (found in the usual install locations) so browsing, uploads, downloads and folder downloads all run as root; or a custom SFTP server command such as `sudo -u www-data …/sftp-server`. Passwordless sudo works as is; when sudo asks for a password, the session's saved login password is sent to `sudo -S` on stdin, never on a command line. A missing sudo, a rejected password or a missing sftp-server each get a clear message.

- **SFTP 面板双击文件时，文本文件直接在内置编辑器中打开（#493）。** 此前双击文件总是下载。现在双击会先按内置编辑器的规则检查文件：UTF-8 文本（不超过 512 KB、10,000 行）直接在编辑器中打开，可编辑并保存回服务器；二进制文件、非 UTF-8 文本或过大的文件仍照常下载（下载目录、同名文件处理等与“下载”菜单一致）。二进制文件通常在读取第一块数据时即可识别，不会先读完整个文件。
- **Double-clicking a text file in the SFTP panel opens it in the built-in editor (#493).** Double-click used to always download. It now checks the file the way the built-in editor does: UTF-8 text (up to 512 KB and 10,000 lines) opens in the editor, ready to edit and save back; binaries, non-UTF-8 text and larger files are downloaded as before (same download folder and conflict handling as the Download menu entry). Binaries are usually recognised from the first chunk, so the whole file is not read first.

- **修复 tmux 及嵌套 shell 中每次显示提示符都报 “__ms7: command not found” 的问题（#496）。** 目录跟踪钩子会把 `__ms7` 加到 `PROMPT_COMMAND` 前面；若服务器已导出 `PROMPT_COMMAND`，会话内启动的 tmux、bash、su 会继承该命令却没有对应函数。现仅在当前 shell 定义了该函数时才调用。
- **Fix "__ms7: command not found" on every prompt in tmux and nested shells (#496).** The directory-tracking hook prepends `__ms7` to `PROMPT_COMMAND`; when the server already exports `PROMPT_COMMAND`, shells started inside the session (tmux, bash, su) inherited the call without the function. The hook now runs only when the function exists in the current shell.

- **肤色修饰与 ZWJ 组合 emoji 显示为单个字形。** 👍🏽、👨‍👩‍👧 等由多个码点组成的 emoji 此前会拆成多个图标显示，现在按字素簇合并绘制。（vim 自身会把 ZWJ 显示为 `<200d>`，这一点不受影响。）
- **Draw skin-tone and ZWJ emoji sequences as one glyph.** Multi-code-point emoji such as 👍🏽 and 👨‍👩‍👧 used to be drawn as several separate images; they are now merged by grapheme cluster. (vim itself still shows ZWJ as `<200d>`.)

- **修复部分 MCP 客户端调用工具时报 “missing or invalid string argument: session_id” 的问题。** 某些 MCP 桥接会把工具参数作为 JSON 字符串而非对象转发，导致除 `list_sessions` 外所有带必填参数的工具都失败。现在会解码此类字符串；其他非对象参数返回明确的参数错误。
- **Fix MCP tools failing with "missing or invalid string argument: session_id" in some clients.** Some MCP bridges send tool arguments as a JSON string instead of an object, so every tool with a required argument except `list_sessions` failed. Such strings are now decoded, and other non-object arguments get a clear invalid-params error.

- **升级 Slint 至 1.18.1。**
- **Upgrade Slint to 1.18.1.**

## [0.7.7] - 2026-10-11

- **Telnet 与串口会话支持按会话设置字符编码（#435）。** 此前编码选项（#338）仅对 SSH 生效，通过 Telnet 或串口连接的 GBK 设备始终按 UTF-8 解码而显示乱码。现在 Telnet 与串口会按会话所选编码解码输出、编码输入，多字节字符跨读取被拆分时也不再显示为替换字符。会话编辑器在 SSH / Telnet（高级选项）和串口（主设置区）中提供编码选择，并新增 GB18030、EUC-JP 及西里尔 / 中欧等编码。
- **Per-session character encoding for Telnet and serial sessions (#435).** The encoding option (#338) only applied to SSH, so GBK equipment reached over Telnet or a serial line always decoded as UTF-8 and showed garbled text. Telnet and serial now decode output and encode input with the session's encoding, and multibyte characters split across reads no longer turn into replacement characters. The session editor offers the encoding picker for SSH / Telnet (Advanced) and serial (main section), with more encodings including GB18030, EUC-JP and Cyrillic / Central European code pages.

- **修复终端字体缺失的符号显示为空白的问题（#461）。** 内置的 Meatshell Mono 不含 ➜、✔、✗ 等符号，而 Slint 不会逐字形回退，导致自定义 PS1 提示符中出现空白。现在终端字体缺失的字符会改用第一个包含该字符的系统字体绘制（Windows 为 Segoe UI Symbol，其他平台使用相应字体）；已覆盖的文本、中日韩字符与 emoji 的渲染和对齐保持不变。
- **Draw symbols missing from the terminal font with a system fallback (#461).** The bundled Meatshell Mono has no glyphs for ➜, ✔, ✗ and similar symbols, and Slint does not fall back per glyph, so custom PS1 prompts showed blank cells. Characters the terminal font lacks are now drawn with the first installed system font that has them (Segoe UI Symbol on Windows, platform equivalents elsewhere); covered text, CJK and emoji keep their existing rendering and alignment.

- **支持显示终端下划线（SGR 4），包括带下划线的空格（#444）。** 下划线现在以覆盖整个单元格宽度的横线绘制，输入框、登录表单等使用下划线空格的界面能像 PuTTY 一样正确显示。
- **Render terminal underline (SGR 4), including underlined spaces (#444).** Underlines are now drawn as a cell-wide rule, so input fields, login forms and other screens built from underlined spaces display like they do in PuTTY.

- **修复断开 / 重连时保留终端历史的若干问题。** 后台标签页或侧栏隐藏时断开连接，历史记录不再被误清除，只有关闭标签页时才清除；在 vim 等备用屏幕中断线后重连，新会话的输出不再叠加到旧画面上。（感谢 @nilxbit，#491）
- **Fix issues with keeping terminal history across disconnects and reconnects.** History is no longer cleared when a session disconnects in a background tab or with the sidebar hidden; it is only cleared when the tab is closed. Reconnecting after a disconnect inside vim or another alternate-screen program no longer draws the new session's output over the old screen. (Thanks @nilxbit, #491)

## [0.7.6] - 2026-10-10

- **修复 macOS 0.7.5 启动即闪退的问题（#486）。** 0.7.5 新增的系统托盘依赖 muda 0.20，而 Slint 的 macOS 菜单栏使用 muda 0.18，两者注册了同名但内存布局不同的 Objective-C 类 `MudaMenuItem`，创建托盘菜单时程序崩溃。macOS 上暂时停用系统托盘，关闭窗口的行为恢复为 0.7.5 之前；Windows 与 Linux 托盘不受影响。
- **Fix the macOS launch crash in 0.7.5 (#486).** The system tray added in 0.7.5 uses muda 0.20 while Slint's macOS menu bar uses muda 0.18; both register an Objective-C class named `MudaMenuItem` with different layouts, so building the tray menu crashed the app. The tray is disabled on macOS for now and closing a window behaves as it did before 0.7.5; the Windows and Linux tray are unchanged.

- **修复带 Touch Bar 的 Mac 上关闭窗口或退出时弹出“意外退出”的问题（#488）。** AccessKit 释放时会恢复窗口视图的原始类，破坏了 AppKit Touch Bar 在该视图上的 KVO 观察，导致 AppKit 抛出未捕获异常。现在 macOS 上不再释放 AccessKit 适配器，旁白（VoiceOver）等辅助功能保持可用。
- **Fix the "quit unexpectedly" crash when closing a window or quitting on Touch Bar Macs (#488).** Releasing AccessKit restored the window view's original class, corrupting the KVO observations AppKit's Touch Bar support keeps on that view, and AppKit threw an uncaught exception. The AccessKit adapter is no longer released on macOS; VoiceOver and other accessibility features keep working.

- **修复在 nano / vim 等全屏程序中调整窗口大小后退出时可能崩溃的问题（#490）。** vt100 0.15 调整尺寸时没有修正备用屏幕保存的光标位置，缩小窗口后退出全屏程序，光标会落在屏幕之外并触发崩溃。终端解析库升级到 vt100 0.16.2 修复此问题，并同步升级 unicode-width 0.2，保持中日韩宽字符的列宽计算与解析库一致（#132）。
- **Fix a possible crash when leaving nano / vim and other full-screen programs after resizing the window (#490).** vt100 0.15 did not clamp the cursor saved by the alternate screen when resizing, so shrinking the window and then leaving a full-screen program put the cursor outside the screen and crashed. The terminal parser is upgraded to vt100 0.16.2, together with unicode-width 0.2 so CJK wide-character column math stays in step with the parser (#132).

- **新增窗口置顶（#450）。** 右上角工具栏新增📌按钮，可让窗口保持在其他应用之上，再次点击取消；置顶状态按窗口区分，不会保存。该窗口的编辑器、进程和系统信息窗口会一同置顶；在 Windows 上，文件选择框和提示框以主窗口为父窗口，置顶时不会被遮挡。
- **Add an always-on-top pin (#450).** A new 📌 button in the top-right toolbar keeps the window above other applications; click again to unpin. The pin is per window and not saved. The window's editor, process and system-information windows follow it, and on Windows file pickers and message boxes are owned by the main window so they are not hidden behind a pinned window.

- **命令历史打开时默认显示最新命令（#447）。** 历史弹窗现在自动滚动到底部最新的命令（紧邻搜索框），修改搜索条件后回到最新结果，↑/↓ 键盘选择时列表会跟随滚动，选中项始终可见。
- **Open the command history at the newest entry (#447).** The history popup now opens scrolled to the newest commands at the bottom, next to the search box, returns there when the search changes, and follows the ↑/↓ keyboard selection so the selected entry stays visible.

- **按会话设置 MCP 访问范围（#432）。** 会话编辑器新增“允许 MCP 访问此会话”选项（默认开启）。关闭后 MCP 无法列出、连接该会话，也无法经由它作为跳板；CLI 不受影响。
- **Per-session MCP access scope (#432).** The session editor gains an "Allow MCP access to this session" option (on by default). When it is off, MCP clients cannot list or connect to the session, or route through it as a jump host; the CLI is unaffected.

- **断开或重新连接 SSH 会话时保留终端历史。** 会话断开后不再清空滚动历史，按回车重新连接时，之前的屏幕内容会并入历史记录，只有关闭标签页时才清除；在查看历史时输入不会再强制跳回底部，除非光标已不在可见区域。（感谢 @nilxbit）
- **Keep terminal history across SSH disconnects and reconnects.** Scrollback is no longer cleared when a session disconnects; reconnecting with Enter moves the previous screen into history, and history is only cleared when the tab is closed. Typing while scrolled back no longer jumps to the bottom unless the cursor is out of view. (Thanks @nilxbit)

- **串口会话可从本机已检测到的串口中选择。** 新建 / 编辑串口会话时，端口输入框旁新增下拉列表，列出本机可用的串口，仍可手动输入。（感谢 @nilxbit）
- **Pick serial ports from those detected on this machine.** When creating or editing a serial session, the port field gains a dropdown of the available local serial ports; typing a port by hand still works. (Thanks @nilxbit)

- **代码维护。** 将超过 7600 行的 `src/app.rs` 拆分为按职责划分的模块，行为不变；清理编译警告中的死代码与无用导入（感谢 @lyj404）。
- **Maintenance.** Split the 7,600-line `src/app.rs` into focused modules with no behaviour change, and removed dead code and unused imports flagged by compiler warnings (thanks @lyj404).

## [0.7.5] - 2026-10-07

新功能 / Features

- 会话日志：可按标签页将终端输出记录为带时间戳的纯文本日志（去除 ANSI 控制序列，不记录按键，不回显提示处输入的密码不会进入日志）。在“设置 → 会话日志”全局开启（默认关闭，可自定义目录），会话可单独选择“跟随全局 / 始终记录 / 从不记录”；开关对已打开的标签页立即生效。(#265)
  Session logging: optionally record each tab's terminal output as timestamped plain-text logs (ANSI stripped, keystrokes never recorded, so passwords typed at no-echo prompts stay out). Enabled globally under Settings → Session log (off by default, custom folder supported), with a per-session Follow global / Always / Never override; toggling applies to already-open tabs immediately. (#265)
- 多级 SSH 跳板：终端、SFTP 与自动化共用同一跳板链路；会话编辑器支持展示、添加、删除和拖拽排序跳板；跳板连接各阶段可取消并带超时。(#470)
  Multi-hop SSH jump hosts, shared by the terminal, SFTP and automation. The session editor can show, add, remove and drag-reorder hops; each jump-connection stage is cancellable and has a timeout. (#470)
- 隧道面板：连接后可新建、停止、重新启动和删除端口转发，可保存到当前会话并选择下次连接时是否自动启用；同时修复隧道生命周期问题。(#474)
  Tunnel panel: create, stop, restart and delete port forwards on a live connection, save them to the session and choose whether they start automatically next time; also fixes the tunnel lifecycle. (#474)
- 系统托盘：关闭主窗口后会话继续运行，可从托盘恢复或新建窗口，选择“退出”才结束程序。(#474)
  System tray: sessions keep running after the main window is closed; restore or open a window from the tray, and choose Quit to exit. (#474)
- 支持通过 CLI / MCP 安全导入会话配置，并支持无界面（headless）构建。(#477)
  Securely import session configs via the CLI / MCP, and support headless (no-GUI) builds. (#477)
- 新增可选的认证 Streamable HTTP MCP 端点 `/mcp`（外部签发的 RS256 OAuth 访问令牌）；客户端断开时取消相关会话任务。(#481)
  Add an opt-in authenticated Streamable HTTP MCP endpoint `/mcp` (externally issued RS256 OAuth access tokens); session work is cancelled when the client disconnects. (#481)
- 会话编辑器可查看已保存的凭据（默认隐藏，需授权）。
  The session editor can reveal saved credentials (hidden by default, requires authorization).

修复 / Fixes

- 终端：滚回历史后保持并恢复键盘焦点，按键继续发送到远端，Vim 中的 Ctrl+V 可正常转发。(#458)
  Terminal: keep and restore keyboard focus after scrolling back, so keys still reach the remote, and forward Ctrl+V correctly in Vim. (#458)
- 终端：Shift+Tab 现在发送 CSI Z（ESC [ Z），远端 TUI 能收到反向 Tab。
  Terminal: Shift+Tab now sends CSI Z (ESC [ Z) so remote TUIs receive back-tab.
- 历史：含换行的历史记录以单行预览显示，不再与相邻条目重叠。(#419)
  History: multi-line entries render as a one-line preview instead of overlapping neighbouring rows. (#419)
- SFTP：修改权限后文件不再变成 0 B，时间戳也不再被重置。(#468)
  SFTP: changing permissions no longer truncates the file to 0 B or resets its timestamps. (#468)
- SFTP：Shell 兼容模式（自动登录脚本）下不再隐藏 SFTP 面板。(#467)
  SFTP: the panel is no longer hidden in shell compatibility mode (auto-login scripts). (#467)
- SFTP：属主 / 属组优先显示账号名，不再闪现 UID / GID 数字。(#460)
  SFTP: Owner / Group show account names and no longer flash numeric UID / GID. (#460)
- SFTP：面板变窄时优先保证文件名列，其余列按优先级依次隐藏；右键列菜单反映用户实际的开关设置。(#459)
  SFTP: on narrow panels the Name column is kept and other columns hide by priority; the column context menu reflects the user's own toggles. (#459)
- 配置：固定配置目录，防止过期快照覆盖连接配置。
  Config: pin the config directory and stop stale snapshots from overwriting connections.
- 会话编辑器：保存会话不再依赖连接测试结果；支持键盘快捷键取消；恢复已授权凭据的遮罩回显；修复备注长文本拖选越界和横向滚动。
  Session editor: saving no longer depends on the connection test result; keyboard shortcut to cancel; restore masked echo for authorized credentials; fix drag-select overflow and horizontal scrolling in long notes.
- 界面：统一各弹窗的取消快捷键与焦点管理。
  UI: unify cancel shortcuts and focus handling across dialogs.

其他 / Other

- 设置：“欢迎页设为侧栏”选项移至“侧栏”页面，行为不变。
  Settings: the "Show the welcome page as a sidebar" option moved to the Sidebars page; behaviour unchanged.
- 发布：tag 名含 `-remote.` 的构建标记为预发布；AUR 只发布上游正式版本。
  Release: builds from tags containing `-remote.` are marked as prereleases; AUR publishing is limited to upstream stable releases.
- 文档与测试：补充 MCP 无界面 / TLS 部署说明和回归测试；README 新增友情链接（XenTerm）。
  Docs & tests: MCP headless / TLS deployment guidance and regression tests; README gains a Friendly Links section (XenTerm).

## 0.7.4-remote.1 (fork prerelease)

- Add opt-in authenticated Streamable HTTP MCP `/mcp`, using the official Rust
  MCP SDK and externally issued RS256 OAuth access tokens
- Require exact issuer/resource audience, expiry/not-before, scope, explicit
  subject allowlist, private profile selection, and public-only pinned JWKS
- Add principal-bound sessions, request/stream limits, discovery metadata,
  strict origins/hosts, and cancellation of target/jump SSH and SFTP workers
- Keep default desktop GUI, CLI, stdio MCP, host-key checks and all local tool gates
- Include the existing fork history: multi-hop SSH, safe profile/config storage,
  CLI/MCP imports/headless mode, session editor fixes and bounded connection stages
- Add synthetic loopback tests and external IdP/HTTPS deployment documentation

## [0.7.4] - 2026-09-21

- **修复会话断开（`exit` 或网络中断）后终端内容被清空的问题（#451）。** 断开连接时，释放缓存曾会新建一个空白的 vt100 解析器，导致"连接已断开，按 Enter 重新连接"提示打印在一块空屏幕上，而不是追加在断开前的原有内容后面。现在断开时只释放体积较大且无上限的原始重放缓冲区与历史滚动记录，当前可见屏幕内容保持不变；重新连接和手动"清空缓存"两个场景仍会像之前一样得到全新空白屏幕。
- **Fix terminal content being wiped after a session disconnects (`exit` or network loss) (#451).** On disconnect, releasing the buffer used to create a brand-new, blank vt100 parser, so the "Disconnected — press Enter to reconnect" hint printed onto an empty screen instead of appending to whatever was on screen before the drop. Disconnect now only releases the large, unbounded raw replay buffer and scrollback history; the currently visible screen is left untouched. Reconnecting and the manual "Clear cache" action still get a fresh blank screen as before.

- **修复 SFTP 面板拖拽上传文件/文件夹在 Windows 以外平台完全无效的问题（#356）。** 此前非 Windows 平台的拖放处理函数是空实现，拖入的文件不会上传，也没有任何提示。现在 macOS 与 Linux（X11、Wayland）会使用拖放悬停期间系统正常投递的指针位置来判断文件放在了哪个终端面板上，并复用与 Windows 相同的上传逻辑（含上传进度提示与会话同步镜像）。
- **Fix SFTP drag-and-drop upload being a complete no-op on every platform except Windows (#356).** The non-Windows drop handler was an empty stub, so dropped files silently did nothing. macOS and Linux (X11, Wayland) now use the pointer position the OS normally delivers during drag-hover to determine which terminal panel the file was dropped on, and share the same upload path as Windows (including the upload-progress indicator and session-sync mirroring).

- **修复拖拽选择文本时蓝色选区溢出编辑器边界的问题（#440）。** 内置编辑器渲染补丁中，选区背景色块曾在裁剪区域生效之前绘制，因此在拖拽选择并触发自动滚动时，选区高亮可能画到编辑器自身边界之外。现在选区背景与文字、光标一样，统一在裁剪之后绘制。
- **Fix the blue selection highlight painting past the editor's boundary while drag-selecting (#440).** In the native editor rendering patch, the selection background was filled before this input's own clip was applied, so during a drag-select that triggers auto-scroll the highlight could paint outside the editor's visible area. The selection background is now drawn inside the same clip as the glyphs and cursor.

- **修复窗口收窄时终端换行错位、全屏交互程序（如 menuconfig）显示错乱，以及 SFTP 面板工具栏按钮被裁剪的问题（#433）。** 终端列数计算预留一列安全边距，避免因取整误差把最后几列内容推出可视区域——这既修复了长行不能自动换行的问题，也修复了全屏字符界面程序（如 menuconfig）出现的乱码、错位和偶发卡顿。同时修正了显示目录树时 SFTP 面板判断"是否需要紧凑工具栏"的宽度阈值，使其正确扣除目录树占用的空间，工具栏按钮不再在收窄面板或拖动目录树分隔条时被裁剪或消失。
- **Fix terminal line-wrap misalignment on narrow windows, display corruption in full-screen interactive programs (e.g. menuconfig), and clipped SFTP toolbar buttons (#433).** The terminal column count now reserves a one-column safety margin so rounding error can no longer push the last cell(s) past the visible grid — this fixes both long lines failing to wrap and full-screen TUI programs like menuconfig rendering garbled or occasionally freezing. Also corrected the SFTP panel's narrow-toolbar width threshold to account for the directory tree's width, so toolbar buttons no longer get clipped or disappear when the panel is narrow or the tree divider is dragged.

- **内置编辑器支持实时基础语法染色并优化大文本显示。** 按扩展名识别 Rust、Python、Shell、JSON、YAML、TOML、JavaScript/TypeScript 和 C/C++，区分关键字、字符串、注释、数字和配置键，并适配深浅主题。行号复用原生排版，仅绘制可见行号；滚动和光标闪烁复用排版缓存。超过 10,000 行的文本停止读取并提示文本过大，保留现有字节大小限制。
- **Add live lexical highlighting and improve large-text display in the built-in editor.** Detect Rust, Python, Shell, JSON, YAML, TOML, JavaScript/TypeScript, and C/C++ by extension, with theme-aware colors for keywords, strings, comments, numbers, and configuration keys. Draw only visible gutter numbers using native text layout, and reuse layouts when scrolling or blinking the cursor. Stop reading files over 10,000 lines with a text-too-large message, retaining the existing byte limit.
- **修复停靠面板与面板间分隔条无法拖动缩放。** 停靠面板的几何现在逐行就地更新，不再在每次缩放时整体重建面板列表——此前拖拽中的手柄会在第一个事件后失去指针抓取（表现为光标变成双向箭头、但面板拖不动），分隔条也会因条目重编号而错位；只有面板数量变化（停靠 / 折叠 / 禅模式）才重建。同时把左侧、上侧的面板内侧手柄完全收进面板内，避免被面板裁剪掉一半只剩 2px 命中区。
- **Fix docked-panel and divider resizing.** Panel geometry now updates in place instead of rebuilding the whole panel list on every size change: the handle being dragged used to lose its pointer grab after the first event (the cursor changed shape but the panel would not follow), and the renumbered items also stranded divider drags. Only a changed panel count (dock / collapse / zen) rebuilds the list. The left and top in-edge handles also sit fully inside their panel now, so the panel's clipping cannot cut their grab area down to 2px.


- **新增 RDP 远程桌面会话类型（参考 FinalShell）。** 新建 / 编辑会话时可在 SSH、串口、Telnet 之外选择 RDP，填写主机、端口（默认 3389）、用户名、密码、可选域，以及分辨率——全屏（使用本机屏幕分辨率）、常见分辨率（1280×720、1366×768、1440×900、1600×900、1920×1080、2560×1440、3840×2160）或自定义宽高，窗口模式下窗口缩放时画面自动等比缩放；meatshell 只保存这些账号信息，连接时调用系统自带远程桌面客户端——Windows 用 `mstsc`（生成的临时 `.rdp` 文件把密码按 DPAPI 当前用户加密写入，因此不会弹凭据框），Linux / macOS 用 FreeRDP 的 `xfreerdp`（凭据经 stdin 传入，不出现在进程列表里）。会话在系统客户端自己的窗口中打开，不占用标签页。
- **Add an RDP remote-desktop session type (modeled on FinalShell).** When creating or editing a session you can now pick RDP alongside SSH, serial, and Telnet, filling in host, port (3389 by default), user, password, an optional domain, and the resolution — full screen (using the local screen resolution), a common size (1280×720, 1366×768, 1440×900, 1600×900, 1920×1080, 2560×1440, 3840×2160), or a custom width/height, with the picture scaling along when a windowed session is resized. MeatShell only stores those account details: connecting launches the system remote desktop client — `mstsc` on Windows (a temporary `.rdp` file carries the password DPAPI-encrypted for the current user, so no credential prompt appears), FreeRDP's `xfreerdp` on Linux / macOS (credentials go through stdin and never show up in the process list). The session opens in the client's own window instead of a tab.

- **Flatpak 版内置 FreeRDP，RDP 会话开箱可用。** 沙箱内既没有 FreeRDP 也访问不到宿主机安装的客户端，因此 Flatpak 清单把 FreeRDP 3 作为模块编译进 `/app`（与 GNOME Connections 同做法），并放开 X11 显示（`xfreerdp3` 是 X11 客户端，Wayland 会话下走 XWayland）与 PulseAudio 音频重定向。
- **Bundle FreeRDP in the Flatpak so RDP works out of the box.** A sandbox has neither FreeRDP nor access to a client installed on the host, so the Flatpak manifest now builds FreeRDP 3 into `/app` as a module (the approach GNOME Connections takes) and grants an X11 display (`xfreerdp3` is an X11 client, so Wayland sessions go through XWayland) plus PulseAudio for audio redirection.

## [0.7.3] - 2026-09-07

- **停止 Android Beta 支持。** 移除 Android 客户端源码、APK 构建和发布任务，发布流程仅保留桌面平台。
- **Discontinue Android Beta support.** Remove the Android client source, APK builds, and release tasks; releases now target desktop platforms only.

- **修复内置文本查看器和编辑器的行号错位。** 行号按正文自动折行后的显示高度排列，保留空行与末尾换行，并随编辑、替换和窗口宽度变化同步更新；查找与替换输入框的文字和光标统一垂直居中。
- **Fix line-number alignment in the built-in text viewer and editor.** Align the gutter with wrapped text, preserve blank and trailing lines, and update it after edits, replacements, and width changes. Vertically center text and cursors in the find and replace fields.

- **修复串口会话误显示 SSH 端口（#406）。** 左侧和完整会话列表现在显示串口设备名、波特率及通信参数（如 `115200 baud · 8N1`），不再显示无关的 `:22`。
- **Fix serial sessions showing an SSH port (#406).** The sidebar and full session list now show the serial device, baud rate, and framing (such as `115200 baud · 8N1`) instead of an unrelated `:22`.

- **修复会话输入框提示文字重叠（#415）。** 提示文字置于输入控件下层，获得焦点时隐藏，避免与输入法尚未提交的组合文字重叠；覆盖普通输入框、分组框和端口转发字段。
- **Fix overlapping placeholders in session fields (#415).** Placeholders render beneath input controls and hide on focus to avoid overlapping uncommitted IME composition text, covering labeled inputs, the group field, and port-forward fields.

- **修复命令输入框全选与多行滚动（#416，输入框部分）。** `Ctrl+A` / `Cmd+A` 现在全选文本，支持滚动查看多行内容，并在选择时跟随光标。该更新不包含 `top` 无法通过 `Ctrl+C` 退出问题的修复。
- **Fix command-input select-all and multiline scrolling (input-field portion of #416).** `Ctrl+A` / `Cmd+A` now selects all text. Multiline content can scroll, and selection keeps the cursor visible. This update does not resolve the reported inability to exit `top` with `Ctrl+C`.

- **保留 Intel Mac 安装包。** 正式发布同时提供 Intel (`macos-x86_64`) 和 Apple Silicon (`macos-aarch64`) 安装包。
- **Keep Intel Mac packages.** Releases provide packages for both Intel (`macos-x86_64`) and Apple Silicon (`macos-aarch64`).

## [0.7.2] - 2026-09-04

- **修复旧版 macOS 启动闪退。** 在 macOS 上禁用 Slint/winit 的 AppKit DisplayLink 帧节流，回退到计时器帧节流，避免旧系统收到不存在的 `displayLinkWithTarget:selector:` 消息。
- **Fix startup crashes on older macOS.** Disable Slint/winit's AppKit DisplayLink frame throttling on macOS and use timer throttling instead, avoiding calls to the unavailable `displayLinkWithTarget:selector:` method on older systems.

- **支持终端鼠标追踪与 VT100 线框字符（#399、#400）。** 鼠标事件现在可转发给启用追踪的 TUI 程序，并正确解析 DEC Special Graphics 字符集；会话设置可按需关闭线框转换。
- **Support terminal mouse tracking and VT100 line drawing (#399, #400).** Mouse events are now forwarded to TUI applications that enable tracking, and the DEC Special Graphics character set is rendered correctly, with an option to disable line-drawing conversion per session.

- **修复多项 SFTP 文件操作问题（#401、#402、#403）。** 上传完成后会正确清空选择计数，调整工具栏拖拽手柄与路径输入框布局，并在批量归档、复制路径时安全处理符号链接，避免空文件、卡死或越界访问。
- **Fix several SFTP file-operation issues (#401, #402, #403).** Clear the selection count after uploads, improve the transfer toolbar and path-field layout, and handle symbolic links safely during batch archives and path copying to prevent empty files, hangs, and traversal outside the selected tree.

- **修复 Wayland 启动后出现多个任务栏窗口（#404）。** 调整 Linux 窗口初始化与资源信息展示，避免应用启动时创建多余的可见窗口。
- **Fix duplicate taskbar windows after startup on Wayland (#404).** Adjust Linux window initialization and resource presentation so startup no longer creates extra visible windows.

- **支持在多个标签栏之间拖动标签页（#408）。** 标签页现在可以跨分屏和多标签容器拖动，并在目标位置正确重排，方便整理复杂的终端工作区。
- **Support dragging tabs across tab bars (#408).** Tabs can now be moved between split panes and multi-tab containers and reordered at the destination, making complex terminal workspaces easier to organize.

- **修复右键重命名标签页时闪退（#411）。** 调整窗口菜单事件处理，避免从标签页上下文菜单执行重命名时发生重入崩溃。
- **Fix crashes when renaming tabs from the context menu (#411).** Adjust window-menu event handling to prevent re-entrant crashes when renaming a tab from its context menu.

- **优化终端内存管理与跨平台分配器（#410）。** 终端关闭后会及时释放缓存及关联状态，并按平台选择合适的全局内存分配器，降低长时间、多会话使用时的内存占用。
- **Improve terminal memory management and cross-platform allocation (#410).** Release terminal buffers and associated state promptly after tabs close, and select an appropriate global allocator per platform to reduce memory use during long-running, multi-session workloads.

- **修复通过 JumpServer/Koko 连接后 Shell 自动断开（#359）。** SSH 兼容模式现在只建立单一 PTY 连接，不再自动启动独立 SFTP 旁路；界面同步隐藏不可用的 SFTP 状态，避免堡垒机关闭被代理的 Shell。
- **Fix shells disconnecting through JumpServer/Koko (#359).** SSH compatibility mode now keeps a single PTY connection instead of automatically starting a separate SFTP side channel, and the UI reflects that SFTP is unavailable so bastions do not close the proxied shell.

## [0.7.1] - 2026-08-29

- **完善终端内 ZMODEM `rz` 上传（#308）。** 采用贡献者实现，补充完整关闭握手、远端跳过与握手失败反馈，并限制数据块大小以提升与 `lrzsz` 的兼容性；`sz` 下载保持不变。
- **Improve in-terminal ZMODEM `rz` uploads (#308).** Adopt the contributor implementation with a complete close handshake, remote-skip and handshake-failure feedback, plus capped data blocks for better `lrzsz` compatibility. Existing `sz` downloads remain unchanged.

- **优化文件传输工具栏与拖拽上传（#397）。** 改善传输列表工具栏、拖拽上传交互、缩放手柄和传输状态呼吸灯显示。
- **Polish the file-transfer toolbar and drag-and-drop uploads (#397).** Improve the transfer-list toolbar, drag-and-drop upload interaction, resize handle, and transfer-state breathing indicator.

## [0.7.0] - 2026-08-27

- **终端内 ZMODEM 支持 `rz` 上传（#308）。** 远端执行 `rz` 后会自动打开本地多文件选择器，通过当前 SSH PTY 上传所选文件，并在传输列表显示进度；取消选择、协议错误或远端取消时会发送标准取消序列，避免会话卡住。握手检测现在会区分 `sz` 的 `ZRQINIT` 与 `rz` 的 `ZRINIT`，已有 `sz` 下载保持不变。
- **Support in-terminal ZMODEM uploads with `rz` (#308).** Running `rz` remotely now opens a local multi-file picker, uploads the selected files over the current SSH PTY, and reports progress in the transfer list. Cancelling the picker, protocol failures, and remote aborts send the standard cancel sequence so the shell does not hang. Handshake detection now distinguishes `sz`'s `ZRQINIT` from `rz`'s `ZRINIT`, while existing `sz` downloads remain unchanged.

- **新增 Android Beta 安装包。** 发布流水线现在构建 ARM64 APK，以 `-beta.apk` 后缀作为工作流产物并自动附加到 GitHub Release。首个实验版提供密码认证、交互式 SSH Shell 和每次连接前的服务器 SHA-256 密钥指纹确认；桌面版的构建与功能保持不变。
- **Add an Android Beta package.** The release workflow now builds an ARM64 APK, stores it as a `-beta.apk` workflow artifact, and attaches it to tagged GitHub Releases. This first experimental build provides password authentication, an interactive SSH shell, and per-connection SHA-256 server-key confirmation; desktop builds and features remain unchanged.

- **修复 SSH 私钥选择器与多行粘贴键盘操作（#392、#393）。** 私钥选择器在所有平台均可显示 `id_rsa`、`id_ed25519` 等无扩展名文件；多行粘贴安全确认框可使用 Enter 确认，且不会将该快捷键扩展到删除或主机密钥等高风险弹窗。
- **Fix SSH key selection and multiline-paste keyboard handling (#392, #393).** The private-key picker now shows extensionless files such as `id_rsa` and `id_ed25519` on every platform. Multiline-paste confirmation accepts Enter without enabling keyboard confirmation for destructive delete or host-key prompts.

## [0.6.16] - 2026-08-24

- **新增 Debian 与 Flatpak 安装包。** 发布流水线现在为 Linux x86_64 和 ARM64 生成 `.deb`，并为 x86_64 生成可直接安装的 Flatpak bundle；这些安装包会作为工作流产物保存，并在标签发版时自动附加到 GitHub Release。现有 tar.gz 与 AppImage 保持不变。
- **Add Debian and Flatpak packages.** The release workflow now builds `.deb` packages for Linux x86_64 and ARM64 and an installable Flatpak bundle for x86_64. They are retained as workflow artifacts and automatically attached to tagged GitHub Releases, alongside the existing tar.gz and AppImage assets.

- **修复 Linux 安装包流水线并改善 Windows 占用升级。** DEB 构建现在为 `dpkg-shlibdeps` 提供所需的软件包元数据，避免 amd64 与 ARM64 任务以代码 25 退出；Flatpak 改由独立 job 在 Flathub 官方 25.08 容器中打包，不再依赖 Ubuntu 22.04 的旧工具链。Windows MSI 升级检测到 MeatShell 或无窗口 MCP 服务仍在运行时会提示用户关闭，必要时经用户确认后结束旧进程，避免 `meatshell.exe` 被占用而无法替换。
- **Fix Linux package CI and Windows in-use upgrades.** DEB builds now provide the package metadata required by `dpkg-shlibdeps`, preventing exit code 25 on amd64 and ARM64. Flatpak packaging now runs as a separate job in Flathub's official 25.08 container instead of relying on Ubuntu 22.04's older toolchain. During a Windows MSI upgrade, a running MeatShell or windowless MCP server now produces a close/retry prompt and can be terminated after explicit user confirmation so the installer can replace `meatshell.exe`.

## [0.6.15] - 2026-08-24

- **修复 Fedora 等非 Debian Linux 桌面按下 Ctrl 即触发终端快捷键的问题（#369）。** Linux 下 Slint/winit 可能把裸 Control 按键上报为 `U+0011` 或 `U+0016`；过滤范围现已从 Debian 系扩展到所有 Linux 发行版，避免 nano 在只按 Ctrl 时误触发搜索或其他操作。真正的 Ctrl+Q、Ctrl+V、Ctrl+X 等组合键仍由最终字母事件生成；Windows 与 macOS 保持各自独立的输入适配。
- **Fix bare Ctrl triggering terminal shortcuts on Fedora and other non-Debian Linux desktops (#369).** Slint/winit may report a physical Control press as `U+0011` or `U+0016` on Linux. Filtering now applies to every Linux distribution instead of only the Debian family, preventing nano and other terminal programs from reacting when Ctrl alone is pressed. Genuine Ctrl+Q, Ctrl+V, Ctrl+X, and similar chords still come from the final letter event, while Windows and macOS retain their separate input handling.

- **新增 MCP 与 CLI 自动化入口。** `meatshell mcp serve` 通过本机 stdio 提供会话查询、SSH 命令执行、SFTP 目录浏览、有界文本读取以及文件上传/下载，并在“设置 → 界面 → MCP”中独立控制服务、保存凭据、任意命令及文件传输权限；密码、私钥和代理凭据不会出现在协议响应中。`meatshell cli` 复用同一核心能力，提供人类可读输出及 `--json`。
- **Add MCP and CLI automation entry points.** `meatshell mcp serve` exposes session discovery, SSH command execution, SFTP directory listing, bounded text reads, and file uploads/downloads over local stdio, with separate service, saved-credential, arbitrary-command, and file-transfer controls under Settings → Interface → MCP. Passwords, private keys, and proxy credentials never appear in protocol responses. `meatshell cli` reuses the same core and supports both human-readable output and `--json`.

## [0.6.12] - 2026-08-16

- **降低键盘输入后的字符回显延迟。** 检测到真实按键发送后，对应会话会在短暂交互窗口内把终端刷新间隔从约 33 ms 降至约 8 ms，使本地 CMD、PowerShell、WSL 和低延迟 SSH 会话的逐字输入更跟手；停止输入后自动恢复原有日志流限速，滚屏阅读仍使用低频刷新。
- **Reduce character-echo latency after keyboard input.** After a real key is sent, the corresponding session temporarily lowers its terminal refresh interval from roughly 33 ms to 8 ms, making typing in local CMD, PowerShell, WSL, and low-latency SSH sessions feel more immediate. It automatically returns to the existing firehose throttle when typing stops, while scrolled-back views retain their lower refresh rate.

- **自动格式化并分类着色 JSON 输出（#350）。** 终端现在只对占据完整一行、能够正确解析的 JSON 对象或数组进行缩进展开，并分别着色键、字符串、数字、布尔值和 `null`；已有 ANSI SGR 颜色会先安全归一化，提示符、半截 JSON、标量以及包含光标控制的输出保持原样。可在“设置 → 输出高亮”中关闭。
- **Automatically format and syntax-colour JSON output (#350).** The terminal now pretty-prints only complete, whole-line JSON objects or arrays and assigns distinct colours to keys, strings, numbers, booleans, and `null`. Existing ANSI SGR colours are safely normalized first, while prompts, partial JSON, scalars, and cursor-controlled output remain untouched. The behavior can be disabled under Settings → Output Highlighting.

- **支持双击标签复制连接（#340）。** 双击任意终端会话标签会创建一条独立的新连接，与右键“复制连接”一致；欢迎页标签不会被复制，现有单击选择和拖动排序/分屏行为保持不变。
- **Support duplicating connections by double-clicking tabs (#340).** Double-clicking any terminal session tab now opens an independent duplicate connection, matching the context-menu action. The Welcome tab is excluded, and existing single-click selection plus drag reorder/split behavior remain unchanged.

- **在隐藏运行状态时暂停采样（#340）。** 收起运行状态面板或开启专注模式后，本地 `sysinfo` 采样和 SSH 远端资源/进程监控会暂停，重新展开时自动恢复，避免隐藏面板继续消耗本机与服务器资源。
- **Pause hidden status sampling (#340).** Collapsing the status panel or enabling Zen mode pauses local `sysinfo` sampling plus remote SSH resource/process monitoring, and expanding it resumes monitoring automatically so hidden UI no longer consumes local or server resources.

- **命令栏新增历史命令自动提示（#349）。** 输入命令时会自动筛选并向上展示曾执行过的匹配命令，可用方向键选择、Tab 补全、Esc 关闭；原有的历史按钮、`Ctrl+R` 搜索、复制、删除和直接运行功能保持不变，且无需修改远端 Shell 配置。
- **Add command-history autocomplete to the command bar (#349).** Typing now filters previously executed commands into an upward suggestion list with arrow-key selection, Tab completion, and Esc dismissal. Existing history-button and `Ctrl+R` search, copy, delete, and run actions remain available, with no remote shell configuration required.

- **快捷命令支持手动排序（#310）。** 管理列表中的每条命令新增上移/下移按钮，可在当前分组内调整并持久化顺序；不同分组不会被意外交叉，现有 GUI 编辑、分组和滚动管理方式保持不变。
- **Support manual quick-command ordering (#310).** Each command in the management list now has move-up and move-down controls that persist its order within the current group. Commands never cross group boundaries accidentally, and the existing GUI editing, grouping, and scrollable management remain intact.

- **完善快捷命令 GUI 管理（#310）。** 管理窗口现在可通过右下角拖动放大，并默认提供更宽、更高的工作区；命令编辑框支持多行内容，长列表仍可滚动，配合组内上移/下移即可在不编辑配置文件的情况下完成批量整理。
- **Complete the quick-command GUI manager (#310).** The manager can now be enlarged from its bottom-right resize grip and opens with a wider, taller workspace. Its command editor accepts multiline content, long lists remain scrollable, and in-group move controls allow bulk organization without editing configuration files.

- **修复右键内置 WSL/PowerShell/CMD 时显示空白菜单（#336）。** 内置会话没有编辑、移动或删除操作，因此不再打开所有项目均被隐藏的右键弹窗；普通保存会话的上下文菜单保持不变。
- **Fix the blank context menu on built-in WSL/PowerShell/CMD rows (#336).** Built-in sessions have no edit, move, or delete actions, so they no longer open a popup whose items are all hidden. Context menus for regular saved sessions are unchanged.

- **支持配置多个 WSL 启动项和默认目录（#336）。** Windows 设置新增 WSL 页面，可添加多个命名启动项、指定发行版，并通过目录选择器或直接粘贴路径设置启动目录；目录留空时统一回退到 `~`，因此默认进入所选 Linux 用户的主目录。旧配置继续显示原有的默认 WSL 入口。
- **Support multiple WSL entries and startup directories (#336).** Settings on Windows now include a WSL page for adding named launch entries, selecting a distribution, and choosing or pasting a startup directory. Blank directories consistently fall back to `~`, opening the selected Linux user's home, while existing configurations retain the original default WSL entry.

- **彻底修复切换“欢迎页设为侧栏”时闪退（#323）。** 设置开关不再在自身回调栈内修改双向绑定并同步销毁 Welcome/设置组件树；属性应用、配置保存和分屏刷新现在整体延迟到下一次界面事件循环，覆盖 0.6.11 中仍可复现的 Windows 闪退及错误配置导致的后续启动问题。
- **Fully fix crashes when toggling “Welcome page as sidebar” (#323).** The settings switch no longer changes its two-way binding and synchronously destroys the Welcome/settings component tree from inside its own callback. Property application, persistence, and pane refresh are now deferred together to the next UI turn, covering the Windows crash still reproducible in 0.6.11 and the resulting bad-startup state.

- **优化侧栏快速连接的服务器信息显示（#339）。** 窄侧栏中的会话行改为两行紧凑布局，首行显示名称，次行始终显示 `用户@主机:端口`，避免固定宽度列把 IP 地址裁出可视区域；完整欢迎页继续保留原来的分栏布局。
- **Improve server details in the Quick Connect sidebar (#339).** Session rows in the narrow sidebar now use a compact two-line layout with the name first and `user@host:port` always visible beneath it, preventing fixed-width columns from clipping the IP address. The full Welcome page retains its existing column layout.

- **SSH config 导入支持 `Include`（#341）。** 导入 `~/.ssh/config` 时会在指令原位置递归读取包含文件，支持 `~`、相对 `~/.ssh` 的路径和 glob，并通过循环检测与深度上限避免恶意或误配置的递归引用。
- **Support `Include` while importing SSH config (#341).** Importing `~/.ssh/config` now recursively expands included files at the directive position, supports `~`, paths relative to `~/.ssh`, and globs, and guards against cyclic or excessively deep include chains.

- **防止不同服务器的同名文件在外部编辑时互相覆盖（#318）。** 外部打开/编辑使用按连接隔离的临时目录，并在本地文件名中加入服务器地址；编辑监视器会把修改上传到原始远端完整路径，而不再从带前缀的临时文件名推导目标，因此同时编辑多台服务器上的 `nginx.conf` 不会共用文档或传错服务器。
- **Prevent same-named files from different servers colliding during external editing (#318).** External open/edit now uses a connection-isolated temporary directory and includes the server address in the local filename. The edit watcher uploads changes to the exact original remote path instead of deriving a target from the prefixed temp name, so concurrent `nginx.conf` edits across servers cannot share a document or upload to the wrong server.

- **修复 Windows 右键打开终端查找时闪退（#343）。** 从右键菜单创建查找栏时，输入框现在会等弹窗点击事件和首轮布局完成后再获取焦点，避免 Windows 的 IME/无障碍焦点处理重入 Slint 运行时；`Ctrl+F` 与右键“查找”仍会自动聚焦搜索框。
- **Fix the Windows crash when opening terminal Find from the context menu (#343).** When the find bar is created from the right-click menu, its input now waits for popup event dispatch and the first layout pass to finish before taking focus, avoiding re-entry into Slint through Windows IME/accessibility focus handling. Both `Ctrl+F` and right-click → Find still focus the search field automatically.

- **SSH 终端支持多字符集（#338）。** 会话高级设置新增字符集选择，可使用 UTF-8、GBK（兼容 GB2312）、Big5、Shift_JIS、EUC-KR 和 Windows-1252；远端输出与键盘输入/粘贴会在 SSH PTY 边界双向转码，并通过有状态解码正确处理跨网络包拆分的多字节字符。旧会话继续默认使用 UTF-8。
- **Support multiple character encodings in SSH terminals (#338).** Session advanced settings now offer UTF-8, GBK (including GB2312), Big5, Shift_JIS, EUC-KR, and Windows-1252. Remote output and keyboard/paste input are transcoded bidirectionally at the SSH PTY boundary, with stateful decoding for multibyte characters split across network packets. Existing sessions continue to default to UTF-8.

- **修复通过命令栏启动 `top`、`iftop` 等程序后 `q` 难以退出（#345）。** 命令框、快捷命令和历史记录的所有“立即执行”入口现在会在发送命令后把键盘焦点安全地交还终端，因此后续 `q`、方向键及其他交互按键会直接到达远端 TUI；仅填充但不执行命令时仍保留输入框焦点。
- **Fix `q` not exiting `top`, `iftop`, and similar programs launched from the command bar (#345).** Every immediate-execution path—command input, quick commands, and history—now safely returns keyboard focus to the terminal after sending, so `q`, arrows, and other interactive keys reach the remote TUI. Filling a command without executing it still keeps focus in the input field.

- **支持在设置中关闭多行粘贴确认（#346）。** 多行粘贴安全提示默认开启；用户可在“设置 → 界面 → 确认多行粘贴”中持久化关闭或重新开启。超过 100 KiB 的超大粘贴始终强制确认。
- **Allow disabling multiline-paste confirmation in Settings (#346).** The safety prompt remains enabled by default and can be persistently disabled or re-enabled under Settings → Interface → Confirm multiline paste. Pastes over 100 KiB always require review.

- **修复 macOS 使用 `Ctrl+Space` 切换输入法时误删字符（#348）。** 部分 macOS 输入法会把裸 Control 错误上报为 `U+0008`；该标记现在仅在 macOS 输入边界被过滤，不再作为 Backspace 发送到终端。Windows、Linux 及真正由最终字母事件生成的 Ctrl+H 不受影响。
- **Fix character deletion when switching macOS input methods with `Ctrl+Space` (#348).** Some macOS input methods report bare Control as `U+0008`; that marker is now filtered only at the macOS input boundary instead of being sent as Backspace. Windows, Linux, and genuine Ctrl+H generated from the final letter event remain unchanged.

- **彻底阻止 zsh 泄漏 shell integration 初始化命令（#344）。** 不再依赖回显文本形态、软换行或 16 KiB 容量上限来判断初始化结束；注入命令现在输出专用的不可见完成标记，客户端在收到标记前持续隐藏并滚动丢弃内部回显。zsh/ZLE 即使反复重绘长命令也不会再把 `test -z "$FISH_VERSION" ...` 放到终端首屏，同时缓冲内存保持有界。
- **Reliably prevent zsh shell-integration setup leaks (#344).** Setup completion no longer depends on echoed text shape, soft wrapping, or a 16 KiB threshold. The injected command now emits a private invisible completion marker, while the client hides and rolls over internal echo until that marker arrives. Repeated zsh/ZLE redraws can no longer expose `test -z "$FISH_VERSION" ...`, and buffering remains bounded.

- **修复 macOS 无法在文件选择器中选择无扩展名 OpenSSH 私钥的问题（#325）。** macOS 的私钥浏览器不再按扩展名过滤，因此可直接选择 `~/.ssh/id_ed25519`、`id_rsa` 等标准无扩展名私钥；Windows 和 Linux 保持原有文件过滤行为。
- **Fix selecting extensionless OpenSSH private keys on macOS (#325).** The macOS private-key picker no longer filters by extension, allowing standard files such as `~/.ssh/id_ed25519` and `id_rsa` to be selected directly. Windows and Linux retain their existing file filters.

- **完善 macOS `Ctrl+X` 修复（#312）。** 真机日志确认部分 macOS 26.5 设备会在物理 Control 按住期间连续产生 `U+0017`（Ctrl+W）裸标记，导致 nano 在收到真正的 Ctrl+X 前先打开搜索。现在会一并过滤该设备相关标记，同时仍由组合键最后的字母事件生成真正的 Ctrl+W/Ctrl+X 控制码。
- **Complete the macOS `Ctrl+X` fix (#312).** On-device logs confirmed that some macOS 26.5 systems repeatedly emit a bare `U+0017` (Ctrl+W) marker while physical Control is held, making nano open search before the real Ctrl+X arrives. That device-specific marker is now filtered while the chord's final letter event continues to generate genuine Ctrl+W/Ctrl+X bytes.

- **macOS 新增 CPU 渲染并设为默认。** “设置 → 界面 → 渲染”现在可选择 CPU、FemtoVG 和 Skia；新安装及未保存渲染器偏好的配置默认使用 CPU 渲染，已有的 FemtoVG/Skia 明确选择保持不变。设置在重启 MeatShell 后生效，`SLINT_BACKEND` 环境变量仍具有最高优先级。
- **Add CPU rendering on macOS and make it the default.** Settings → Interface → Rendering now offers CPU, FemtoVG, and Skia. New installations and configurations without a saved renderer preference default to CPU rendering, while explicit existing FemtoVG/Skia choices are preserved. Changes apply after restarting MeatShell, and `SLINT_BACKEND` keeps the highest priority.

## [0.6.10] - 2026-08-05

- **修复关闭“欢迎页设为侧栏”时闪退（#323）。** 欢迎页在侧栏与标签页之间切换时，分屏模型现在会延迟到下一次界面事件循环再刷新，并跳过尺寸和内容均未变化的重复更新，避免 Windows 下递归重建界面导致当前进程及后续启动闪退。
- **Fix crashes when disabling “Welcome page as sidebar” (#323).** Switching the welcome page between sidebar and tab mode now defers pane-model rebuilding to the next UI event-loop turn and skips unchanged model updates, preventing recursive UI reconstruction on Windows during the toggle and subsequent launches.

- **修复快速连接中重复的 system 分组和空白右键菜单（#316、#324）。** 内置 `system` 与隐式 `default` 现在统一视为保留分组，不再出现在服务器的“移动到”目标中，也无法通过新建、重命名、编辑或导入写入；新建或重命名为已有分组时会保留弹窗并提示“分组已存在”。升级时会自动把旧版本误放进 `system` 的服务器迁回 `default`。内置终端行改用显式标记识别，包括空密码 SSH 会话在内的普通服务器不会再因组名碰撞而隐藏右键操作。
- **Fix duplicate system groups and empty context menus in Quick Connect (#316, #324).** The built-in `system` and implicit `default` groups are now reserved across move, create, rename, edit, and import paths. Creating or renaming to an existing group keeps the dialog open and reports that the group already exists. Existing servers accidentally filed under `system` are migrated back to `default`, while explicit built-in-row markers prevent ordinary servers, including passwordless SSH sessions, from losing their context-menu actions due to a group-name collision.

- **回复终端状态与设备属性查询（#328）。** 远端程序发送 DSR 状态/光标位置查询或 DA1 主设备属性查询时，MeatShell 现在会立即向 PTY 返回对应的状态、CPR 光标坐标或保守的 VT100 能力标识；查询序列即使被拆分到多个 SSH 输出块也能正确识别，依赖终端握手的交互式程序不再等待超时或卡死。
- **Respond to terminal status and device-attribute queries (#328).** MeatShell now immediately returns status, CPR cursor coordinates, or a conservative VT100 identity when remote programs issue DSR or primary DA1 queries. Split query sequences are recognized across SSH output chunks, preventing interactive applications that rely on terminal handshakes from timing out or hanging.

- **修复内置编辑器打开大文件时崩溃，并调整历史命令排序（#331）。** 内置查看/编辑现在采用有界读取，并在文件超过 512 KB、行数过多或存在超长单行时安全拒绝并引导使用外部打开/编辑；历史命令弹窗改为从新到旧显示，同时保留输入框 ↑/↓ 的原有回溯顺序。
- **Prevent large-file editor crashes and reorder command history (#331).** Built-in viewing/editing now uses bounded reads and safely redirects files over 512 KB, excessive line counts, or exceptionally long lines to external tools. The history popup now lists newest commands first while preserving the input field's existing ↑/↓ recall order.

- **修复 zsh 中 Home 和 End 按键无效（#329）。** 远端 shell 启用应用光标模式时，Home/End 现在会像方向键一样改用对应的 SS3 控制序列，恢复 oh-my-zsh/ZLE 中的行首和行尾移动。
- **Fix Home and End keys in zsh (#329).** When the remote shell enables application cursor mode, Home/End now use their corresponding SS3 sequences like the arrow keys, restoring beginning/end-of-line movement in oh-my-zsh/ZLE.

- **Linux 支持选择界面渲染器（#330）。** “设置 → 界面 → 渲染”现在可选择自动、GPU 与软件模式，默认继续使用 Slint 自动选择；设置在重启 MeatShell 后生效，`SLINT_BACKEND` 环境变量仍具有最高优先级。
- **Select the UI renderer on Linux (#330).** Settings → Interface → Rendering now offers Automatic, GPU, and Software modes while retaining Slint's automatic selection by default. Changes apply after restarting MeatShell, and `SLINT_BACKEND` keeps the highest priority.

## [0.6.9] - 2026-07-31

### OpenWrt SSH shell integration fix / OpenWrt SSH shell 集成修复

- **修复 OpenWrt SSH 登录时泄露并卡在 shell 集成初始化命令的问题（#314、#317）。** 连接现在先通过独立的非交互 SSH 通道识别远端 shell，只向真正支持该集成的 Bash/Zsh 会话发送提示符钩子；BusyBox ash、fish 与未知 shell 不再收到 `test -z \"$FISH_VERSION\" ...` 长命令。
- **Prevent shell-integration setup from leaking or hanging OpenWrt SSH sessions (#314, #317).** MeatShell now identifies the remote shell through a separate non-interactive SSH channel and sends the prompt hook only to Bash/Zsh; BusyBox ash, fish, and unknown shells no longer receive the long `test -z \"$FISH_VERSION\" ...` command.

### 修复 / Fixed

- **修复终端粘贴、命令框、光标、选区与回滚历史问题（#319）。** 括号粘贴现在也会把 Windows CRLF 规范化为单个终端换行，命令框保留多行 heredoc 的原始换行；Vim/nano 的竖线光标不再右移，事件积压时真实 Backspace 不再被实时键状态误判，按键时会恢复光标可见；普通单击不再复制字符，`ESC[3J` 同时清除 MeatShell 自己维护的回滚与重放缓存。
- **修复 macOS 下 `Ctrl+X` 在 nano 中错误打开搜索的问题（#312）。** Slint 在 macOS 上会先把单独按下的物理 Control 键报告为控制键标记，再发送组合键字符；程序现在会在平台事件边界过滤该标记，只把随后的真实 `Ctrl+X` 控制字符发送到 PTY，同时保持 Command 应用快捷键与其他平台行为不变。
- **改善超大终端输出的渐进显示与响应性（#311）。** 持续输出现在按累计字节预算、在完整输出块边界提交 UI 快照，并用可等待的请求代次消除丢失通知和重复渲染；当事件积压过大或夹有连接状态事件时会优先追赶队列，避免节奏等待造成内存增长或延迟 `Connected` / `Closed`。隐藏标签、标签关闭及事件循环退出均不会让输出泵固定空等。

---

### Fixed

- **Fix terminal paste, command bar, cursor, selection, and scrollback behavior (#319).** Bracketed paste now normalizes Windows CRLF to one terminal newline, while the command bar preserves multiline heredocs. Vim/nano bar cursors no longer shift right, genuine Backspace events survive delayed dispatch, keyboard input restores cursor visibility, plain clicks no longer copy a character, and `ESC[3J` clears MeatShell's own scrollback and replay buffers.
- **Fix `Ctrl+X` opening search instead of exiting nano on macOS (#312).** Slint reports a standalone physical Control press as a modifier marker on macOS before delivering the chord character. MeatShell now filters that marker at the platform event boundary and forwards only the real `Ctrl+X` control character to the PTY, without changing Command shortcuts or other platforms.
- **Improve progressive rendering and responsiveness under very large terminal output (#311).** Sustained output now commits UI snapshots at complete output-chunk boundaries after a cumulative byte budget, while generation-based wait tickets eliminate lost notifications and redundant renders. A large event backlog or pending connection-state event switches to catch-up mode so pacing cannot inflate memory use or delay `Connected` / `Closed`; hidden tabs, tab closure, and event-loop shutdown no longer cause repeated timeout waits.

### 改进 / Changed

- **快速连接分组默认收起并记住展开状态。** 首次启动时快速连接中的系统与会话目录保持收起；用户展开或收起目录后会立即保存该状态，刷新会话列表及重启应用后仍保持原样。

### 性能 / Performance

- **提升终端鼠标拖选文字的响应速度。** 拖动选区时只刷新轻量选区图层，不再为每次鼠标移动重新生成整块终端文本与样式，长回滚记录下也能即时显示选中内容。

---

### Changed

- **Default Quick Connect groups to collapsed and remember their state.** System and session folders start collapsed, while later expand/collapse choices are saved immediately and survive session-list refreshes and application restarts.

### Performance

- **Improve terminal text-selection responsiveness.** Dragging now refreshes only the lightweight selection overlay instead of rebuilding all terminal text and styling for every mouse movement, keeping selection immediate with long scrollback histories.

## [0.6.8] - 2026-07-26

### 改进 / Changed

- **Windows MSI 会沿用已有安装目录并创建桌面快捷方式（#293）。** 安装程序会优先读取 MeatShell 记录的目录，并可通过旧版主程序组件位置迁移 v0.6.5-v0.6.7 的自定义安装路径；全新安装仍默认使用 `Program Files`。MSI 安装时还会在当前用户桌面创建 MeatShell 快捷方式，卸载时一并移除。

### 修复 / Fixed

- **修复内置壁纸覆盖已保存浅色/深色主题的问题。** 启动时恢复内置壁纸不再根据壁纸亮度强制切换主题，用户选择的浅色或深色模式会在重启后保留；仅在用户主动选择内置壁纸时应用其推荐主题。
- **修复新建 Telnet 会话的默认端口（#303）。** 从 SSH 或串口切换到 Telnet 时，端口现在会从 SSH 默认值 `22` 自动调整为 Telnet 标准端口 `23`；切回 SSH 时恢复为 `22`，非默认端口保持不变。
- **修复 AUR 发布工作流校验失败。** 发布步骤现在通过作业环境变量判断所需的 AUR 仓库 Secret 是否完整配置，避免在 `if` 条件中直接引用不受支持的 `secrets` 上下文而导致工作流无法运行。
- **修复手动产物构建的版本校验。** 从分支手动运行 Release 工作流时改为根据 `Cargo.toml` 校验二进制版本，不再把分支名误当成版本号；手动构建仍只上传工作流产物，不创建 GitHub Release。
- **修复 Windows 使用 `Ctrl+Space` 切换输入法后 Ctrl 状态残留（#309）。** 当微软输入法把 Ctrl 松开标记为 `VK_PROCESSKEY` 时，程序现在会根据事件保留的左右 Ctrl 物理键信息向 Slint 补齐对应的松开事件；正常终端 Ctrl 快捷键及其他操作系统不受影响。

---

### Changed

- **Preserve the existing Windows MSI install location and add a desktop shortcut (#293).** Setup now prefers MeatShell's recorded directory and can migrate custom v0.6.5-v0.6.7 locations from the legacy executable component; clean installs still default to Program Files. MSI installs also create a MeatShell shortcut on the current user's desktop and remove it during uninstall.

### Fixed

- **Preserve the saved light/dark theme when restoring a built-in wallpaper.** Startup no longer forces a theme from the built-in wallpaper's luminance, so the user's light or dark preference survives a restart. The recommended paired theme is applied only when the user actively selects a built-in wallpaper.
- **Use the standard Telnet port for new sessions (#303).** Switching from SSH or Serial to Telnet now changes the SSH default `22` to the standard Telnet port `23`; switching back to SSH restores `22`, while non-default ports are preserved.
- **Fix AUR publishing workflow validation.** The publishing step now checks the required AUR repository secrets through job environment variables, avoiding the unsupported direct use of the `secrets` context in an `if` condition that prevented the workflow from running.
- **Fix version verification for manually dispatched artifact builds.** Release workflow runs started from a branch now verify the binary against the package version in `Cargo.toml` instead of treating the branch name as a version. Manual builds continue to upload workflow artifacts without creating a GitHub Release.
- **Fix the Ctrl modifier remaining active after switching the Windows IME with `Ctrl+Space` (#309).** When Microsoft IME labels a Ctrl release as `VK_PROCESSKEY`, the application now uses the retained left/right physical Ctrl identity to deliver the matching release to Slint. Normal terminal Ctrl shortcuts and other operating systems are unaffected.

### 新增 / Added

- **macOS 支持在设置中选择界面渲染器。** “设置 → 界面 → 渲染”现在在 macOS 上提供 FemtoVG 和 Skia 两种后端，遇到文字缺失或显示异常时可以直接切换，重启 MeatShell 后生效；`SLINT_BACKEND` 环境变量仍优先于界面设置。
- **支持使用快捷键循环切换标签页（#294）。** `Ctrl+Tab` 切换到当前分栏的下一个标签页，`Ctrl+Shift+Tab` 切换到上一个，并在首尾循环；macOS 使用物理 Control 键。快捷键面板新增“标签页”分组并列出两项操作。

### 修复 / Fixed

- **修复 SSH 内部初始化命令污染远端历史（#289）。** Shell integration 初始化完成后会主动清理当前初始化项及旧版本残留，不再依赖远端是否启用 `HISTCONTROL=ignorespace`；迟到回显过滤也只在连接初始化阶段生效，切换标签页后按上键不会再召回内部命令、清空终端行或破坏首屏内容。
- **修复 SSH 会话中 Bash 历史命令重绘错位（#289）。** 隐藏 shell integration 初始化命令后会主动复位并清空当前终端行，使本地 VT 光标与远端 PTY 重新同步；在 Debian 等桌面系统中使用上下方向键浏览历史时，提示符和命令不再相互重叠或依次拼接。

### 性能 / Performance

- **优化大容量终端回滚历史（#290）。** 终端历史缓冲改用双端队列；超过 100,000 行上限时从队首逐行回收，不再通过 `Vec::drain` 搬移全部剩余记录，持续输出大量内容时的裁剪开销更加稳定。

---

### Added

- **Select the UI renderer from Settings on macOS.** Settings → Interface → Rendering now offers the FemtoVG and Skia backends on macOS, allowing users to switch when text is missing or rendered incorrectly. Changes apply after restarting MeatShell, and `SLINT_BACKEND` continues to override the saved setting.
- **Add keyboard shortcuts for cycling tabs (#294).** `Ctrl+Tab` selects the next tab in the focused pane, while `Ctrl+Shift+Tab` selects the previous one, wrapping at both ends; macOS uses the physical Control key. The shortcuts panel now includes both actions in a dedicated Tabs section.

### Fixed

- **Prevent SSH shell setup from polluting remote history (#289).** Shell integration now removes both its current initialization entry and leftovers from older versions from Bash history instead of relying on the remote `HISTCONTROL=ignorespace` setting. Late-echo filtering is limited to connection setup, so pressing Up after switching tabs no longer recalls internal commands, clears terminal rows, or damages the initial screen.
- **Fix misaligned Bash history repainting in SSH sessions (#289).** After hiding the shell-integration setup command, MeatShell now resets and clears the current terminal row to resynchronize the local VT cursor with the remote PTY. Browsing history with the arrow keys on Debian and other desktops no longer overlaps the prompt or appends recalled commands beside one another.

### Performance

- **Optimize large terminal scrollback histories (#290).** The terminal history buffer now uses a double-ended queue. Once the 100,000-line cap is reached, old rows are reclaimed from the front without shifting every retained row through `Vec::drain`, keeping pruning costs stable during sustained high-volume output.

## [0.6.7] - 2026-07-25

### 新增 / Added

- **Windows 支持选择界面渲染器（#280）。** “设置 → 界面 → 渲染”新增自动、GPU 与软件三种模式；自动模式直接使用 Slint 的渲染器初始化与软件回退机制，不额外扫描显卡或启动检测窗口。现有安装继续默认使用软件渲染以保留高分屏、虚拟机和远程桌面的兼容性，设置将在下次启动时生效，`SLINT_BACKEND` 环境变量仍可用于诊断覆盖。

### 改进 / Changed

- **按业务功能重组源码目录。** 除 `main.rs` 与 `app.rs` 外，配置、终端、SSH、SFTP、布局、资源监控等 Rust 模块均迁入 `src/<功能>/` 业务包；数据结构放入 `struct/`，实现放入 `impls/`，并由各包的 `mod.rs` 提供统一入口，减少根目录文件和跨模块维护成本。

---

### Added

- **Add selectable UI renderers on Windows (#280).** Settings → Interface → Rendering now offers Automatic, GPU, and Software modes. Automatic relies directly on Slint's renderer initialization and software fallback without scanning the GPU or opening a probe window. Existing installations keep software rendering as the compatibility default for high-DPI displays, virtual machines, and remote desktops. Changes apply on the next launch, while `SLINT_BACKEND` remains available as a diagnostic override.

### Changed

- **Reorganize source files into feature-oriented packages.** Rust modules other than `main.rs` and `app.rs` now live under `src/<feature>/`, covering configuration, terminal, SSH, SFTP, layout, resource monitoring, and other features. Data structures live in `struct/`, implementations in `impls/`, and each package exposes a focused `mod.rs` facade.


## [0.6.6] - 2026-07-23

### 新增 / Added

- **快捷指令支持主窗口四向停靠（#215）。** “设置 → 界面 → 侧栏”新增“快捷命令作为侧栏”开关；开启后，现有快捷指令弹窗底部“管理”旁才显示拖拽把手，可将快捷指令拖到与快速连接、资源面板相同的主窗口停靠层，并在左、右、上、下边缘显示吸附高亮。成功停靠后，命令栏里的原快捷入口会隐藏，只保留侧栏或收起后的单个闪电图标；同边已有收起工具条时，闪电、快速连接与资源图标会合并到同一列（上/下停靠时为同一行），不再各占一列。只有该边没有其他收起面板时才单独创建工具条。同一边缘只允许一个面板展开，面板方向、尺寸及收起状态会持久保存。

### 修复 / Fixed

- **改进侧边停靠的 SFTP 面板窄宽布局。** 提高面板最小宽度，提前切换双行紧凑工具栏，并将次要路径操作收纳到“更多”菜单；路径输入框在独立行中保留稳定间距，避免拖窄时控件压缩、重叠或错位。
- **修复 KDE Wayland 下窗口恢复后的点击偏移（#286）。** Wayland 现在采用合成器实际配置的启动尺寸，不再调用仅具建议性质的窗口尺寸恢复请求，避免渲染位置与点击坐标不一致。
- **简化会话端口转发规则编辑（#277）。** 端口转发改为可直接保存的多行表单：“添加”只新增一组输入框，所有已填写规则会在保存时统一校验并持久化，不再同时显示“待添加表单”和“已添加摘要”两套界面。
- **修复 Windows 输入法切换后输入框失效（#236）。** 反复切换中英文输入法后，用户名、密码及其他输入框现在仍可继续输入。

---

### Added

- **Dock quick commands on any main-window edge (#215).** Interface → Sidebars now includes a “Quick commands as a sidebar” switch. Once enabled, a drag handle appears beside “Manage” in the existing popup and can dock the commands at the same main-window layer as Quick Connect and Resources, with snap highlighting on every edge. After docking, the original command-bar entry is hidden and only the sidebar or its single collapsed lightning icon remains. On an edge with an existing collapsed tool strip, the Quick Commands, Quick Connect, and Resources icons share one column (or one row for top/bottom docks) instead of reserving separate strips; a standalone strip is created only when needed. Only one panel may stay expanded on an edge, and the dock edge, size, and collapsed state persist.

### Fixed

- **Improve the narrow layout of side-docked SFTP panels.** Increase the panel minimum width, switch to the compact two-row toolbar earlier, and move secondary path actions into the More menu. The path input keeps stable spacing on its own row, preventing controls from being squeezed, overlapped, or misaligned when the panel is narrowed.
- **Fix click offsets after restoring a window on KDE Wayland (#286).** Wayland now uses the startup size actually configured by the compositor instead of requesting restoration through advisory-only window sizing, keeping rendered content aligned with pointer coordinates.
- **Simplify session port-forward rule editing (#277).** Port forwards now use a directly savable multi-row form. Add only creates another input row, and every completed rule is validated and persisted together on save instead of showing separate pending and added-rule interfaces.
- **Fix text fields becoming unusable after switching IMEs on Windows (#236).** Username, password, and other text fields continue accepting input after repeatedly switching between Chinese and English input methods.

## [0.6.5] - 2026-07-17

### 新增 / Added

- **支持自定义终端输入光标（#275）。** 设置 → 字体新增块状、竖线和下划线三种光标形状；点击颜色预览可从弹出色板选择常用颜色，也可通过十六进制 RGB 输入精确自定义。选择会即时应用于所有已打开及新建终端并持久保存；Vim 等全屏编辑器中的竖线光标会显示在当前字符右边缘，避免行尾双宽 emoji 遮住光标。隐藏的 IME 输入锚点不再额外绘制白色系统插入线，终端中只保留一个可见光标。既有配置默认继续使用块状光标和主题前景色。

### 修复 / Fixed

- **修复 SFTP 左右停靠时工具栏越界（#285）。** 侧边 SFTP 面板增加与紧凑工具栏匹配的最小宽度，窄宽度下文件与隧道标签切换为图标并隐藏次要批量操作，面板内容同时启用裁剪，不再覆盖相邻 terminal。
- **缩短 SSH 会话终端首屏等待时间。** SSH 认证和 PTY 建立后会立即读取并显示首个终端输出，不再同步等待 shell integration、SFTP、资源监控和进程监控；SFTP 在终端就绪后启动，轻量资源采样、进程列表与一次性详细系统信息再按优先级分阶段后台加载。新增 `[SESSION_START]` 分阶段耗时日志，便于区分网络握手、认证、PTY 和首屏输出耗时。
- **修复跨平台多行文本粘贴格式错位（#284）。** 终端现在会跟随远端 shell、编辑器或复用器请求的括号粘贴模式，将剪贴板内容作为单个受保护的数据块发送，从而保留 Windows 到 Linux 粘贴时的换行、缩进和多行布局；未启用该模式的程序仍会把 CRLF/LF 统一转换为终端回车。
- **优化当前标签的高亮样式（#283）。** 移除标签内部突兀的顶部横条，改用主题强调色光条完整包裹当前标签，在壁纸和不同明暗主题下保持清晰可辨。
- **修复“测试连接”未验证 SSH 凭据的问题（#276）。** SSH 测试现在复用正式终端连接的握手与认证流程，实际校验密码、keyboard-interactive、私钥及口令，并遵循代理、跳板机和主机密钥验证；编辑连接时留空的密码会继续使用已保存凭据。新增包含空格、符号和中文的密码加密落盘回归测试，避免端口可达被误报为登录成功。

---

### Added

- **Add customizable terminal insertion cursors (#275).** Settings → Font now offers block, bar, and underline cursor shapes. Clicking the color preview opens a palette of common colors, while the hexadecimal RGB field supports precise custom values. Changes apply immediately to every open and new terminal and persist across launches. In full-screen editors such as Vim, a bar cursor is placed at the current cell's trailing edge so a double-width emoji cannot obscure the end-of-line caret. The hidden IME input anchor no longer paints an extra white system caret, leaving exactly one visible terminal cursor. Existing configurations keep the block cursor and theme foreground color by default.

### Fixed

- **Fix SFTP toolbar overflow when docked left or right (#285).** Side-docked SFTP panels now enforce a minimum width matching the compact toolbar. At narrow widths, Files and Tunnels switch to icons and secondary batch actions are hidden, while panel clipping prevents any content from covering the adjacent terminal.
- **Reduce SSH terminal time-to-first-frame.** The first PTY output is now read and displayed immediately after SSH authentication and terminal creation instead of synchronously waiting for shell integration, SFTP, resource monitoring, and process monitoring. SFTP starts after the terminal is ready, followed by staged background loading for lightweight resources, processes, and one-shot detailed system information. New `[SESSION_START]` stage timings distinguish transport, authentication, PTY, and first-output latency.
- **Fix cross-platform multi-line paste formatting (#284).** The terminal now honors bracketed-paste mode requested by the remote shell, editor, or multiplexer and sends clipboard contents as one protected payload, preserving line endings, indentation, and multi-line layout when pasting from Windows to Linux. Applications without bracketed-paste support keep the existing CRLF/LF-to-terminal-return normalization.
- **Improve active-tab highlighting (#283).** The distracting inset top bar is replaced with a complete accent-colour outline around the active tab, keeping it identifiable across wallpapers and light or dark themes.
- **Fix connection tests that did not validate SSH credentials (#276).** SSH tests now reuse the real terminal handshake and authentication flow, validating passwords, keyboard-interactive authentication, private keys and passphrases while honoring proxies, jump hosts, and host-key verification. Blank password fields while editing reuse saved credentials, and a persistence regression test covers passwords containing spaces, symbols, and Chinese text so an open port is no longer reported as a successful login.

## [0.6.4] - 2026-07-17

### 新增 / Added

- **原生支持 PuTTY / MobaXterm 的 PPK 私钥（#281）。** SSH、SFTP 与跳板连接现在可直接加载 PPKv2 和 PPKv3 文件，支持 RSA、Ed25519 及 NIST ECDSA 密钥，并支持 PPKv2 的 SHA-1 派生及 PPKv3 的 Argon2 加密私钥。PPK 会先在内存中完成 AES-CBC 解密和 HMAC 完整性校验，再转换为 russh 使用的密钥对象；不会调用外部 `puttygen`，也不会将转换后的私钥写入临时文件。私钥选择器同时加入 `.ppk` 类型，粘贴的 PPK 内容也可自动识别。

### 修复 / Fixed

- **修复主窗口无法记住上次调整大小的问题（#278）。** 配置中的窗口尺寸会由首个原生 `Resized` 事件驱动恢复；若 Slint 的默认 `1440×900` 初始化随后覆盖请求，后续尺寸事件会继续重新应用保存值，直到原生窗口实际达到目标尺寸后才允许写回配置，不再依赖固定延迟或机器启动速度。窗口尚未归属具体显示器时会回退到主显示器，最大化、最小化及安装更新期间的临时尺寸不会覆盖用户选择；恢复过程会写入 `[WINDOW_SIZE]` 诊断日志。
- **修复 Windows 运行期间无法通过安装程序更新的问题（#267）。** 用户确认退出后，MeatShell 会记录关闭状态、隐藏主窗口及附属窗口、主动关闭 SSH/本地终端/SFTP 工作线程并清空活动会话，然后退出事件循环。Windows Installer 或 Restart Manager 随后重复发送的关闭请求会直接放行，不再反复弹出确认框或进入无法关闭的状态；确认按钮连续点击也只执行一次退出流程。
- **修复 Debian 桌面端 nano 中 `Ctrl+X` 错误进入搜索的问题（#274）。** Slint 在 Debian 及其衍生桌面环境按下 Ctrl 时可能先产生 `U+0011` 或 `U+0016` 裸修饰键标记；MeatShell 会依据客户端本机 `/etc/os-release` 仅在 Debian 系发行版精准过滤这些标记，避免 nano 先收到 `Ctrl+Q`。真正的 `Ctrl+X`、`Ctrl+R` 等控制组合仍按原字节发送，Windows、macOS 及其他 Linux 发行版保持原逻辑。
- **修复超长多行粘贴无法确认的问题（#271）。** 短内容继续使用紧凑确认框；超过 600 个字符或 12 行的 AI 提示词及其他长文本会自动切换为最大 `1160×760`、受主窗口边界约束的滚动审阅界面，完整显示粘贴内容，并将取消/粘贴按钮固定在底部。关闭应用时会临时隐藏粘贴审阅框，确保退出确认始终位于最上层；取消退出后，未发送的粘贴内容会原样恢复。

---

### Added

- **Add native PuTTY / MobaXterm PPK private-key support (#281).** SSH, SFTP, and jump-host connections can now load PPKv2 and PPKv3 files directly, including RSA, Ed25519, and NIST ECDSA keys, with encrypted keys supported through the PPKv2 SHA-1 derivation scheme and PPKv3 Argon2. PPK data is decrypted with AES-CBC, authenticated with HMAC, and converted to russh key objects entirely in memory. MeatShell neither invokes an external `puttygen` nor writes converted private keys to temporary files. The key picker includes `.ppk`, and pasted PPK content is detected automatically.

### Fixed

- **Fix the main window forgetting its last adjusted size (#278).** The first native `Resized` event now drives restoration from configuration. If Slint's default `1440×900` initialization subsequently overrides the request, later resize events keep reapplying the saved dimensions until the native window actually reaches its target; only then can resize events write configuration. This removes fixed-delay and machine-speed assumptions. Startup falls back to the primary monitor when necessary, transient maximize, minimize, and installer geometry is ignored, and restoration emits `[WINDOW_SIZE]` diagnostics.
- **Fix updates getting stuck while MeatShell is running on Windows (#267).** After the user confirms exit, MeatShell records the shutdown state, hides the main and detached windows, actively closes SSH/local-terminal/SFTP workers, clears live sessions, and then exits the event loop. Repeated close requests from Windows Installer or Restart Manager pass through without reopening the prompt or leaving the application uncloseable, and repeated clicks execute shutdown only once.
- **Fix `Ctrl+X` opening search instead of exiting nano on Debian desktops (#274).** Slint may emit a bare `U+0011` or `U+0016` modifier marker when Ctrl is pressed on Debian and derivative desktops. MeatShell now consults the client's local `/etc/os-release` and filters those exact markers only for Debian-family distributions, preventing nano from receiving an unintended `Ctrl+Q`. Real `Ctrl+X`, `Ctrl+R`, and other control combinations keep their original bytes, while Windows, macOS, and other Linux distributions retain their previous behaviour.
- **Fix unconfirmable long multi-line pastes (#271).** Short content keeps the compact confirmation card, while AI prompts and other text exceeding 600 characters or 12 lines automatically use a scrollable review surface up to `1160×760`, constrained to the main window. The complete paste remains reviewable and the Cancel/Paste actions stay fixed at the bottom. Requesting application exit temporarily hides paste review so the quit confirmation is always topmost; cancelling exit restores the unsent paste unchanged.

## [0.6.3] - 2026-07-16

### 新增 / Added

- **终端支持彩色 emoji（#269）。** 终端输出会按完整 Unicode grapheme 识别普通 emoji、肤色修饰、旗帜和 ZWJ 家庭/职业组合，并以缓存的 Twemoji 彩色图像替代 Slint software/femtovg 渲染器产生的单色字体轮廓；图像仍严格占用原终端单元格，普通文字、ANSI 样式、CJK、选择与光标定位保持不变。
- **进程监视支持居中打开、复制 PID 与安全结束进程。** 进程窗口每次打开时会在主窗口当前所在屏幕居中，并保留用户调整后的窗口尺寸。窗口中的 PID 现在可点击复制；右键进程行可发起结束操作，菜单在右键松开后才显示，避免同一次鼠标事件跳过确认。非 root 登录者结束本人进程时会先二次确认，结束 root 或其他用户的进程则必须输入当前登录用户的管理员（sudo）密码；登录用户本身为 root 时无需再次输入密码。操作通过独立 SSH exec 通道执行，不写入交互终端或命令历史；密码输入关闭回显并使用可清零密文承载，执行前还会重新校验来源会话、PID 与属主，避免切换标签后误操作。
- **纯文本日志级别自动高亮。** 终端会为未携带 ANSI 颜色的 `TRACE`、`DEBUG`、`INFO`、`NOTICE`、`WARN`、`WARNING`、`ERROR`、`FATAL`、`CRITICAL` 和 `PANIC` 级别标记增加主题自适应颜色；结构化日志中的 `level=error` / JSON level 字段也受支持。远端程序已有的 ANSI 样式以及 vim、nano、htop 等全屏 TUI 保持不变。
- **新增输出高亮设置与 DevOps 规则集。** 设置 → 输出高亮可即时启用或关闭客户端高亮，并在保守的“日志级别”与扩展的“DevOps”规则集之间切换；DevOps 模式额外识别部署结果、重试、健康状态及结构化 `status` / `state` / `result` 字段，切换时会同步重绘当前终端与历史输出。
- **支持自定义输出高亮规则。** 设置 → 输出高亮现在可添加关键词或正则表达式规则，选择是否区分大小写、仅高亮匹配文字或高亮整行，并从红、黄、绿、青、紫、灰六种颜色中选择；规则可单独启停或删除，会持久化并即时应用于当前终端和历史输出。无效正则会在保存前提示，用户规则优先于内置规则但不会覆盖远端 ANSI 样式。

### 修复 / Fixed

- **不再采集或显示本地系统详情（#268）。** 详细系统信息现在仅对当前已连接的 Linux SSH 会话开放；欢迎页、本地终端、连接中及已断开的会话会隐藏侧栏信息按钮并禁用标题入口，同时清空详情模型。Windows 启动时不再为本机 GPU 等详情启动 PowerShell/CIM 探测，避免启动卡顿和窗口闪烁；侧栏的本机 CPU、内存、网络及磁盘概览保持不变。
- **修复 Windows 11 双屏不同分辨率/缩放下的窗口定位与最大化恢复（#254、#272）。** 设置卡片在被拖动或缩放后，每次重新打开都会按主窗口当前可用尺寸重新约束大小并居中，不再沿用另一块屏幕上的旧逻辑坐标；主窗口从遮挡、失焦或 DPI 切换中恢复时会主动触发两次重绘，并在原生最大化标记与当前显示器几何尺寸明显不一致时重新应用最大化，避免窗口右侧消失或只显示旧屏幕大小的渲染区域。
- **修复进程列表停止刷新以及 root 进程无法结束。** 进程采样现已拆分到独立的轻量 SSH 通道，不再被可能卡住的 `df`、`lspci` 等系统信息探测拖死；提权改为与手工操作一致的 `sudo -S`，使用关闭回显的 PTY，等待密码提示后再以回车提交当前登录用户的 sudo 密码，避免 `su root` 在 root 账户被锁定时始终认证失败。进程控制各阶段、远端安全输出及耗时会写入 `error.log`，密码内容始终脱敏。结束操作仍使用可正常清理资源的 `SIGTERM`（`kill -15`）。
- **修复结束 root 进程时密码弹窗导致程序闪退。** 条件弹窗中的密码输入框不再在 Slint 布局初始化阶段同步抢占焦点，而是在下一轮事件循环、布局完成后自动聚焦，避免触发属性递归检测；同一修复也覆盖 MFA 动态输入框。
- **移除终端底部多余的焦点恢复行。** 终端输出区原先保留的 16px 焦点恢复条会显示第二个 I-beam 鼠标光标并占用约一行空间；现已由覆盖整个终端主体的聚焦层接管，隐藏 IME 输入点缩为跟随真实终端光标的 1×1 锚点，释放完整终端高度。

---

### Added

- **Render color emoji in the terminal (#269).** Terminal output recognizes complete Unicode graphemes—including ordinary emoji, skin tones, flags, and ZWJ family/profession sequences—and replaces the monochrome glyphs produced by Slint's software/femtovg renderers with cached Twemoji color images. Images retain their exact terminal-cell footprint, leaving ordinary text, ANSI styling, CJK, selection, and cursor positioning unchanged.
- **Center the process monitor, copy PIDs, and safely terminate remote processes.** The process window now opens centered on the main window's current screen while preserving its user-adjusted size. PIDs are clickable to copy, and a row context menu can terminate a process; the menu opens on right-button release so the same pointer event cannot skip confirmation. Non-root logins must confirm their own processes and provide the connected user's administrator (sudo) password for root or other users' processes, while a root login needs no additional password. Actions run through a separate SSH exec channel without entering the interactive terminal or command history, password echo is disabled, secrets use zeroizing storage, and the source session, PID, and owner are revalidated before execution.
- **Automatically highlight plain-text log levels.** The terminal now adds theme-aware colours to unstyled `TRACE`, `DEBUG`, `INFO`, `NOTICE`, `WARN`, `WARNING`, `ERROR`, `FATAL`, `CRITICAL`, and `PANIC` markers, including structured `level=error` and JSON level fields. Existing ANSI styling and alternate-screen TUIs such as vim, nano, and htop remain untouched.
- **Add output-highlighting settings and a DevOps preset.** Settings → Output Highlighting can now enable or disable client-side highlighting immediately and switch between the conservative Log Levels preset and an expanded DevOps preset. DevOps mode also recognises deployment results, retries, health states, and structured `status` / `state` / `result` fields; switching presets redraws both live and historical output.
- **Support custom output-highlighting rules.** Settings → Output Highlighting can now add keyword or regular-expression rules with case sensitivity, matching-text or whole-line scope, and red, yellow, green, cyan, magenta, or gray colours. Rules can be enabled individually or removed, persist across launches, and apply immediately to live and historical output. Invalid regexes are rejected before saving; user rules take priority over built-in presets without overriding remote ANSI styling.

### Fixed

- **Stop collecting and exposing local system details (#268).** Detailed system information is now available only for the active connected Linux SSH session. Welcome, local-terminal, connecting, and disconnected states hide the sidebar info button, disable the resource-title entry point, and clear detail models. Windows startup no longer launches PowerShell/CIM probes for local GPU details, preventing startup stalls and console flashes, while the sidebar's local CPU, memory, network, and disk summary remains available.
- **Fix window placement and maximized recovery on Windows 11 mixed-resolution/DPI displays (#254, #272).** After the settings card has been dragged or resized, every reopen now constrains it to the main window's current available size and recenters it instead of retaining logical coordinates from another display. When the main window returns from occlusion, lost focus, or a DPI transition, it requests two redraws and reapplies maximization if the native maximized flag no longer matches the current monitor geometry, preventing a missing right side or a render surface stuck at the previous display size.
- **Fix frozen process lists and root-process termination.** Process sampling now runs on a dedicated lightweight SSH channel, so a blocked `df`, `lspci`, or other system-information probe cannot freeze stale PIDs in the process window. Privilege elevation now matches manual operation through `sudo -S`: an echo-disabled PTY waits for the prompt and submits the connected user's sudo password, avoiding the guaranteed failure of `su root` on hosts with a locked root account. Process-control stages, safe remote output, and timings are written to `error.log` with the password always redacted. Termination still uses the cleanup-friendly `SIGTERM` (`kill -15`).
- **Fix the crash when opening the root-password prompt.** Password fields created inside conditional dialogs now request focus on the next event-loop turn, after Slint has completed layout, instead of synchronously during initialization and triggering the property-recursion guard. The same fix also protects dynamic MFA inputs.
- **Remove the redundant terminal focus-recovery row.** The terminal previously reserved a 16px focus strip that showed a second I-beam pointer and consumed roughly one output row. Full-body focus handling now replaces it, while the hidden IME input is a 1×1 anchor that follows the real terminal cursor, restoring the full terminal height.

## [0.6.2]

### 新增 / Added

- **新增终端字体加粗开关 (#262)。** 设置 → 字体新增“终端字体加粗”，可将普通终端输出强制渲染为加粗字重，并会随配置持久化；ANSI 自带粗体仍然照常生效。
- **新增详细系统信息窗口。** 点击侧栏“服务器资源 / 本机资源”标题或信息按钮可打开独立窗口，按概览、CPU、GPU、CPU 占用、内存、交换、网络接口与文件系统分区展示当前资源来源的详细状态，并跟随侧栏数据实时刷新。
- **新增本地终端入口。** 快速连接列表新增内置 `system` 分组，可直接打开本机 PowerShell、CMD、WSL（Windows 可用时）或当前系统 Shell；内置项不写入配置，也不允许编辑、删除或移动分组。

### 修复 / Fixed

- **修复 SFTP 文件列表下方出现大块空白的问题 (#259)。** “文件 / 隧道”两个内容区改为互斥渲染，隐藏的隧道面板不再继续占用 SFTP 面板布局高度，文件列表可用空间恢复正常。
- **修复 oh-my-zsh 首屏显示 shell integration 注入命令的问题 (#257)。** 连接 zsh/oh-my-zsh 服务器时，隐藏注入命令回显的逻辑现在能处理 `\r` 与软换行，并优先按注入命令尾部定位删除范围，避免 `test -z "$FISH_VERSION" ...` 泄露到终端首屏。

---

### Added

- **Add a bold terminal text option (#262).** Settings → Font now includes a bold terminal text toggle that persists in the config and forces regular terminal output to render with a bold face while preserving ANSI bold behavior.
- **Add Ctrl multi-selection and Shift range extension in the terminal (#262).** Hold Ctrl to add separate selection ranges and Shift to extend the active range; copied text preserves selection order.
- **Add a multi-line paste safety prompt (#262).** Clipboard content containing line breaks now requires explicit review and confirmation before it is sent to the terminal.
- **Collapse the built-in system terminal group by default.** WSL is listed only when `wsl.exe --status` reports that WSL is available.
- **Add a server resource details window.** Clicking the sidebar “Server resources / Local resources” title or info button opens a detached system-information window with CPU, memory, swap, network, and filesystem status that updates with the sidebar data.

### Fixed

- **Fix the long shell-integration setup command appearing after SSH login (#266).** Late-echoed initialization commands are now filtered even when they arrive after the initial connection-output suppression window.
- **Fix a large blank area under the SFTP file list (#259).** The Files / Tunnels content panes now render mutually exclusively, so the hidden tunnel panel no longer consumes SFTP panel layout height and the file list regains its available space.
- **Fix shell-integration setup echo leaking on oh-my-zsh servers (#257).** When connecting to zsh/oh-my-zsh hosts, the setup-echo suppression now handles `\r` and soft-wrapped output and anchors removal on the setup command suffix, preventing the `test -z "$FISH_VERSION" ...` command from appearing on the first terminal screen.

## [0.6.1] - 2026-07-11

### 新增 / Added

- **新增运行时 SSH 隧道面板 (#206)。** SFTP 底部面板新增“文件 / 隧道”切换，已连接 SSH 会话可在运行中新增和停止本地转发 `-L` 与 SOCKS 动态转发 `-D`，现有会话配置不会被自动改写。

### 修复 / Fixed

- **移除点击标签页时复制标签名称的旧行为。** 点击标签页现在只负责切换会话，多窗口/分屏标签交互不再污染剪贴板。

---

### Added

- **Add a runtime SSH tunnel panel (#206).** The SFTP bottom panel now has Files / Tunnels tabs, allowing connected SSH sessions to add and stop local `-L` forwards and SOCKS dynamic `-D` forwards at runtime without modifying the saved session configuration.

### Fixed

- **Remove the old copy-title-on-tab-click behavior.** Clicking a tab now only switches sessions, so multi-window/split-pane tab interaction no longer overwrites the clipboard.

## [0.6.0] - 2026-07-10

### 修复 / Fixed

- **修复拖动资源侧栏宽度时突然变宽的问题 (#244)。** 资源侧栏分隔条改为使用稳定的窗口绝对坐标计算宽高，不再把移动中的分隔条局部坐标反复累加到当前宽度，避免拖动时宽度突然跳变。
- **修复 Windows 10 无边框窗口点击坐标整体错位的问题 (#193)。** Windows 创建 Slint/winit 窗口前会禁用 undecorated shadow 兼容层，避免部分 Win10 环境把隐藏边框计入命中区域，导致渲染位置与鼠标点击位置产生垂直偏移。
- **改善 Windows 高 DPI 缩放下字体发糊的问题 (#224)。** Windows 默认使用 Slint software 渲染器，避开 2K/4K 屏幕开启 125%/150% 等缩放时 OpenGL/FemtoVG 路径可能导致的 UI 与设置页文字偏糊问题；仍可通过 `SLINT_BACKEND` 手动切换渲染器。
- **修复 SFTP 面板拖动后拖拽上传命中区域错误的问题 (#253)。** 文件拖拽上传的落点判断会跟随 SFTP 面板的左、右、上、下停靠位置，只在当前文件列表区域内触发上传，不再固定只识别默认底部文件区。
- **支持显式选择键盘交互认证 (#249)。** SSH 会话新增“键盘交互”认证方式，可直接走 keyboard-interactive 登录；密码 / 首次应答会自动用于第一条普通提示，MFA / OTP 等额外提示继续弹窗询问，SFTP 连接也复用同一认证路径。
- **修复 macOS 触控板无法滚动终端的问题 (#252)。** 终端滚动命中层显式铺满输出区域，并在 macOS 上增加 winit 级触控板滚轮兜底；触控板双指滚动会进入终端回滚/alt-screen 滚轮逻辑，不再只能拖动右侧滚动条。

---

### Fixed

- **Fix sudden resource-sidebar width jumps while resizing (#244).** The resource-sidebar splitter now computes size from stable window-space coordinates instead of repeatedly adding local splitter deltas to the current width, preventing resize jumps while dragging.
- **Fix whole-window click offset on Windows 10 frameless windows (#193).** Windows now disables winit's undecorated-shadow compatibility layer before creating Slint/winit windows, preventing some Win10 environments from counting hidden frame space in hit testing and shifting clicks vertically away from rendered pixels.
- **Improve blurry text on Windows high-DPI scaling (#224).** Windows now defaults to Slint's software renderer, avoiding the OpenGL/FemtoVG path that can make UI and settings text look soft on 2K/4K displays using 125%/150% scaling; `SLINT_BACKEND` can still override the renderer manually.
- **Fix drag-and-drop upload hit testing after moving the SFTP panel (#253).** File-drop upload detection now follows the SFTP panel on the left, right, top, or bottom dock and only triggers inside the current file-list area instead of staying fixed to the default bottom panel.
- **Support explicit keyboard-interactive authentication (#249).** SSH sessions can now choose keyboard-interactive directly; the saved password / first answer is used for the first regular prompt, MFA / OTP prompts still ask interactively, and SFTP reuses the same auth path.
- **Fix terminal scrolling with the macOS trackpad (#252).** The terminal scroll hit layer now explicitly covers the output area, and macOS gets a winit-level trackpad wheel fallback; two-finger scrolling feeds the terminal scrollback/alt-screen wheel path instead of requiring the scrollbar thumb.

## [0.5.71] - 2026-07-10

### 新增 / Added

- **SFTP 文件列表支持排序 (#248)。** 文件列表的名称、大小、修改时间表头支持点击排序，点击循环为升序、降序、恢复默认；右键菜单新增“清除排序”，可直接恢复默认排序。

### 改进 / Changed

- **WebDAV 上传前自动创建缺失目录。** 上传连接配置前会逐级检查远端父目录，目录不存在时尝试通过 WebDAV `MKCOL` 创建；如果文件夹不存在且无权限创建，会返回明确提示“文件夹不存在也无权限创建”。

### 修复 / Fixed

- **修复顶部工具栏与 SFTP 操作栏间距问题 (#245)。** 统一沉浸式标题栏场景下顶部工具栏图标的 Y 轴计算，并增加 SFTP 文件面板操作栏高度和上下内边距，避免上传按钮贴近拖动条。
- **修复复制终端软换行文本时多出换行的问题 (#241)。** 终端行会保留 vt100 的软换行标记，复制选区时跳过由终端宽度造成的自动折行换行，只在真实换行处插入换行符。
- **修复部分旧服务器 SFTP 认证失败的问题 (#186)。** SFTP 在 password 认证被拒后会像终端连接一样重连并尝试 keyboard-interactive，兼容只开放键盘交互认证的 GBK/旧服务器。

---

### Added

- **Support sorting the SFTP file list (#248).** The name, size, and modified-time headers now cycle through ascending, descending, and default order when clicked. The context menu also adds “Clear sort” to restore the default order.

### Changed

- **Create missing WebDAV folders before upload.** Before uploading the connection config, WebDAV now checks each remote parent folder and creates missing folders with `MKCOL`; if a folder is missing and cannot be created, it reports “folder does not exist and cannot be created”.

### Fixed

- **Fix top toolbar and SFTP action bar spacing (#245).** The top toolbar Y offset is now centralized for immersive-titlebar layouts, and the SFTP file panel action bar has more height and vertical padding so the upload button no longer sits too close to the splitter.
- **Preserve logical lines when copying soft-wrapped terminal text (#241).** Terminal rows now retain vt100 soft-wrap metadata, and selection copy skips newlines introduced only by terminal-width wrapping while preserving real line breaks.
- **Fix SFTP authentication on some legacy servers (#186).** When password authentication is rejected, SFTP now reconnects and tries keyboard-interactive like terminal sessions do, improving compatibility with GBK/legacy servers that only allow keyboard-interactive auth.

## [0.5.7] - 2026-07-08

### 新增 / Added

- **新增默认壁纸 MS (#231)。** 新用户首次启动默认使用 `assets/ms.jpg` 作为壁纸；已有用户配置不会被迁移或覆盖，保留原本的壁纸选择。

### 改进 / Changed

- **优化标签页标题显示与复制 (#228)。** 标签页宽度会按标题显示宽度动态调整，中文等非 ASCII 字符按双宽估算，长标题会适当缩小字号以减少截断；移除悬浮提示以避免影响顶部拖动交互，单击标签页可复制完整标题。
- **优化壁纸设置面板滚动。** 内置壁纸列表过宽时会在设置面板内横向滚动，避免缩放或窗口较窄时壁纸选项溢出。
- **欢迎页作为侧栏时隐藏空会话提示。** 开启“欢迎页为侧栏”后，不再在主区域显示“从左侧选择一个会话开始”，避免提示遮挡壁纸和主界面。

### 修复 / Fixed

- **修复版本号与发布校验问题 (#226, #229, #236)。** 命令行支持 `--version` / `-V`，发布脚本与工作流会校验 Cargo 版本、锁文件版本和产物版本，避免再次发布版本号不一致的构建。
- **修复程序目录配置被卸载删除后连接丢失的问题。** 启动时如果程序目录配置没有连接，会从用户目录配置副本恢复 `sessions.json`、`secret.key` 和 `known_hosts`；后续保存会同步写入程序目录和用户目录两份配置，降低更新/卸载误删风险。
- **修复串口历史输出搜索不到的问题 (#233)。** 当前可见行没有命中时会继续搜索 scrollback 历史，找到匹配后自动滚动到对应位置并重绘高亮。
- **修复 Windows 无边框窗口恢复后超出屏幕的问题 (#234)。** 启动与保存布局时按当前显示器尺寸钳制窗口大小，并读取 native 最大化状态，避免 Win11 下恢复到大于屏幕的窗口尺寸。

---

### Added

- **Add MS as the default wallpaper (#231).** New users now start with `assets/ms.jpg` as the default wallpaper; existing user configurations are not migrated or overwritten.

### Changed

- **Improve tab title display and copy (#228).** Tab widths now adapt to the title's display width, counting Chinese and other non-ASCII characters as double width, and long titles use a smaller font to reduce truncation. Hover tooltips were removed to avoid interfering with top-bar drag interactions, while clicking a tab copies the full title.
- **Improve scrolling in wallpaper settings.** Built-in wallpaper choices now scroll horizontally inside the settings panel instead of overflowing on smaller or scaled windows.
- **Hide the empty-session prompt when the welcome page is docked as a sidebar.** The main pane no longer shows "Select a session from the left to start" when the welcome sidebar is already visible.

### Fixed

- **Fix version and release validation issues (#226, #229, #236).** The CLI supports `--version` / `-V`, and release scripts/workflows validate Cargo versions, lockfile versions, and built artifact versions to prevent mismatched releases.
- **Recover connections when the program-directory config was removed during uninstall/update.** If the program config has no connections, startup restores `sessions.json`, `secret.key`, and `known_hosts` from the user config backup; future saves write both the program directory and user directory copies.
- **Fix searching serial scrollback history (#233).** When no visible row matches, search continues through scrollback history, scrolls to the first match, and redraws highlights.
- **Clamp restored frameless windows to the current monitor on Windows (#234).** Startup and layout saving now clamp window size to the visible monitor and read the native maximized state, preventing Win11 restores from exceeding the screen.

## [0.5.6] - 2026-07-06

### 修复 / Fixed

- **修复分屏终端在右侧资源面板展开时被错误压缩到 10 列。** 显式绑定分屏内容区尺寸，并仅在终端视图拥有真实布局尺寸后才上报 resize，避免右侧资源面板展开时的瞬时 0 宽布局被折算成 10 列，导致右侧终端内容异常换行。

---

### Fixed

- **Avoid transient 10-column terminal resize in split panes.** Explicitly size the split-pane content area and only report terminal resize events after the terminal view has a real layout size. This prevents right resource panel changes from turning a transient zero-width layout into a 10-column terminal resize.

## [0.5.5] - 2026-07-05

### 新增 / Added

- **支持分屏合并 (#216)。** 标签页右键菜单新增「Merge panes」，可将当前分屏的所有标签合并到其它 pane，并自动折叠空分屏。
- **支持拖到标签栏合并分屏。** 像 IDEA 一样，将某个分屏里的标签拖到另一个分屏的标签栏后释放，即可把标签移入目标标签组；源分屏移空后会自动合并回单窗口。

### 改进 / Changed

- **优化当前标签页识别度 (#200)。** 暗色模式下当前标签页使用更明确的层级底色；开启壁纸时会从壁纸取色，让标签栏更沉浸。
- **标签页关闭按钮固定在右侧。** 短标签名不再把关闭按钮挤到中间，所有标签的关闭入口位置保持一致。
- **关闭确认弹窗按钮接入主题色。** 关闭应用确认弹窗不再使用系统默认蓝色按钮，主按钮会跟随主题和壁纸取色。

### 修复 / Fixed

- **修复 less 搜索高亮不可见 (#217)。** 正确处理默认前景/背景色下的 reverse-video 反色序列，使 `less` 中 `/` 或 `?` 搜索命中能够正常显示高亮。

---

### Added

- **Split-pane merging (#216).** The tab context menu now includes "Merge panes", moving all tabs from the current split pane into another pane and collapsing the emptied pane automatically.
- **Drag-to-tab-strip pane merge.** Like IDEA, dragging a tab from one split pane onto another pane's tab strip moves it into that tab group; if the source pane becomes empty, it collapses back into a single window.

### Changed

- **Improve active-tab visibility (#200).** Dark mode now gives the active tab a clearer surface level, while wallpaper mode derives the active-tab colour from the wallpaper for a more immersive look.
- **Pin tab close buttons to the right edge.** Short tab names no longer pull the close button toward the middle, keeping the close affordance aligned across tabs.
- **Theme the close-confirmation buttons.** The app-close confirmation dialog now uses themed buttons instead of the platform-default blue button, so the primary action follows the current theme and wallpaper accent.

### Fixed

- **Fix invisible `less` search highlights (#217).** Reverse-video sequences with default foreground/background colours now render a visible background, so `/` and `?` matches in `less` are highlighted correctly.

## [0.5.4] - 2026-07-04

### 新增 / Added

- **SSH 跳板机（堡垒机）支持 (#211)。** 会话可指定另一个已保存的 SSH 会话作为跳板机（类似 OpenSSH 的 ProxyJump）：先连上跳板并认证，在其上开一条 direct-tcpip 通道到目标机，再完成目标机的 SSH 握手。终端与 SFTP 两条连接都经跳板走，跳板连接在整个会话期间保活、会话关闭时一并断开。跳板复用被引用会话自身的主机/账号/密钥/keyboard-interactive 认证，未存凭据时沿用原有登录弹窗；自动忽略指向自己或已删除会话的无效引用；当前仅支持单级跳板。会话对话框「高级」区（仅 SSH）新增「跳板机（可选）」下拉。

### 修复 / Fixed

- **修复多会话大量输出导致界面卡死 (#209)。** 将 VT100 解析移出 UI 线程、按约 30fps 节流渲染、合并输出块并改用按标签页独立的缓冲锁，某台服务器解压大量文件时不再拖垮其它会话与整个界面。
- **修复欢迎页会话面板首次建会话时高度跳变 (#214)。** 快速连接卡片现在始终撑满剩余高度、空状态占位区随之拉伸，建会话前后面板高度保持一致、不再跳动。

---

### Added

- **SSH jump host (bastion) support (#211).** A session can tunnel through another saved SSH session as a jump host (like OpenSSH's ProxyJump): connect and authenticate to the jump, open a direct-tcpip channel to the target, and run the target's SSH handshake over it. Both the shell and SFTP connections go through the jump, which is kept alive for the whole session and torn down when it closes. The jump reuses the referenced session's own host/user/key/keyboard-interactive auth, falling back to the usual login prompt when no credentials are stored; dangling or self references are ignored; single hop only for now. The session dialog's Advanced section (SSH only) gains an optional "Jump host" dropdown.

### Fixed

- **Fix UI freeze on heavy output across multiple sessions (#209).** VT100 parsing moved off the UI thread, rendering throttled to ~30fps, output chunks coalesced, and per-tab buffer locks adopted, so unzipping many files on one server no longer stalls other sessions or the whole UI.
- **Stop the welcome session panel height jump on the first session (#214).** The quick-connect card now always fills the remaining height and the empty-state placeholder stretches to match, keeping the panel height stable before and after adding a session.


## [0.5.3] - 2026-07-04

### 新增 / Added

- **欢迎页侧栏支持四向停靠与持久化。** “欢迎页为侧栏”开启后，快速连接面板现在可以拖到左/右/上/下任一侧，并记住停靠位置、宽度和收起状态。
- **资源面板收起状态持久化。** 资源面板的展开/收起会按最后一次用户操作恢复；只有老配置里没有该状态时，才回退读取“设置 - 界面 - 侧栏”的默认收起设置。
- **同边收起图标栏合并与外侧停靠。** 快速连接和资源面板在同一侧时，只允许一个面板展开；两个都收起时图标位于同一列/同一行；一个展开一个收起时，收起图标栏始终贴在该侧最外侧。
- **资源面板新增内部浅色内容底。** 资源面板现在和快速连接一样有 inset 的圆角浅色/磨砂内容底，视觉层级更统一。
- **开发构建提速配置。** dev profile 下本 crate 取消优化、依赖保持轻度优化，并在 Windows MSVC 下使用 `rust-lld.exe`，提升日常增量 build/check 速度。

### 修复 / Fixed

- **修复欢迎页为侧栏时 tab 栏仍显示“+”的问题。** 开启欢迎页侧栏后，tab 栏不再显示新建欢迎页入口，避免无法切回欢迎页的误导。
- **修复启动时同边双面板同时展开的兜底问题。** 如果配置恢复后快速连接和资源面板同边且都处于展开状态，启动时会自动收起资源面板，保持“一侧只展开一个面板”。
- **修复不同停靠方向下收起箭头位置和图标不一致。** 收起按钮按停靠方向放到合适一侧，并统一使用 Material Icons 箭头。

---

### Added

- **Four-edge docking and persistence for the welcome sidebar.** When “Welcome page as sidebar” is enabled, the quick-connect panel can now dock to the left, right, top, or bottom, and remembers its dock edge, size, and collapsed state.
- **Persistent resource-panel collapse state.** The resource panel now restores the user’s last expanded/collapsed state; older configs without this state still fall back to the Interface sidebar default.
- **Merged outer collapse strips for same-edge panels.** When quick connect and the resource panel share an edge, only one panel expands at a time; collapsed icons share one column/row, and a collapsed strip stays on the outer edge when the other panel is expanded.
- **Inset light content surface for the resource panel.** The resource panel now matches quick connect with an inset rounded frosted content surface.
- **Faster development builds.** The dev profile now leaves the local crate unoptimized, keeps dependencies lightly optimized, and uses `rust-lld.exe` on Windows MSVC for faster incremental build/check cycles.

### Fixed

- **Hide the tab “+” button when the welcome page is a sidebar.** This avoids a misleading new-welcome-tab entry when the welcome page already lives in the sidebar.
- **Prevent same-edge double-expanded panels on startup.** If restored config would expand both quick connect and the resource panel on the same edge, the resource panel is collapsed at startup.
- **Normalize collapse arrow placement and icons across dock edges.** Collapse buttons now use Material Icons and move according to the current dock edge.


## [0.5.1] - 2026-07-01

### Added / 新增

- **会话备注 + 快捷命令「点击是否自动回车」选项(B站建议)
  1. 会话备注:新建/编辑会话对话框加「备注(可选)」字段,存跳板机信息、
         账号提示、负责人等任意文字。Session 新增 note 字段(serde 默认空,兼容
         老配置),随会话持久化。2. 快捷命令回车选项:新增/编辑快捷命令时多一个开关「点击即发送执行」
         (默认开,保持现状)。关闭后,点击该快捷命令只把命令填入输入框、不加
         末尾回车、不发送,方便先微调再回车发送(仿 FinalShell)。QuickCommand
         新增 send_enter 字段(serde 默认 true,老命令照常点击即执行)。 涉及 config.rs(两个字段 + default_true)、app.rs(两条 plumbing)、 session_dialog.slint(备注字段)、app.slint(对话框属性/回调/复选框)、 terminal_view.slint(QuickCmd.send-enter + 点击分支)。

---

  per-session note + quick-command "send on click" toggle (bilibili suggestions)

  1. Session note: the new/edit session dialog gains an optional "Note" field for
       stashing jump-host details, credential hints, an owner, etc. Session gets a
       `note` field (serde default empty, so old configs load) persisted with it.2. Quick-command Return toggle: adding/editing a quick command now has a "Send +
       run on click" switch (on by default = current behaviour). When off, clicking
       the command only drops it into the input box — no trailing Return, not sent —
       so it can be tweaked before sending (like FinalShell). QuickCommand gets a
       `send_enter` field (serde default true, existing commands keep executing).Touches config.rs (two fields + default_true), app.rs (both plumbings), session_dialog.slint (note field), app.slint (dialog props/callbacks/checkbox), terminal_view.slint (QuickCmd.send-enter + the click branch).


## [0.5.0] - 2026-06-30

### Added / 新增

- **分屏(IDEA 式拖动分屏)。** 标签右键「向右拆分 / 向下拆分」,或直接把标签拖到某个 pane 的上/下/左/右
  边缘(带高亮预览)即可分屏;中间的分隔条可拖动调整两边比例,支持任意嵌套。每个 pane 有自己独立的标签组
  和当前标签;关掉某个 pane 的最后一个标签会自动折叠回去。
  **Split panes (IDEA-style drag-to-split).** Right-click a tab → "Split right / Split down", or just
  drag a tab to a pane's top / bottom / left / right edge (with a highlight preview) to split; drag the
  splitter between panes to rebalance, nest arbitrarily. Each pane has its own tab group and active tab;
  closing a pane's last tab collapses it back.

- **复制打开(再开一个当前会话)。** 终端标签右键「复制打开」,对当前会话再开一条独立连接,落在同一个 pane。
  **Duplicate connection.** A terminal tab's right-click menu opens a second, independent connection to
  the same session, landing in the same pane.

- **欢迎页可设为侧栏 + IDEA 式收起抽屉。** 设置 → 界面 → 欢迎页,可把会话列表停靠到左侧(不再占用一个「新
  标签页」标签),打开的会话占据中央;欢迎页 / 资源面板 / SFTP 收起后都变成沿停靠边的「图标条」(点图标
  展开),取代原来的箭头展开按钮。欢迎侧栏宽度可拖动调整。
  **Welcome page as a sidebar + IDEA-style collapse drawers.** Interface → Welcome page can dock the
  session list on the left (no more "New tab" tab); opened sessions fill the centre. The welcome /
  resource / SFTP panels now collapse to an icon strip along their docked edge (click to re-open),
  replacing the old arrow expand button. The welcome sidebar is drag-resizable.

- **沉浸式壁纸遮罩透明度可调 + 界面字体大小。** 设置 → 界面 → 壁纸 新增「壁纸遮罩透明度」拖动条,自己调
  壁纸透出的程度(只影响背景填充,不动文字);设置 → 界面 → 字体 新增「界面字体大小」,可单独放大设置面板。
  **Adjustable wallpaper-overlay opacity + settings font size.** Interface → Wallpaper adds a
  "Wallpaper transparency" slider controlling how much the wallpaper shows through (background fills
  only, text untouched); Interface → Font adds a "Settings font size" control to enlarge the panel.

- **每个会话独立记住自己的 SFTP 状态。** SFTP 的收起 / 高度 / 宽度改为按会话独立,分屏下各 pane 互不影响
  (新会话默认读「默认收起 SFTP」等公共配置)。
  **Per-session SFTP state.** SFTP collapse / height / width are now remembered per session, so split
  panes no longer interfere with one another (new sessions seed from the shared defaults).

### Fixed / 修复

- **设置面板字体发虚。** 设置卡片居中后落在半像素位置,导致面板内文字渲染在亚像素偏移上而发虚;现对齐到
  整数逻辑像素,和资源面板一样清晰。
  **Blurry settings-panel text.** The settings card was centred on a half-pixel, so its text rendered on
  subpixel offsets and looked soft; it now snaps to whole logical pixels, as crisp as the resource panel.

## [0.4.20] - 2026-06-28

### Added / 新增

- **终端内容随窗口缩放重排 (reflow) (#169)。** 此前拖动窗口宽度时,已打印的内容会被截断(变窄丢右半、
  变宽接不回)。现保留喂给 vt100 的字节流(限长 2 MiB),窗口宽度变化时用新宽度重放一遍,历史与当前屏
  按新宽度重新折行——变窄换行、变宽接回,全程不丢字符;对齐 FinalShell。alt-screen(tmux/vim)仍由
  远端 SIGWINCH 重绘。
  **Terminal content reflows on window resize (#169).** Dragging the width used to clip already-printed
  lines. meatshell now retains a capped (2 MiB) copy of the byte stream and replays it at the new width,
  rewrapping scrollback and the live screen with no lost characters, matching FinalShell. Alt-screen
  programs (tmux/vim) still rely on the remote's SIGWINCH redraw.

- **alt-screen 里把鼠标滚轮转发给程序 (#170)。** 之前在 tmux / less / vim 等全屏程序里滚轮被吞掉、滚不动。
  现转发给远端:程序开了鼠标跟踪(如 tmux `mouse on`)就发滚轮鼠标事件(SGR / X10),否则退化为方向键
  (alternate-scroll),让 less / man / vim 也能滚。对齐 FinalShell / MobaXterm。
  **Forward the mouse wheel to alt-screen programs (#170).** In tmux / less / vim the wheel did nothing.
  It is now forwarded — a mouse-wheel event when the app tracks the mouse (e.g. tmux `mouse on`), else
  arrow keys (alternate-scroll) so less / man / vim scroll. Matches FinalShell / MobaXterm.

- **文本批量导入 SSH 连接 (#150)。** 设置菜单新增「批量导入(文本)」,每行 `host|port|user|password|name`
  (后面字段可省略),一次粘贴导入多台主机;按 host+user+port 去重,密码加密入库。
  **Batch-import SSH connections from text (#150).** A new "Batch import (text)" menu item accepts
  `host|port|user|password|name` per line (trailing fields optional), importing many hosts from one
  paste; dedupes by host+user+port, passwords encrypted at rest.

- **新建 / 编辑会话的「分组」改为可输入下拉框 (#179)。** 既能手输新分组,也能点 ▼ 从已有分组里选。
  **The session dialog's "Group" field is now an editable dropdown (#179).** Type a new group, or pick
  an existing one from the ▼ list.

- **终端支持 Shift+Insert 粘贴 (#144)。** X11 / xterm 的经典粘贴键现在也认。
  **Paste with Shift+Insert in the terminal (#144).** The classic X11 / xterm paste shortcut now works.

### Fixed / 修复

- **主机密钥被拒后不再卡死新连接 (#152)。** 首次连接弹「未知主机」确认框时,若误点卡片外背景把它关掉,
  之前会把该主机缓存成「拒绝」,导致这一轮运行里之后每次连它都直接报 "Unknown server key",必须重启。
  现在:拒绝不再写缓存(下次连接照常再弹),且安全确认框不再响应背景点击关闭。
  **A rejected host key no longer locks out new connections (#152).** Dismissing the "Unknown host"
  dialog by clicking the backdrop used to cache a reject for the whole run, so every later connect
  failed with "Unknown server key" until restart. Rejections are no longer cached (the next connect
  prompts again), and the security dialog no longer dismisses on a backdrop click.

- **兼容旧服务器算法,修复 "No common algorithm" 连不上 (#172)。** russh 默认只协商现代算法,老服务器 /
  网络设备只支持旧 KEX(group14 / group1-sha1)或 CBC 加密时握手失败。现把这些作为兜底追加(现代算法
  仍优先),终端与 SFTP 一致,旧设备也能连。
  **Reach legacy servers, fixing "No common algorithm" (#172).** russh's defaults negotiate only modern
  algorithms; old servers / gear that only speak legacy KEX (group14 / group1-sha1) or CBC ciphers failed
  the handshake. These are now offered as fallbacks (modern still preferred) for both the shell and SFTP.

- **SFTP 文件修改时间按本地时区显示 (#168)。** 之前按 UTC 显示,UTC+8 用户看到的时间差 8 小时。现用本机
  时区换算(跟随系统,不写死)。
  **SFTP file mtime shown in local time (#168).** It was rendered as UTC (8 h early for a UTC+8 user);
  now converted to the machine's local timezone.

- **Linux 缩放窗口后鼠标卡在缩放态 (#159)。** 从边角缩放后,窗口管理器吃掉了结束缩放的松开事件,Slint
  一直保持着对缩放热区的指针抓取——之后到处点都触发缩放。现在缩放后主动补一个释放事件让 Slint 丢掉抓取
  (X11 必现、Wayland 偶发都修)。
  **Mouse stuck in resize mode after a Linux window resize (#159).** The window manager consumed the
  button-release that ends a resize, so Slint kept its pointer grab on the resize handle and every click
  re-started a resize. We now dispatch a synthetic release afterwards so Slint drops the grab (fixes both
  the reliable X11 case and the occasional Wayland one).

- **shell 集成回显抑制窗口 1.2s→2s (#176)。** 慢速 PTY / SSH 上,注入的初始化命令回显 + OSC 7 晚于 1.2s
  到达,导致回退过早、注入行泄漏到终端。放宽到 2s。
  **Widen the shell-integration echo-suppression window 1.2s→2s (#176).** On slow PTY / SSH the injected
  setup line's echo + OSC 7 arrived after 1.2 s, so it fell back early and the line leaked into the
  terminal.

- **设置菜单加批量导入后溢出 (#150)。** 设置下拉菜单原来写死高度,加第 8 项后末项溢出圆角背景;改为跟随
  内容高度自适应。
  **Settings menu overflowed after the batch-import entry (#150).** The dropdown had a hardcoded height;
  it now sizes to its content.

### Performance / 性能

- **合并 shell 输出事件,修复 tail -f 等高频输出导致界面假死 (#171)。** 事件泵原来逐个把每段输出投递到 UI
  线程并整屏渲染,`tail -f` / 大文件刷屏时 UI 被淹没成假死。现一次性扫空已排队事件、合并相邻输出,一波
  突发只解析 + 渲染一次,界面保持响应。
  **Coalesce shell output events, fixing the tail -f UI freeze (#171).** The pump dispatched every output
  chunk to the UI thread for a full render; under high-frequency output the UI drowned. It now drains
  queued events at once and merges adjacent output, parsing + rendering a burst once.

## [0.4.19] - 2026-06-28

### Added / 新增

- **macOS 沉浸式标题栏 (#162)。** 此前 Mac 保留原生标题栏,暗模式下顶部是一条突兀的白条。现把
  原生标题栏设为透明并让窗口内容延伸到其下(fullSizeContentView),标题栏改为显示窗口底色 / 壁纸,
  跟随暗 / 浅色;顶部预留交通灯按钮的位置并做磨砂,与其它面板统一。Windows/Linux 不受影响。
  **Immersive title bar on macOS (#162).** macOS kept the native title bar, which showed a jarring
  white strip at the top in dark mode. The native title bar is now transparent with the window content
  extending under it (fullSizeContentView), so it shows the window background / wallpaper and follows
  dark / light; the top reserves room for the traffic-light buttons and is frosted to match the other
  panels. Windows/Linux unaffected.

### Fixed / 修复

- **修正 macOS 快捷键映射,0.4.18 写反了 (#158)。** Slint 在 macOS 上把 `control` 报成 Cmd(⌘)、
  `meta` 报成物理 Ctrl,0.4.18 正好用反,导致 ⌘ 快捷键不触发、物理 Ctrl 反而误触发,基本不可用。
  本版改正并在真机(Mac mini M4)逐一验证:⌘C / ⌘V / ⌘F / ⌘⇧R / ⌘S 正常触发,物理 Ctrl 的
  ^C / ^X / ^U / ^W 正常直达 shell。另外 macOS 上 Cmd+字母 经 Slint 送来的是控制字符(⌘S = `\u{13}`),
  编辑器保存据此补上识别,修复 ⌘S 失灵。
  **Corrected the macOS shortcut mapping that 0.4.18 had backwards (#158).** On macOS Slint reports
  `control` as Cmd (⌘) and `meta` as the physical Ctrl; 0.4.18 used them the wrong way round, so ⌘
  shortcuts did nothing and the physical Ctrl triggered them instead — essentially unusable. This
  release fixes it and verifies every case on real hardware (Mac mini M4): ⌘C / ⌘V / ⌘F / ⌘⇧R / ⌘S
  fire correctly and the physical Ctrl's ^C / ^X / ^U / ^W reach the shell. Also, on macOS Cmd+letter
  arrives as a control char (⌘S = `\u{13}`), so the editor's save now recognizes that form too, fixing ⌘S.

## [0.4.18] - 2026-06-26

### Added / 新增

- **Windows 11 圆角窗口 + 投影 (#162 / #166)。** 自绘标题栏的无边框窗口此前是直角、无阴影,
  不符合 Win11 风格。现用 DWM 给它补上系统**圆角**(DWMWA_WINDOW_CORNER_PREFERENCE)和**投影**
  (DwmExtendFrameIntoClientArea);Win10 自动忽略圆角属性,其他平台无影响。
  **Native rounded corners + drop shadow on Windows 11 (#162 / #166).** The frameless window (custom
  title bar) had square corners and no shadow. DWM now gives it the system rounded corners and
  shadow; ignored on Windows 10, a no-op elsewhere.

- **macOS 上 app 快捷键改用 Cmd(⌘),释放 Ctrl 给终端 (#158)。** Mac 有 Ctrl 和 Cmd 两个键,之前
  app 快捷键全占了 Ctrl,导致 nano 里 ^X 等控制键发不到 shell。现按 macOS 习惯:查找 / 复制 /
  粘贴 / 历史 / 保存用 ⌘,物理 Ctrl 原样直达 shell;命令框的 Ctrl+A/E/K/U 行编辑保留 Ctrl;设置 →
  快捷键也显示 ⌘ / ⌃。Windows/Linux 不变。
  **macOS app shortcuts now use Cmd (⌘), freeing Ctrl for the terminal (#158).** macOS has both Ctrl
  and Cmd; app shortcuts all used Ctrl, so terminal control keys (^X in nano…) couldn't reach the
  shell. Now find / copy / paste / history / save use ⌘ and the physical Ctrl passes straight through;
  the command box's Ctrl+A/E/K/U line editing stays on Ctrl; Settings → Shortcuts shows ⌘ / ⌃.
  Windows/Linux unchanged.

### Fixed / 修复

- **SFTP 闲置一段时间后失效 (#160)。** SFTP 连接没有 keepalive,空闲时被 NAT / 防火墙 / 服务器空闲
  超时掐断,之后点目录"文件夹读取失败"、增删改全废。两条连接(终端 + SFTP)现都加 30s keepalive
  保活,真死了由 keepalive_max 关闭。
  **SFTP stopped working after sitting idle (#160).** The SFTP connection had no keepalive, so it was
  silently dropped by NAT / firewall / server idle timeouts; afterwards every operation failed. Both
  connections now send a 30 s keepalive, with keepalive_max still closing a genuinely dead one.

- **git clone / curl 输出在极窄列(~10)乱折行 (#163)。** 布局回流时 root.width 瞬间读成 ≈0,终端
  列数塌到下限 10 并立刻 resize 远程 PTY,正在跑的输出就按 10 列乱折。现给 PTY resize 加 150ms
  防抖,只应用静置后的尺寸,一闪而过的坏值不再发到服务器。
  **git clone / curl output wrapped at ~10 columns (#163).** A layout reflow momentarily reported a
  near-zero width, collapsing the terminal column count to its floor of 10 and resizing the remote
  PTY, which garbled in-flight output. PTY resizes are now debounced (150 ms) so only the settled
  size reaches the server.

- **设置 / 下载下拉菜单在资源面板停靠时错位。** 资源面板停右 / 上时齿轮 / 下载按钮会随工具栏位移,
  但两个下拉用的是固定坐标,会飘到资源面板上。现让下拉跟随按钮位移。
  **Settings / download dropdowns floated over the docked resource panel.** The gear / download
  buttons shift with the toolbar when the resource panel docks right / top, but the two dropdowns
  used fixed coordinates. They now follow their buttons.

- **浅色模式次要 / 弱化文字太浅。** 沉浸壁纸 + 浅色下,副标题、磁盘 / 路径标签、说明文字等灰得发飘、
  对比度差。浅色模式的 text-secondary / text-muted 已加深(深色模式不变)。
  **Faint secondary / muted text in light mode.** With the immersive wallpaper + light mode,
  subtitles, disk / path labels and hints were too pale on the bright background. Light-mode
  secondary / muted text is darkened (dark mode unchanged).

- **沉浸壁纸下,收起的资源面板展开按钮旁露出"黑块"。** 给展开按钮预留的 30px 空位没有背景,露出
  底下深色壁纸,浅色主题里就是一小块黑。现补上与按钮一致的磨砂背景。
  **A "black block" next to the collapsed resource-panel expand button in immersive mode.** The 30px
  gap reserved for the expand button had no background and showed the raw (dark) wallpaper; it now
  uses the same frosted background as the button.

### Security / 安全

- **记录 RUSTSEC-2026-0154 不可达,暂不升级 russh (#151)。** 该 DoS 在 russh 的 ssh-agent 帧解析,
  meatshell 完全不用 ssh-agent,漏洞代码路径在本二进制里不可达、不可利用;而唯一修复版
  (russh ≥ 0.60.3)会引入一堆**预发布**加密库(ed25519-dalek pre、aes-gcm rc…),在 SSH 客户端里
  用未审计的 rc 密码库风险更大。故 russh 暂留 0.49,等其依赖脱离 -rc 再迁移;新增 audit.toml 附完整理由。
  **Documented RUSTSEC-2026-0154 as unreachable; holding russh at 0.49 (#151).** The DoS is in russh's
  ssh-agent frame parsing, which meatshell never uses — the path is dead code here. The only patched
  russh (>= 0.60.3) drags in a stack of pre-release crypto crates, a worse trade than this unreachable
  DoS, so russh stays at 0.49 until its deps leave the -rc channel. Adds audit.toml with the full
  rationale.

## [0.4.17] - 2026-06-24

### Added / 新增

- **MFA / 验证码登录(JumpServer 等强制开启 MFA 的堡垒机)(#86)。** 这类堡垒机在
  keyboard-interactive 里先要密码、再要动态验证码;旧版对每个提示都回填密码,验证码那步
  必然失败(这正是"不支持 JumpServer"的真实原因)。现在密码挑战自动用已保存密码应答,
  其余挑战(MFA / 验证码)弹出「双重验证」对话框向你索取,回车即继续;终端与 SFTP 并发
  连接只问一次,输错码重连会重新弹框,而非静默重放旧码。
  **MFA / verification-code login on bastions that force MFA (JumpServer etc.) (#86).** Such
  bastions ask for the password then a one-time code over keyboard-interactive; the old code
  answered every prompt with the password, so the code step always failed. Now the password
  challenge is answered automatically and any other challenge pops a "Two-factor (MFA)" dialog
  showing the server's prompt; the shell and SFTP ask once, and a wrong code re-prompts on
  reconnect instead of being replayed.

- **纯键盘命令历史检索(#140)。** 命令框按 `Ctrl+R` 唤出历史并聚焦搜索框,`↑↓` 选择、
  回车执行、`Esc` 关闭并回到终端;终端里 `Ctrl+Shift+R` 跳过去(用 Shift 保留 shell 自身的
  反向搜索)。整个历史检索可全程不碰鼠标。
  **Keyboard-only command-history search (#140).** `Ctrl+R` in the command box opens the
  history with its search box focused; `↑↓` select, Enter runs, `Esc` closes and returns to
  the terminal. `Ctrl+Shift+R` jumps there from the terminal (Shift keeps the shell's own
  reverse-search).

- **会话选项:禁用 shell 集成(Windows / pwsh 服务端)(#140)。** 会话编辑「高级」里新增
  开关,勾上后跳过 cwd 跟随注入与远程资源监控——专为非 POSIX shell(Windows pwsh/cmd)
  准备,避免注入破坏 shell。
  **Session option: disable shell integration (Windows / pwsh server) (#140).** A new toggle
  in the session dialog's advanced section skips the cwd-follow hook and the resource monitor —
  for non-POSIX shells (Windows pwsh/cmd) where injecting them breaks the shell.

### Changed / 优化

- **空闲降耗:失焦停光标闪烁 + 后台暂停/降频系统采样(#127)。** 几个周期性定时器原先即便
  窗口在后台、终端空闲也照常触发整窗重绘。现在:光标在窗口失焦时停止闪烁(改为常亮);
  系统采样在最小化/被遮挡时暂停、仅失焦时降到 ~5s。实测后台空闲 CPU 从约 10% 降到接近 0。
  **Cut idle CPU: stop the cursor blink when unfocused, pause/throttle the system sampler in
  the background (#127).** Periodic timers used to repaint the whole window even backgrounded
  and idle. The cursor now stops blinking (shows solid) when the window is unfocused, and the
  sampler pauses when minimized/occluded and backs off to ~5 s when merely unfocused.

- **弹窗交互:Esc 关闭 + 关闭确认抢焦点(#140)。** 设置 / 关闭确认 / 凭据 / MFA 现在都能用
  `Esc` 关闭;关闭确认弹窗会抢走键盘焦点——回车/空格关闭、`Esc` 取消(「点叉 + 空格」一气
  呵成),终端背后不再被误输入。快捷键弹窗内容过多时可滚动。
  **Dialog interaction: Esc-to-close + focus the close-confirm dialog (#140).** Settings /
  close-confirm / credential / MFA dialogs now close with `Esc`; the close-confirm dialog grabs
  keyboard focus (Enter/Space close, `Esc` cancels) so X-then-Space closes it and the terminal
  no longer keeps receiving input behind it. The shortcuts dialog scrolls when it's too tall.

### Fixed / 修复

- **Windows / pwsh 服务端 shell 失效(回归,自 0.4.7)(#140)。** cwd 跟随注入的是 POSIX
  专用 hook,pwsh/cmd 既跑不了、也不回吐它等待的 OSC 7,导致客户端一直屏蔽终端输出、空白
  卡死(SFTP 是独立通道,所以不受影响)。现给屏蔽窗口加 1.2s 超时兜底:非 POSIX shell 也能
  正常显示;配合上面的「禁用 shell 集成」开关可做完全干净的处理。
  **Windows / pwsh server shell stopped working (regression since 0.4.7) (#140).** The
  cwd-follow setup injects a POSIX-only hook; a Windows pwsh/cmd shell can't run it and never
  echoes the OSC 7 the client waits for, so output stayed hidden and the terminal went blank.
  The suppression now has a 1.2 s timeout so a non-POSIX shell is usable again; pair it with the
  new "disable shell integration" toggle for a fully clean result.

- **修正 macOS 安装说明(#135)。** README 写的是 `tar -xzf …macos-*.tar.gz` + 裸 `meatshell`
  二进制,但实际发布产物是 `.zip` + `meatshell.app` 应用包,三条命令全对不上。已改为:解压
  `.zip` →(可选)移入 `/Applications` → 去 `com.apple.quarantine` 隔离属性 → `open`。
  **Fixed the macOS install instructions (#135).** The README said to `tar -xzf …macos-*.tar.gz`
  and run a bare `meatshell` binary, but the release artifact is a `.zip` containing
  `meatshell.app`. Updated to: unzip → optionally move to `/Applications` → clear
  `com.apple.quarantine` → `open`.

## [0.4.16] - 2026-06-23

### Added / 新增

- **沉浸式壁纸主题(可换壁纸 + 全局沉浸配色)。** 新增「设置 → 界面 → 壁纸」,提供
  macOS 风格的缩略图选择器:内置 **3 张**(简约·浅、简约·暗、**幻想3048**——赛博朋克合成波,
  星空 + 发光星球 + 霓虹网格,均为程序化绘制、无图片资源),也可「选择文件…」用自己的图片。
  选定后壁纸铺满整个窗口(含终端、侧栏、SFTP,以及独立的进程窗),各面板**磨砂半透**让壁纸
  透出,同时从壁纸提取主色**自动重着色强调色并微调背景**,深浅由壁纸亮度决定(内置款),
  自定义照片则交给主题开关手动控制可读性。**下个版本默认即「幻想3048 + 暗色」。**
  **Immersive wallpaper theming (custom wallpaper + global tinting).** Adds Settings →
  Interface → Wallpaper with a macOS-style thumbnail picker: **3 built-ins** (Meat Light,
  Meat Dark, and **Fantasy 3048** — a cyberpunk synthwave scene with a starfield, a glowing
  planet and a neon grid, all drawn procedurally with no image assets) plus a "Choose
  file…" option for your own image. The wallpaper fills the whole window (terminal,
  sidebars, SFTP and the detached process window), panels **frost translucently** to let it
  show through, the accent is **recoloured from the image's dominant colour** and surfaces
  are subtly tinted, with light/dark taken from the wallpaper's brightness (built-ins) while
  custom photos leave light/dark to the theme toggle for readability. **The next release
  ships with "Fantasy 3048 + dark" as the default.**

- **便携模式:配置改存到程序同目录的 `config/`(#141)。** 用户数据(`sessions.json`、
  加密密钥、`known_hosts`、`error.log`)现在优先存放在**可执行文件旁的 `config/` 文件夹**,
  整个程序可以随 U 盘携带,也不再往用户目录(`%APPDATA%`)里塞东西。当程序装在只读位置
  (如 Program Files / `/usr`)时,自动回退到原来的「按用户的系统配置目录」——这也是旧版本
  的存放位置,所以**老安装原样可用**。首次切到便携目录时,会把旧用户目录里的数据**复制**
  过去(只复制不删除、不覆盖已存在文件,作为兜底),升级用户不会丢失已保存的会话。
  **Portable mode: config moves to a `config/` folder next to the app (#141).** User data
  (`sessions.json`, the encryption key, `known_hosts`, `error.log`) is now stored, by
  preference, in a **`config/` folder beside the executable**, so the whole app can travel
  on a USB stick and stops cluttering the user profile (`%APPDATA%`). When the app is
  installed somewhere read-only (Program Files / `/usr`), it falls back to the per-user OS
  config dir — the same place older versions used, so **existing installs keep working
  untouched**. On the first launch that lands on the portable dir, data from the legacy
  per-user dir is **copied** over (copy-not-move, never overwriting, as a safety net) so
  upgrading users don't lose saved sessions.

- **终端内查找:Ctrl+F 唤出查找栏。** 在会话里按 Ctrl+F 即可弹出顶部查找栏(与右键菜单
  → 查找一致),输入即时高亮所有匹配,Esc 关闭;已在「设置 → 快捷键」中登记。
  **Find in terminal: Ctrl+F opens the find bar.** Press Ctrl+F in a session to bring up
  the find bar (same as right-click → Find); matches highlight as you type and Esc closes
  it. Now listed under Settings → Shortcuts.

- **面板可拖动吸附停靠(资源面板 + SFTP)。** 资源面板和 SFTP 面板现在都能拖到四条边
  (上/下/左/右):拖动面板手柄时,四条边浮现高亮放置区,松手即吸附到那条边。两个面板都
  可拖动调节大小;折叠后会缩成停靠边缘的一个小展开按钮(彻底隐藏面板)。**自适应:** 资源
  面板横向(上/下)停靠时,内部小组件自动改为横排;SFTP 竖向(左/右、窄)停靠时隐藏目录树,
  并随宽度**渐进隐藏「大小→时间」列**(名称快被挤成「…」时才让位),横向(上/下、宽)停靠
  则恒显示全部列。SFTP 工具栏左侧新增专用拖动手柄,密集控件下也能稳稳拖动。
  **Drag-to-dock panels (resource panel + SFTP).** Both the resource panel and the SFTP
  panel can now be dragged to any edge (top / bottom / left / right): dragging the
  panel's handle shows highlighted drop zones on all four edges, and releasing snaps it
  there. Both panels are drag-resizable and collapse to a small expand button on their
  docked edge (fully hiding the panel). **Responsive:** the resource panel lays its
  widgets out in a row when docked horizontally; the SFTP panel hides its directory tree
  when docked vertically (narrow) and progressively drops the **Size → Modified** columns
  as it narrows (only once the Name would elide to “…”), while a horizontal (wide) dock
  always shows every column. A dedicated drag grip was added to the SFTP toolbar so the
  panel is grabbable even though its toolbar is full of controls.

- **布局持久化。** 两个面板的停靠边与宽/高,以及父窗口大小,都会在退出时保存、下次启动
  恢复——可以保留你喜欢的窗口尺寸和面板布局。
  **Layout persistence.** Each panel's docked edge and size, plus the window size, are
  saved on exit and restored on the next launch — so your preferred window size and
  panel arrangement stick.

### Changed / 优化

- **历史命令的搜索框移到下拉框底部 (#131)。** 命令历史下拉向上展开,搜索框原先在顶部、
  位置随历史条数上下浮动、不好找;现在固定在下拉框**底部**(紧挨命令输入框),列表在其上方
  填充并可滚动——位置稳定、一眼可见,和 FinalShell 一致。
  **History search box moved to the bottom of the dropdown (#131).** The command-history
  dropdown opens upward; the search box used to sit at the top, drifting up and down with
  the number of entries and hard to find. It's now pinned to the **bottom** of the
  dropdown (right above the command input), with the scrollable list filling the space
  above it — a fixed, immediately visible spot, matching FinalShell.

- **SFTP 折叠按钮与资源面板统一,并保持在右侧。** 两个面板现在共用同一个展开按钮组件;
  SFTP 的控件本就在右侧,折叠后的展开按钮也随之停在右下/右上,不再突兀地跳到左边。
  **SFTP collapse button unified with the resource panel, kept on the right.** Both panels
  now share one expand-button component; since SFTP's controls live on the right, its
  collapsed expand button stays at the bottom-/top-right instead of jumping to the left.

### Fixed / 修复

- **含中文的行复制/查找列错位 (#132)。** 终端纯文本按「一字一字符」存储,而中文(CJK)字
  在网格上占两列;复制时把选区列号当作字符下标,导致丢失的字符数恰好等于选区前面的中文
  字数(如选「1pctl update password」实际只复制到「e password」)。现引入 unicode-width
  做「字符↔网格列」换算:复制所见即所得,在宽字形第二格起选也会整字纳入;查找高亮框(同源
  问题)改按网格列绘制,中文行之后也能精确罩住文字。
  **Copy & find column drift on lines with CJK glyphs (#132).** The terminal's plain text
  stores one char per glyph, but a wide (CJK) glyph spans two grid cells; copy treated a
  selection's column as a char index, dropping as many characters as there were wide glyphs
  before the selection (selecting “1pctl update password” yielded only “e password”). A
  char-to-column conversion (via unicode-width) makes copy WYSIWYG — anchoring on the
  second cell of a wide glyph still grabs the whole glyph — and find highlights (same root
  cause) now sit on grid columns so they line up after CJK.

- **macOS 欢迎页布局错位。** 欢迎页的标题、副标题、快速连接卡片在 macOS 上被拉开(标题与
  副标题间出现大空隙)。现在 Welcome 显式填满内容区、头部固定在顶部按自然高度排列,卡片填满
  其余空间。
  **macOS welcome-page layout spread apart.** The title, tagline and quick-connect card
  were spaced out on macOS (a large gap between the title and tagline). The Welcome view
  now explicitly fills the content area and the header is pinned to the top at its
  natural height, with the card filling the rest.

## [0.4.13] - 2026-06-21

### Fixed / 修复

- **堡垒机(JumpServer 等)密码登录“认证失败” (#86)。** 这类堡垒机默认只放行
  `keyboard-interactive` 认证、关闭 `password` 方法,旧版只尝试 `password`,因此直接
  “认证失败”——Xshell/MobaXterm/WindTerm 能登正是因为会自动回退。现在密码认证失败后会
  断开并重连一条全新连接,改用 `keyboard-interactive` 以密码应答服务器提示。注意:russh
  在一次失败的认证后无法在同一句柄上切换认证方法(会卡死),因此回退必须重连。已在真实的
  keyboard-interactive-only sshd 上验证登录成功。
  **Password login through bastions (JumpServer etc.) failed with “authentication
  failed” (#86).** Such bastions disable the `password` SSH method and only accept
  `keyboard-interactive`; the old code only tried `password`, so it failed outright —
  other clients get in because they fall back automatically. Now, on password-auth
  failure we disconnect and reconnect on a fresh handle, then authenticate via
  `keyboard-interactive`, answering each prompt with the password. (russh hangs if a
  second auth method is attempted on a handle whose first attempt already failed, so a
  reconnect is required.) Verified against a real keyboard-interactive-only sshd.

### Changed / 优化

- **设置·界面简约重做。** 右侧从竖排改为「分区 + 标签左·控件右」的紧凑布局(iOS 风
  开关、`[− 值 +]` 步进器、固定字号不随界面缩放放大,解决“字体过大”观感);仍为内嵌
  模态浮层,打开时遮罩吞鼠标 + 抢焦点吞键盘,禁止对主窗口的一切输入,卡片只能在窗口内拖动。
  **Redesigned Interface settings.** The right pane moves from stacked fields to a
  compact “section + label-left · control-right” layout (iOS-style switches,
  `[− value +]` steppers, fixed typography that ignores UI scale — fixing the
  “fonts too big” feel). Still an embedded modal overlay that blocks all input while
  open (veil swallows mouse, focus scope swallows keys); the card only drags within
  the window.

- **初始窗口放大到 1440×900。** 从 1200×760 提升到更舒适的默认尺寸,对齐同类客户端。
  **Larger default window, 1440×900.** Up from 1200×760, matching comparable clients.

- **Quieter startup logs.** Silenced fontdb's harmless "malformed font" warning for
  system fonts it can't parse but skips anyway (e.g. Windows' `mstmc.ttf`), and
  demoted the routine UI-font-selection line to `debug` — only an actual font-load
  failure still warns. `error.log` stays clean.
  **更安静的启动日志。** 屏蔽 fontdb 对无法解析(但会自动跳过)的系统字体发出的
  「malformed font」无害告警(如 Windows 的 `mstmc.ttf`),并把常规的界面字体选择日志
  降为 `debug`——只有真正的字体加载失败才会告警。`error.log` 保持干净。

### Added / 新增

- **侧栏可拖动调宽。** 在资源面板与主区之间加了可拖动分隔条,宽度可在 160–520px 间
  调节并持久化到配置(重启保留);折叠侧栏时分隔条自动隐藏,拖动期间禁用折叠动画以跟手。
  **Drag-resize the sidebar.** A draggable splitter sits between the resource panel and
  the main area; the width is adjustable within 160–520px and persisted to config
  (survives restart). The splitter hides when the sidebar is collapsed, and the
  collapse animation is disabled while dragging for 1:1 tracking.

- **进程监视独立窗口。** 进程监视从内嵌浮层提升为真正的独立 OS 窗口,可拖出主窗口、
  拖到第二块屏幕;无边框自绘标题栏 + 右下角缩放手柄,与主窗口实时共享同一份进程数据。
  **Detachable process-monitor window.** The process monitor is now a real top-level OS
  window that can be dragged outside the main window or onto a second monitor, with a
  frameless custom titlebar and a bottom-right resize grip; it shares one live process
  model with the main window.

- **Group quick commands, collapsible (#55).** Quick commands now take an optional
  group/folder name. Leaving it empty drops the command into the implicit
  "default" group. In the command-bar popup each group shows a header that can be
  clicked to collapse/expand it — same behaviour as the welcome page's quick-connect
  session groups. The manage dialog gained a "Group (optional)" field and shows the
  grouping.
  **快捷命令支持分组、可收起 (#55)。** 快捷命令新增可选的分组名,留空则归入隐式的
  「default」分组。命令栏弹窗里每个分组带标题,点击即可收起/展开——和欢迎页快速连接的
  会话分组体验一致。管理对话框新增「分组（可选）」输入框并按分组展示。

- **Full quick-command management, mirroring the session panel (#55).** Right-click
  a command — in the command-bar popup or the manage dialog — for Edit / Duplicate /
  Delete / Move to group, and right-click a group header for Rename / Delete (empty) /
  New group; the manage dialog also has a "+ New group" button. Same right-click
  model as the welcome page's quick-connect sessions. Groups start **collapsed** by
  default, and empty groups persist so you can pre-create folders.
  **快捷命令完整管理,对齐会话面板 (#55)。** 在命令栏弹窗或管理对话框里右键命令(编辑、
  复制、删除、移动到分组),右键分组标题(重命名、删除空分组、新建分组),管理对话框另有
  「+ 新建分组」按钮——与欢迎页快速连接会话的右键体验一致。分组**默认收起**,空分组会被
  保留以便预先建好文件夹。

## [0.4.12] - 2026-06-20

### Fixed / 修复

- **macOS 26 blank text — switch the default CJK UI font to one femtovg can render
  (#129, #108).** Root cause finally pinned: on some macOS 26 machines femtovg
  cannot rasterize the *modern* system CJK fonts (PingFang SC, Hiragino) — fontdb
  finds them but every glyph comes out blank — while the older Heiti/STHeiti/Songti
  faces render perfectly (verified per-font on an M2 / macOS 26). It was never the
  renderer (0.4.11's femtovg revert alone didn't help) nor font *loading* (fontdb
  loaded 900+ faces). The UI now prefers the reliably-rendering "Heiti SC" (a clean
  sans-serif that ships on every macOS), with STHeiti/Songti as further fallbacks
  and the embedded "Meatshell Mono" as a last resort so the window is never blank.
  A `MEATSHELL_UI_FONT="<family>"` env var can force any family without a rebuild.
  **修复 macOS 26 文字全白——默认中文界面字体改用 femtovg 能渲染的字体 (#129, #108)。**
  根因最终定位:部分 macOS 26 机器上 femtovg 无法栅格化*新版*系统中文字体(PingFang
  SC、Hiragino)——fontdb 能找到它们,但每个字形都画成空白;而老字体
  Heiti/STHeiti/Songti 渲染完全正常(已在 M2 / macOS 26 上逐字体实测)。既不是渲染器
  (0.4.11 单独退回 femtovg 没用),也不是字体*加载*(fontdb 加载了 900+ 个 face)。
  界面现在优先用稳定渲染的「Heiti SC」(所有 macOS 自带的干净黑体),STHeiti/Songti
  作为后备,内置「Meatshell Mono」兜底,确保窗口永不全白。可用环境变量
  `MEATSHELL_UI_FONT="<字体名>"` 免重编强制指定任意字体。

## [0.4.11] - 2026-06-20

### Fixed / 修复

- **macOS text-invisible regression — renderer no longer force-switched (#129, #108).**
  0.4.10 force-set the Skia renderer on macOS to work around femtovg failing to
  render text on macOS 26 (#108). That shipped unverified and broke a *different*
  set of Macs (Apple Silicon, macOS 26.5): Skia could not resolve the "PingFang SC"
  UI font, so all text vanished there instead (icons survived because they use an
  embedded font). The default now stays femtovg (known-good for the majority);
  Skia is still compiled in on macOS and can be opted into at launch with
  `SLINT_BACKEND=winit-skia` for machines where femtovg fails.
  **修复 macOS 文本全部消失的回退问题——不再强制切换渲染器 (#129, #108)。** 0.4.10 为
  绕过 macOS 26 上 femtovg 取字失败(#108),在 macOS 强制改用 Skia 渲染器;该改动
  未经真机验证就发布,反而弄坏了另一批 Mac(Apple Silicon / macOS 26.5):Skia 无法
  解析「PingFang SC」界面字体,导致这些机器上文字全部消失(图标因使用内嵌字体而正常)。
  现默认改回 femtovg(对绝大多数机器正常);macOS 仍编译 Skia,femtovg 失效的机器可在
  启动时用 `SLINT_BACKEND=winit-skia` 手动启用。

### Added / 新增

- **Cancel an in-progress upload, with remote cleanup (#100).** Uploads can now be
  cancelled like downloads; cancelling removes the half-written file on the remote
  so no partial junk is left behind.
  **上传也支持取消并清理远端半成品 (#100)。** 上传可像下载一样取消;取消会删除远端已
  写入的半成品文件,服务端不留垃圾。

- **Sponsor / donation link in the README.** Added a WeChat sponsor QR for anyone
  who'd like to support development.
  **README 增加赞助/捐赠入口。** 加入微信赞助二维码,欢迎支持项目开发。

### Changed / 优化

- **Silenced ICU4X segmentation-data log noise.** Suppressed the spurious ICU4X
  data-error warnings so they no longer clutter the log / error.log.
  **屏蔽 ICU4X 段落数据噪音日志。** 抑制无意义的 ICU4X data-error 警告,不再污染日志
  与 error.log。

## [0.4.10] - 2026-06-19

### Added / 新增

- **SFTP multi-select with one-archive download (#100).** Check multiple files in
  the SFTP panel and download them together: the selection is packed into a single
  `tar` on the remote (named after the first item, e.g. `11等文件.tar`), pulled in
  one transfer, then the temp is removed. Any download action (right-click, row,
  toolbar) packs the whole checked set when 2+ are checked; a single selection
  downloads as a plain file. Batch delete is also supported, and an empty folder
  is reported instead of creating an empty local directory.
  **SFTP 文件多选 + 打包下载 (#100)。** 在 SFTP 面板勾选多个文件即可一起下载:选中
  项在远端打包成单个 `tar`(以第一个文件命名,如 `11等文件.tar`),一次性下载后删除
  临时包。勾选 ≥2 项时,任意下载动作(右键/行内/工具栏)都打包整组;单选则按普通
  文件下载。同时支持批量删除;下载空文件夹会给出提示而非创建空目录。

- **Cancel an in-progress transfer (#100).** Each transfer row shows a cancel
  button while active or preparing; cancelling removes the partial local file and,
  for archive downloads, the remote temp archive — no junk left on either side.
  **可取消进行中的传输 (#100)。** 传输记录每行在下载中/准备中时显示取消按钮;取消会
  删除本地半成品文件,打包下载还会删除远端临时包,本地与服务端都不留垃圾。

- **Name port-forward rules (#100).** Port-forward rules can be given an optional
  name so they're easy to tell apart in the list.
  **端口转发规则可命名 (#100)。** 转发规则可设置可选名称,便于在列表中区分。

- **Global UI scale setting (#100 #117 #118).** A scale control in Interface
  settings zooms the whole UI (fonts, spacing, radii) from 80% to 200%.
  **界面整体缩放设置 (#100 #117 #118)。** 界面设置新增缩放控件,可将整个界面(字体、
  间距、圆角)从 80% 到 200% 缩放。

### Changed / 优化

- **Much faster downloads (#100).** Downloads now use a dedicated, pipelined SFTP
  channel that keeps many READ requests in flight at once (like uploads already
  did), hiding round-trip latency — large files and archive bundles download
  noticeably faster.
  **下载大幅提速 (#100)。** 下载改用专用、流水线化的 SFTP 通道,多个读请求并发在途
  (与上传一致),掩盖往返延迟 —— 大文件和打包包下载明显更快。

- **Switch directories during transfers.** SFTP transfers run on their own task,
  so listing and changing directories stays responsive while files move.
  **传输时仍可切换目录。** SFTP 传输在独立任务上运行,文件传输期间列目录、切换目录
  依然流畅。

### Fixed / 修复

- **macOS 26 (Tahoe): all UI text invisible (#108).** The default femtovg renderer
  failed CoreText font lookup on macOS 26, blanking every glyph including the
  embedded mono font. macOS now uses the Skia renderer (Windows/Linux unchanged).
  **macOS 26 (Tahoe) 界面文本全部消失 (#108)。** 默认 femtovg 渲染器在 macOS 26 上
  取字失败,所有文字(含内嵌等宽字体)消失。macOS 现改用 Skia 渲染器(Windows/Linux
  不变)。

- **Welcome session list now scrolls (#116).** When there are more sessions than
  fit, the welcome screen's session list scrolls instead of clipping.
  **欢迎页会话列表可滚动 (#116)。** 会话过多时,欢迎页的会话列表可滚动,不再被裁切。

## [0.4.9] - 2026-06-19

### Added / 新增

- **Searchable command-history dropdown (#101).** The command-history list is now
  filterable — type in the search box to narrow entries instantly, then click or
  press Enter to run the match.
  **命令历史下拉支持搜索 (#101)。** 历史列表新增搜索框,输入关键字即可实时过滤,
  点击或回车直接执行匹配项。

- **Readline keys in the command box + shortcuts reference (#103).** The command
  box now honours common readline bindings (Ctrl+A/E/K/U/W, Alt+B/F/D/Backspace,
  etc.) for fast inline editing; a keyboard-shortcuts reference panel is also
  added so users can discover available bindings at a glance.
  **命令输入框支持 Readline 快捷键 + 快捷键参考 (#103)。** 命令框现在支持常见
  readline 绑定(Ctrl+A/E/K/U/W、Alt+B/F/D/Backspace 等)进行快速行内编辑;
  另加快捷键参考面板,方便用户一览可用组合键。

- **Scroll arrows when tabs overflow (#122).** When open tabs exceed the tab bar
  width, left/right arrow buttons appear so users can scroll through the hidden
  tabs instead of losing access to them.
  **标签溢出时显示滚动箭头 (#122)。** 当打开的标签超出标签栏宽度时,左右箭头
  按钮出现,可滚动查看被遮挡的标签。

- **Slim scrollbar for the terminal output area (#103).** The terminal's vertical
  scrollbar is now a thin, auto-hiding overlay that doesn't eat into the column
  count, giving more screen real estate to the actual output.
  **终端输出区窄滚动条 (#103)。** 终端纵向滚动条改为细窄的自动隐藏覆盖层,
  不再占用列数,把更多屏幕空间留给实际输出。

### Fixed / 修复

- **Preserve the MOTD/banner when hiding the injected setup line (#98).** The
  previous approach stripped too aggressively and could swallow the server's
  MOTD/banner that arrives before the shell prompt; the matcher now only discards
  the single injected line, leaving the banner intact.
  **隐藏注入设置行时保留 MOTD/横幅 (#98)。** 之前的做法剥离过度,会把 shell 提示符
  之前到达的服务器 MOTD/横幅一并吞掉;现在匹配器仅丢弃注入的那一行,横幅原样保留。

- **Reserve space for toolbar icons + scroll overflowing tabs (#122).** The tab
  bar now leaves a right margin so the last tab's close button isn't hidden
  behind the toolbar icons; tabs that still overflow are scrollable.
  **为工具栏图标预留空间 + 溢出标签可滚动 (#122)。** 标签栏右侧留出余量,
  最后一个标签的关闭按钮不再被工具栏图标遮挡;仍然溢出的标签可滚动查看。

## [0.4.8] - 2026-06-18

### Added / 新增

- **Immersive frameless title bar.** On Windows/Linux the app draws its own
  themed title bar (app icon + name, minimize/maximize/close, draggable to move,
  double-click to maximize, edge/corner resize) instead of the OS chrome — so the
  top follows the light/dark theme instead of staying a mismatched native bar.
  macOS keeps its native decorations. (#119)
  **沉浸式无边框标题栏。** Windows/Linux 下自绘主题色标题栏(应用图标+名称、
  最小化/最大化/关闭、拖动移动、双击最大化、边角缩放),不再使用系统标题栏,顶部
  跟随明暗主题;macOS 保留原生标题栏。

### Fixed / 修复

- **htop/btop box-drawing and braille no longer render as tofu** on machines
  without Cascadia Mono installed (e.g. Win11 Home). The embedded font is now a
  uniquely-named family ("Meatshell Mono") so the OS can't substitute a
  glyph-poor fallback for it. (#114)
  **htop/btop 的线框和盲文字符不再显示为方块**(在未安装 Cascadia Mono 的机器上,
  如 Win11 家庭版)。内嵌字体改用独一无二的族名「Meatshell Mono」,系统无法再用
  缺字形的字体顶替它。
- **The injected setup line no longer leaks to the terminal on connect**, even
  when it wraps across the terminal width. Output is buffered until the hook's
  OSC sequence arrives, then everything up to it is discarded. (#98)
  **连接后不再出现注入的设置命令**,即使它按终端宽度换行也能正确隐藏。
- **Smooth scrollback across the live/scrolled boundary.** After shrinking then
  restoring the terminal (e.g. dragging the SFTP panel over it and back),
  scrolling back through history no longer jumps near the bottom. (#119)
  **回滚历史在实时/滚动边界处平滑。** 把 SFTP 面板拉上来盖住终端再放下后,往回翻
  历史时接近底部不再跳。
- **Fast drag-selection in the terminal works again.** A quick drag is no longer
  stolen by the Flickable, so selecting text by dragging fast still selects. (#119)
  **终端里快速拖动选择恢复正常。** 快速拖动不再被滚动容器抢走,快速拖选也能选中。
- **The Interface dialog's close button can't be dragged off-screen.** Its drag
  is clamped inside the window, so the modal dialog can no longer become
  unclosable. (#119)
  **「界面」设置对话框的关闭按钮不会被拖出屏幕。** 拖动被限制在窗口内,模态对话框
  不会再变得无法关闭。

## [0.4.7] - 2026-06-16

### Added / 新增

- **Host-key verification with a first-connect confirmation dialog.** On first
  contact a dialog shows the host, key type and SHA256 fingerprint; the key is
  remembered (a known_hosts file beside sessions.json) only after you trust it.
  A later key that differs is flagged as a possible MITM and needs re-confirming.
  Replaces the previous "accept any key" behaviour. (#109)
  **主机密钥校验 + 首次连接确认弹窗。** 首次连接会弹窗显示主机、密钥类型和 SHA256
  指纹,确认信任后才记住(known_hosts 文件,与 sessions.json 同目录);之后密钥若
  变化会作为疑似中间人攻击提示并要求重新确认。取代了原先「接受任意密钥」的行为。
- **Quick-connect login, Xshell-style.** New SSH/Telnet sessions now require a
  host. The username no longer defaults to `root`; if a session is missing its
  username and/or (password-auth) password, you're prompted for them on connect,
  with an optional "remember". Auto-naming uses `user@host`, or just the host
  when no username is given. (#110)
  **类 Xshell 的快速连接登录。** 新建 SSH/Telnet 会话需填主机;用户名不再默认
  `root`;会话缺用户名 和/或(密码认证)密码时,连接时弹窗补充,可勾选「记住」。
  自动命名用 `user@host`,无用户名时仅用主机名。
- **Commands typed in the terminal now join the command history.** Captured via
  the shell integration hook (bash/zsh), so the command box and ↑/↓ recall
  include what you ran in the terminal — passwords typed at prompts are never
  captured. (#113)
  **终端里直接敲的命令现在也进命令历史。** 通过 shell 集成钩子(bash/zsh)捕获,
  命令栏和 ↑/↓ 回溯都会包含;在提示符处输入的密码不会被捕获。

### Changed / 变更

- **Command history is de-duplicated, most-recent last.** Re-running a command
  moves it to the end instead of leaving duplicates; existing history is cleaned
  up on load. (#113)
  **命令历史全局去重,最近使用排在最后。** 重复执行只会把命令移到末尾而不再留重复
  项;已有历史在加载时清理一次。

### Fixed / 修复

- **The injected prompt-setup line no longer leaks to the terminal on connect.**
  When the echoed setup line was split across packets the matcher missed it,
  showing `test -z "$FISH_VERSION" && eval '…'`; output is now buffered until the
  line is complete so it's reliably stripped however it's chunked. (#98)
  **连接后不再出现注入的设置命令。** 该回显行被分包拆开时旧逻辑匹配不到,会显示
  `test -z "$FISH_VERSION" && eval '…'`;现在缓冲到该行完整再剥离,无论如何分块都能隐藏。
- **ZMODEM `sz a b c` now receives every file**, not just the first — ZEOF ends a
  file, not the session. (#109)
  **ZMODEM `sz a b c` 现在会接收每个文件**,而不只是第一个(ZEOF 表示单个文件结束,
  而非整个会话结束)。
- **A denied directory listing is handled gracefully.** Instead of spinning
  forever on a permission error, the panel stops loading and shows a clear
  "permission denied" message while keeping the current view. (#112)
  **目录无权限时优雅处理。** 不再卡在加载转圈,面板会停止加载并明确提示「权限不足」,
  同时保留当前视图。
- **IPv6 bind addresses are bracketed** for `-L`/`-D` port forwards
  (`[::1]:8080`). (#109/#105)
  **端口转发的 IPv6 绑定地址加方括号**(`[::1]:8080`),`-L`/`-D` 现在可用。

## [0.4.6] - 2026-06-14

### Fixed / 修复

- **Session-sync upload now works for drag-and-drop too.** Dropping a file onto
  the SFTP panel used a separate code path that skipped the session-sync mirror;
  now both the upload button and drag-and-drop mirror the file to every other
  online session, each into its own current SFTP directory. (Removed the
  temporary upload diagnostics added in 0.4.5.)
  **会话同步上传现在对「拖拽」也生效。** 拖文件到 SFTP 面板走的是另一条代码路径,
  之前漏掉了会话同步;现在上传按钮和拖拽都会把文件同步到其他在线会话(各进各自
  当前目录)。(移除了 0.4.5 加的临时上传诊断日志。)

## [0.4.5] - 2026-06-14

### Fixed / 修复

- **Session-sync upload now targets each session's own current directory.**
  Uploading from one session no longer reuses that session's path for the others
  (which failed when paths differed, e.g. /home/jeff vs /home/root); each session
  receives the file in its own current SFTP directory. (Includes temporary
  diagnostics to nail down a remaining report.)
  **会话同步上传改为各会话用自己的当前目录。** 从某会话上传不再把它的路径套用到
  其他会话(路径不同就会失败,如 /home/jeff 与 /home/root);每个会话都收到文件到
  它自己当前的 SFTP 目录。(含临时诊断日志以定位残留问题。)

## [0.4.4] - 2026-06-14

### Added / 新增

- **Session sync / broadcast input.** A new ⟳ toggle in the top-right bar
  mirrors keystrokes typed in any terminal to every online session
  (Xshell-style). Off by default, runtime-only. Settings → Session sync also
  adds "Sync file uploads during session sync": an upload is mirrored to the
  same path on each session (or that session's current SFTP dir if the path
  doesn't exist there).
  **会话同步 / 广播输入。** 右上角新增 ⟳ 开关,把任意终端里敲的键同步到所有在线
  会话(Xshell 风格);默认关闭、仅本次运行有效。设置 → 会话同步 还有「会话同步时
  文件上传同步」:上传会同步到各会话的相同路径(该路径不存在则用该会话当前 SFTP
  目录)。

- **Tooltips on the top-bar icons** (theme / download / settings / session sync).
  **右上角图标悬停提示**(切换主题 / 下载 / 设置 / 会话同步)。

### Fixed / 修复

- **Light-mode dialogs.** Inputs and buttons in the group / rename / quick-command
  dialogs no longer blend into the background under the light theme — Slint's
  std-widget palette now follows the app theme.
  **浅色模式对话框。** 分组 / 重命名 / 快捷命令等对话框里的输入框和按钮在浅色主题
  下不再与背景融为一体——std-widget 调色板现在跟随应用主题。

- **Empty session groups** now show a collapse chevron and can be expanded /
  collapsed, lining up with non-empty groups.
  **空会话分组** 现在也显示折叠箭头、可展开 / 收起,与非空分组对齐。

## [0.4.3] - 2026-06-14

### Fixed / 修复

- **Wide CJK glyphs are grid-aligned in the terminal.** With a Chinese path, the
  trailing `/` after `ll`, the cursor after `cd`, and the prompt `$` no longer
  overlap or drift away from the last CJK character — each wide character now
  occupies exactly its two terminal cells.
  **终端里的中文(宽字符)对齐到网格。** 中文路径下,`ll` 后目录名的 `/`、`cd`
  之后的光标、提示符 `$` 不再与中文末字重叠或拉开很远——每个宽字符现在正好
  占它的两个终端格。

## [0.4.1] - 2026-06-14

### Added / 新增

- **Run / copy / delete actions on command history (#96).** Each entry in the
  command-history dropdown now has run (▶), copy (⧉) and delete (🗑) buttons —
  run executes it immediately, copy puts it on the clipboard, delete removes it.
  **命令历史的运行 / 复制 / 删除 (#96)。** 历史下拉里每条记录新增 ▶ 运行、
  ⧉ 复制、🗑 删除按钮——运行即时执行,复制到剪贴板,删除移除该条。

- **Default-collapse settings for the sidebars (#78).** Settings → Interface →
  Sidebars adds two checkboxes to collapse the left resource panel and the bottom
  SFTP panel on startup — handy on low-spec jump hosts.
  **侧栏默认收起设置 (#78)。** 设置 → 界面 → 侧栏 新增两个复选框,可在启动时
  收起左侧资源面板和底部 SFTP 面板——适合低配跳板机。

## [0.4.0] - 2026-06-14

### Added / 新增

- **SSH port forwarding / tunnels (#56).** Per-session tunnels configured in the
  session dialog's Advanced section: local (-L), remote (-R) and dynamic
  (-D / SOCKS5). They auto-establish on connect and tear down on disconnect.
  **SSH 端口转发 / 隧道 (#56)。** 在会话对话框「高级」里按会话配置:本地 -L、
  远程 -R、动态 -D（SOCKS5）。连接时自动建立,断开时拆除。

- **Quick commands, command box & history (#55).** A command bar below the
  terminal: save named commands and click to run them, type into a command box
  (with an "all sessions" broadcast toggle), and recall history with ↑/↓.
  **快捷命令、命令输入框与历史 (#55)。** 终端下方的命令栏:保存命名命令点击即发、
  命令输入框（含「所有会话」群发开关）、↑/↓ 回溯历史。

- **Remote process monitor (#23).** The server-resource panel gains a "Processes"
  button that opens a read-only table (PID / user / CPU% / MEM% / command), sorted
  by CPU and refreshed live.
  **远端进程监控 (#23)。** 服务器资源面板新增「进程」按钮,打开只读进程表
  （PID / 用户 / CPU% / 内存% / 命令）,按 CPU 排序、实时刷新。

- **Encrypted private keys (#90).** Key auth now accepts a passphrase for
  encrypted private keys.
  **加密私钥 (#90)。** 私钥认证支持为加密私钥输入密码短语。

### Fixed / 修复

- **CJK rendering (#54).** Chinese (especially isolated punctuation like 、：（）)
  no longer renders as tofu in editable inputs or the terminal — editable fields
  and the window now use a CJK-capable font, and CJK terminal spans fall back
  correctly.
  **中文渲染 (#54)。** 输入框和终端里的中文（尤其「、：（）」这类孤立标点）不再
  显示为方块——可编辑控件与窗口改用支持 CJK 的字体,终端的 CJK 片段也正确回退。

- **SFTP cd-follow under zsh (#91).** The SFTP panel now follows `cd` under zsh
  (and other shells), not just bash — the cwd notification is registered via the
  shell's proper hook instead of bash's `PROMPT_COMMAND` only.
  **zsh 下 SFTP 跟随 cd (#91)。** SFTP 面板现在在 zsh（及其它 shell）下也能跟随
  `cd`,不再只支持 bash——按各 shell 正确的钩子注册 cwd 通知。

- **Compact, scrollable session dialog.** Proxy and port-forwarding settings are
  collapsed under an "Advanced" toggle, and the dialog scrolls instead of being
  clipped when it would exceed the window.
  **会话对话框更紧凑、可滚动。** 代理与端口转发收进「高级」折叠;对话框超出窗口
  时内部滚动而非被截断。

## [0.3.8] - 2026-06-12

### Added / 新增

- **Confirm before closing when there are active sessions (#88).** Double-clicking
  the title-bar icon (or X / Alt+F4) no longer silently drops live sessions — a
  confirm dialog appears; with no sessions the window closes as before.
  **有活动会话时关闭前先确认 (#88)。** 双击标题栏图标(或点 X / Alt+F4)不再静默
  断开正在进行的会话——会弹出确认框;没有会话时则照旧直接关闭。

- **"Always ask where to save" download option (#87).** Settings → Interface →
  Download adds a checkbox (default off); when on, every download prompts for the
  folder instead of using the preset.
  **「总是询问保存去何处」下载选项 (#87)。** 设置 → 界面 → 下载 新增复选框
  (默认关闭);勾选后每次下载都询问保存位置,而非直接用预设目录。

- **The transfers popup opens automatically when a download starts**, so progress
  is visible without opening it by hand.
  **下载开始时自动弹出传输面板**,无需手动打开即可看到进度。

- **Capped diagnostic log file (groundwork for #86).** Writes to
  `<config_dir>/error.log` at WARN and above — a single file capped at 5 MiB that
  auto-overwrites when full — so users can share what went wrong (e.g. a bastion
  disconnect reason) without setting RUST_LOG.
  **容量受限的诊断日志文件(为 #86 铺路)。** 写入 `<配置目录>/error.log`
  (WARN 及以上)——单文件、上限 5 MiB、满了自动覆盖——用户无需设置 RUST_LOG 即可
  把出错信息(如堡垒机断开原因)发来。

### Fixed / 修复

- **Settings checkboxes now persist visually after reopening the dialog (#87).**
  "Always ask where to save" and "SFTP follows cd" used a one-way binding, so
  reopening the settings dialog (without restarting) showed the stale state even
  though the value was saved; switched to a two-way binding.
  **设置里的复选框重新打开对话框后状态保持 (#87)。** 「总是询问保存去何处」和
  「SFTP 跟随 cd」原用单向绑定,不重启 app 时重开设置对话框会显示旧状态(尽管值
  已保存);改为双向绑定。

## [0.3.7] - 2026-06-12

### Added / 新增

- **Right-click anywhere in the SFTP file list (#84).** The list fills the panel
  height, so right-clicking the whitespace below the items works too; item
  actions grey out when nothing was hit, leaving new folder / new file / refresh.
  **SFTP 文件列表任意处可右键 (#84)。** 列表填满面板高度,条目下方空白也能右键;
  未点中条目时,条目相关操作置灰,仅保留 新建文件夹 / 新建文件 / 刷新。

- **Visual permissions dialog (#84).** Permissions opens a checkbox matrix
  (Owner/Group/Other × Read/Write/Execute) prefilled from the file's current
  mode, instead of typing an octal string.
  **可视化权限对话框 (#84)。** 「权限」打开勾选矩阵(所有者/组/其他 × 读取/写入/
  执行),按文件当前权限预填,不再手输八进制。

- **Open / Edit externally (#81).** New SFTP context-menu items hand the file to
  the OS default app (e.g. VS Code) for syntax highlighting / large files; edit
  mode watches the temp copy and re-uploads on change.
  **外部程序查看 / 编辑 (#81)。** SFTP 右键新增菜单项,把文件交给系统默认程序
  (如 VS Code)打开以获得语法高亮 / 处理大文件;编辑模式监听临时副本并自动重传。

- **Line numbers in the built-in editor (#81).**
  **内置编辑器加行号 (#81)。**

- **Upload a whole folder from the Upload button (#85).** The button now offers
  "Upload file" (multi-select) / "Upload folder".
  **上传按钮支持整个文件夹 (#85)。** 现在提供「上传文件」(可多选) /「上传文件夹」。

- **Linux ARM64 release build (#82)** and **AUR packaging scaffolding (#61).**
  **Linux ARM64 发布构建 (#82)** 与 **AUR 打包脚手架 (#61)。**

### Changed / 变更

- **Downloads default to the user's Downloads folder (#85)** instead of prompting
  every time; the settings button reads "Choose save path".
  **下载目录默认设为用户的「下载」文件夹 (#85)**,不再每次询问;设置按钮文案改为
  「选择保存路径」。

### Fixed / 修复

- **No more error under fish (#71).** The OSC 7 prompt injection is guarded with
  `test -z "$FISH_VERSION"`, so it's a no-op under fish (which emits OSC 7 on its
  own, keeping cd-follow working) and unchanged under bash/zsh/sh.
  **fish 下不再报错 (#71)。** OSC 7 提示符注入加了 `test -z "$FISH_VERSION"` 守卫,
  在 fish 下为空操作(fish 自带 OSC 7,cd 跟随照常),bash/zsh/sh 行为不变。

## [0.3.5] - 2026-06-12
- 我和claude都快冒烟了，不想写，让我摆烂一会吧。Claude and I are both about to explode with frustration. We don't want to write anymore. Let me just laze around for a while.

## [0.3.3] - 2026-06-11

### Added / 新增

- **In-app new-version notification (#48).** On startup a background thread
  checks the GitHub releases API; if a newer version exists, a dismissible
  top-centre banner offers a Download button (opens the release page). Purely
  informational — the app keeps working on the current version, never forced.
  **应用内新版本通知 (#48)。** 启动时后台线程查询 GitHub releases API,若有更
  新版本则在顶部居中显示一个可关闭的横幅,带"下载"按钮(打开 release 页)。纯
  提示性质——应用照常在当前版本运行,绝不强制更新。

- **Editable SFTP path bar with copy & paste-to-jump (#54).** The path bar is
  now an input: type or paste a path and press Enter to jump there, plus a copy
  button and a paste-and-jump button.
  **可编辑的 SFTP 路径栏,支持复制和粘贴跳转 (#54)。** 路径栏现在是输入框:输入
  或粘贴路径后回车即跳转,另有复制按钮和粘贴跳转按钮。

### Fixed / 修复

- **SFTP panel no longer gets stuck "loading" after manual navigation (#59).**
  The panel only follows a real cd now (cwd actually changed), not the OSC 7 that
  every prompt re-emits — so manual browsing isn't overridden and a later cd
  reloads correctly instead of hanging.
  **SFTP 面板手动导航后不再卡"加载中" (#59)。** 面板现在只跟随真正的 cd(cwd 确
  实变化),而非每个命令提示符都重发的 OSC 7——手动浏览不被覆盖,之后的 cd 也能
  正确重新加载而非卡住。

- **SFTP path bar renders Chinese instead of tofu (#54).** The embedded Cascadia
  Mono has no CJK glyphs and native TextInput doesn't glyph-fallback; editable
  inputs now use a CJK-capable system font.
  **SFTP 路径栏正常显示中文,不再是豆腐块 (#54)。** 嵌入的 Cascadia Mono 没有
  CJK 字形,而原生 TextInput 不做字形回退;可编辑输入现改用含 CJK 的系统字体。

## [0.3.2] - 2026-06-11

### Added / 新增

- **MSI installer for Windows (best-effort).** Built by cargo-wix with a
  WixUI_InstallDir wizard, so you can change the install location during setup.
  **Windows MSI 安装包(尽力而为)。** 由 cargo-wix 构建,带 WixUI_InstallDir
  向导,安装时可更改安装位置。

- **Explicit session folders (#41).** Groups are now first-class: create / rename
  / delete them, keep empty folders, and right-click a group header to manage it.
  Right-click a session to "move to" any group (incl. empty ones).
  **显式会话文件夹 (#41)。** 分组成为一等公民:可新建 / 重命名 / 删除,可保留空
  文件夹,右键分组标题进行管理;右键会话可"移动到"任意分组(含空文件夹)。

### Changed / 变更

- **Interface settings dialog** is now draggable (by its title bar), truly modal
  (background click no longer closes it), and its font controls no longer span
  the full pane.
  **「界面」设置对话框**现在可拖动(拖标题栏)、真模态(点背景不再关闭),字体控件
  也不再占满整个面板。

- **Session right-click menu reordered:** Edit / Duplicate / Delete above the
  divider, the "move to group" list below it with a header hint.
  **会话右键菜单重排:** 编辑 / 复制副本 / 删除在分割线上方,"移动到分组"列表带
  提示在下方。

### Fixed / 修复

- **Wide (CJK) characters no longer misalign the cursor (#60).** A wide glyph's
  blank continuation cell was being filled with a space, pushing the line and
  cursor one cell right per character; it now emits nothing.
  **宽(CJK)字符不再导致光标错位 (#60)。** 宽字形的空白延续格此前被补了空格,
  每个字符把行和光标右推一格;现在延续格不输出任何内容。

- **Download & settings popups close on click-outside.** A full-window backdrop
  under each popup closes it when you click outside.
  **下载/设置弹窗点击外部即关闭。** 每个弹窗下方铺一层全窗背景,点击外部即关闭。

- **Disk tooltip clears when the pointer leaves the panel**, and the OSC 7
  shell-integration command no longer leaves an extra blank prompt on connect.
  **磁盘 tooltip 在指针离开面板时消失**,OSC 7 shell 集成命令也不再在连接时留下
  多余的空提示符。

## [0.3.1] - 2026-06-10

### Security / 安全

- **Restrict sessions.json to owner-only on Unix (#34).** The config file holds
  (encrypted) credentials, so it is now written with mode 0600 — like
  secret.key — and other local accounts can't read it. Windows %APPDATA% is
  already owner-restricted by default ACLs.
  **将 sessions.json 限制为仅属主可读(Unix)(#34)。** 配置文件含(加密的)凭据,
  现在以 0600 权限写入(与 secret.key 一致),其它本地账户无法读取。Windows 的
  %APPDATA% 默认 ACL 已限制为属主。

### Build / 构建

- **Build macos-x86_64 by cross-compiling on Apple Silicon runners.** The
  dedicated Intel (macos-13) runners queue for ages and often time out, so the
  x86_64 Mac binary is now cross-compiled on a plentiful macos-14 runner.
  **在 Apple Silicon runner 上交叉编译 macos-x86_64。** 专用 Intel(macos-13)
  runner 排队极久且常超时,x86_64 Mac 二进制改为在充足的 macos-14 runner 上
  交叉编译。

## [0.3.0] - 2026-06-10

### Added / 新增

- **Interface settings — terminal font & size.** The gear menu's new "Interface"
  item opens a modal dialog (27% nav / 73% content) whose Font page lets you pick
  from the system's installed monospace fonts and set the size (8–32 px) with a
  live preview. Both apply immediately (cell size / cols / rows re-derive) and
  persist.
  **「界面」设置 —— 终端字体与字号。** 齿轮菜单新增「界面」项,打开模态对话框
  (27% 导航 / 73% 内容),「字体」页可从系统已安装的等宽字体中选择并设置字号
  (8–32 px),带实时预览。两者即时生效(cell 尺寸 / 列 / 行重新推导)并持久化。

- **Session folders / groups (#41).** Each session can belong to an optional
  group; Quick Connect shows folder headings (sorted; ungrouped under "default")
  that collapse when clicked. Right-click a session to move it to another group
  or duplicate it; right-click a group header to create a new group.
  **会话文件夹 / 分组 (#41)。** 每个会话可归入可选分组;「快速连接」按分组显示
  文件夹标题(排序;未分组归入「default」),点击标题可折叠。右键会话可移动到其它
  分组或复制副本;右键分组标题可新建分组。

- **Recursive SFTP folder transfer (#50).** Upload, download and delete whole
  directory trees: drag a folder onto the panel to upload, right-click a folder
  to download, and delete now removes non-empty directories too.
  **SFTP 文件夹递归传输 (#50)。** 可上传、下载、删除整个目录树:把文件夹拖到面板
  上传,右键文件夹下载,删除现在也能删非空目录。

- **Collapsible panels (#41).** Both the left sidebar and the SFTP panel can be
  minimized to reclaim screen space.
  **可折叠面板 (#41)。** 左侧栏与 SFTP 面板都可最小化以腾出屏幕空间。

- **Export / import connections (#46).** New "Export connections" / "Import
  connections" in the settings menu to migrate sessions between machines. The
  exported JSON keeps host/user/port in plaintext and obfuscates only the
  password with a built-in key, so it opens on any machine; key-auth sessions
  export the key path. Imports skip duplicates (host+user+port+kind).
  **导出 / 导入连接 (#46)。** 设置菜单新增「导出连接」「导入连接」,用于在多台
  机器间迁移会话。导出的 JSON 中 host/user/port 为明文,仅密码用内置 key 混淆,
  因此在任意机器都能打开;密钥认证的会话导出私钥路径。导入会跳过重复
  (host+user+port+kind)。

- **Pick SOCKS5 or HTTP proxy type in the session dialog (#46).** The proxy
  field is now a None / SOCKS5 / HTTP selector plus a `host:port` input. HTTP
  CONNECT was already supported by the backend but wasn't selectable in the UI.
  The stored proxy URL format is unchanged.
  **会话对话框选择 SOCKS5 或 HTTP 代理类型 (#46)。** 代理项改为 不使用 / SOCKS5 /
  HTTP 选择器加 `host:port` 输入框。HTTP CONNECT 后端早已支持,只是 UI 无法选择。
  存储的代理 URL 格式不变。

- **Confirmation prompt before deleting a remote file (#28).** SFTP delete is
  irreversible (there is no trash), so the context-menu *Delete* now asks for
  confirmation — showing the full path — before removing anything; a misclick
  no longer silently destroys a file.
  **删除远程文件前先确认 (#28)。** SFTP 删除不可撤销(没有回收站),右键菜单的
  「删除」现在会先弹出确认框(显示完整路径)再执行,误点不会再悄悄删掉文件。

- **Serial port sessions (#14, #17).** New session type for connecting to
  switches, routers and embedded devices over a serial console. Pick
  **Serial** in the session dialog and set the port (`COM3`, `/dev/ttyUSB0`),
  baud rate, data/stop bits, parity and flow control. The serial line reuses
  the full terminal pipeline (output, input, scrollback, copy/paste); SFTP and
  the resource monitor are not applicable and are hidden.
  **串口会话 (#14, #17)。** 新增串口会话类型,用于通过串口控制台连接交换机、
  路由器和嵌入式设备。在会话对话框选择 **串口**,填写串口号(`COM3`、
  `/dev/ttyUSB0`)、波特率、数据/停止位、校验位和流控。串口复用完整的终端管线
  (输出、输入、回滚、复制粘贴);SFTP 和资源监控不适用,已隐藏。

- **Telnet sessions (#17).** New session type for legacy gear that only speaks
  Telnet. Handles RFC 854 option negotiation (suppress-go-ahead / echo /
  window-size), strips IAC sequences from the stream, and tunnels through the
  same SOCKS5 / HTTP proxy as SSH when configured.
  **Telnet 会话 (#17)。** 新增 Telnet 会话类型,用于只支持 Telnet 的老旧设备。
  处理 RFC 854 选项协商(抑制 Go-Ahead / 回显 / 窗口大小),从数据流中剥离 IAC
  序列,并可经与 SSH 相同的 SOCKS5 / HTTP 代理隧道连接。

### Performance / 性能

- **Pipelined SFTP upload (#16).** Uploads now keep ~32 WRITE requests in flight
  on a dedicated SFTP channel instead of writing one chunk and waiting for each
  ack, hiding the round-trip latency that made transfers ~15x slower than `scp`.
  Out-of-order completion is safe (every chunk carries its absolute offset).
  **SFTP 上传流水线化 (#16)。** 上传改为在专用 SFTP 通道上保持约 32 个 WRITE 请求
  并发在途,而不是写一块等一块的 ack,消除了让传输比 `scp` 慢约 15 倍的往返延迟。
  乱序完成也安全(每块都带绝对偏移)。

### Fixed / 修复

- **Drag-select no longer auto-scrolls within the visible area (#41).** Selecting
  text now only scrolls once the drag leaves the viewport edge, so the view no
  longer jumps and the selection no longer snaps to an edge row.
  **拖动选择在可见区内不再自动滚动 (#41)。** 现在仅当拖动离开视口边缘才滚动,
  视图不再乱跳、选区也不再吸附到边缘行。

- **Alt no longer clears the typed command (#43).** Slint encodes a lone
  modifier key as a C0 code point (Alt=0x12); pressing Alt (e.g. to Alt+Tab
  away) sent ESC+0x12 to the PTY, which bash/readline treated as Meta and
  discarded the input line. Bare modifier codes are now dropped, with a guard
  that preserves a real Ctrl+P..Ctrl+X.
  **按 Alt 不再清空已输入命令 (#43)。** Slint 把单独的修饰键编码成 C0 码位
  (Alt=0x12);按 Alt(如 Alt+Tab 切换)会向 PTY 发送 ESC+0x12,被 bash/readline
  当作 Meta 而丢弃输入行。现在丢弃单独的修饰键码位,并保留真实的 Ctrl+P..Ctrl+X。

- **Multi-line / backslash-continued commands now paste intact.** Pasted text
  kept its CRLF/LF line breaks, but the terminal expects CR for Enter, so CRLF
  made the shell see two breaks per line and end a `\`-continued command early.
  Pasted line endings are normalised to a single CR.
  **多行 / 反斜杠续行命令现在能完整粘贴。** 粘贴文本保留了 CRLF/LF 换行,而终端
  回车应为 CR,CRLF 会让 shell 每行看到两个换行、提前结束 `\` 续行命令。现在把
  粘贴的换行统一规范为单个 CR。

- **Session dialog no longer mis-lays-out when switching connection type.** The
  card had a fixed height, so Telnet/Serial (with fewer fields) left slack space
  that stretched inputs apart. The card height now follows its content.
  **切换连接类型时会话对话框不再排版错乱。** 卡片此前固定高度,Telnet/串口
  (字段更少)会留出空白把输入框撑开。现在卡片高度跟随内容。

- **Copy/paste works on Wayland sessions (#47).** arboard's default Linux
  backend is X11, which fails on Wayland (Debian sid / KDE) without XWayland.
  Enabled arboard's native `wayland-data-control` backend, and copy now uses
  set().wait() so the selection survives after the clipboard handle is dropped.
  **Wayland 会话下复制粘贴恢复可用 (#47)。** arboard 默认 Linux 后端是 X11,在
  无 XWayland 的 Wayland(Debian sid / KDE)下失效。启用 arboard 原生
  `wayland-data-control` 后端,复制改用 set().wait() 使选区在剪贴板句柄 drop 后
  仍然有效。

- **Hide the shell-integration command from the terminal.** meatshell injects a
  one-line `PROMPT_COMMAND` (OSC 7) on connect so the SFTP panel can follow the
  terminal's working directory. Its echo used to show up on every connect (and
  pollute shell history); the line now carries a leading space (kept out of
  history) and its echo is stripped from the output before display.
  **隐藏 shell 集成注入命令。** meatshell 连接时会注入一行 `PROMPT_COMMAND`
  (OSC 7),让 SFTP 面板跟随终端当前目录。此前它的回显每次连接都显示在终端
  (并污染命令历史);现在该行带前导空格(不进历史),回显也会在显示前被剥离。

- **Dragging the SFTP panel up no longer clears terminal output (#18).** vt100's
  shrink truncated the grid from the bottom, dropping the most recent output;
  before shrinking we now save the top rows to scrollback and scroll so the
  bottom (recent) rows stay visible. Two follow-ups: (1) the shrink now only
  scrolls off as many rows as needed to keep the cursor visible, so rapid
  up/down dragging on a not-yet-full screen no longer pushes the prompt into
  scrollback and strands the cursor at the top (also reported as #24); (2) drag-selection is now stored
  in absolute scrollback coordinates, so selecting from the top of the history
  down through several screens copies every line instead of losing everything
  above the final window when the view auto-scrolls.
  **上拉 SFTP 面板不再清空终端输出 (#18)。** vt100 缩小时从底部截断,丢掉最近输出;
  现在缩小前把顶部行存入回滚区并滚动,使底部(最近)行保持可见。两处后续修复:
  (1) 缩小时只滚走"保持光标可见所需"的行数,疯狂上下拖动未填满的屏幕时不再把
  提示符推进回滚区、光标卡在顶部;(2) 拖选改用绝对回滚坐标存储,从历史顶部往下
  跨多屏选择时能复制到每一行,而不是在视图自动滚动后丢掉最后一屏以上的内容。

### Security / 安全

- **Redact proxy credentials and zero them in memory (#32).** The HTTP/SOCKS
  proxy password is now wrapped in `Secret` (zeroed on drop) and ProxyConfig has
  a manual Debug that redacts auth, so credentials can't leak via {:?}/tracing
  or linger in core dumps.
  **代理凭据脱敏并在内存清零 (#32)。** HTTP/SOCKS 代理密码改用 `Secret` 包装
  (drop 时清零),ProxyConfig 手写 Debug 对凭据脱敏,使其无法经 {:?}/tracing
  泄露或残留于 core dump。

- **Validate HostName when importing ~/.ssh/config (#33).** Imported HostName
  values are now checked — IP literals and DNS hostnames accepted; shell
  metacharacters, whitespace and scheme prefixes rejected — and invalid entries
  are skipped with a warning.
  **导入 ~/.ssh/config 时校验 HostName (#33)。** 现在校验导入的 HostName(接受
  IP 字面量与 DNS 域名,拒绝 shell 元字符、空白与协议前缀),非法条目跳过并告警。

- **Harden the remote resource monitor against a hostile server (#27).** The
  monitor runs a small loop over an SSH exec channel. It now (1) resets `PATH`
  to the standard system dirs so a server with a hijacked `PATH`/`BASH_ENV`
  can't shadow `awk`/`cat`/`df`/`sleep`; (2) caps the reassembly buffer at 1 MiB
  so a server that streams data without the sync marker can't exhaust memory;
  and (3) parses `/proc` and `df` output with saturating arithmetic and a
  64-row cap per sample, so crafted huge values or a flood of fake interfaces
  can't overflow-panic or swamp the sidebar.
  **加固远程资源监控以防恶意服务器 (#27)。** 监控通过 SSH exec 通道跑一个小循环。
  现在:(1) 重置 `PATH` 为标准系统目录,使被劫持 `PATH`/`BASH_ENV` 的服务器无法
  替换 `awk`/`cat`/`df`/`sleep`;(2) 重组缓冲上限 1 MiB,防止只发数据不发同步标记
  的服务器耗尽内存;(3) 解析 `/proc` 与 `df` 输出改用饱和运算并对每次采样限 64 行,
  使构造的超大数值或伪造网卡洪流无法触发溢出 panic 或拖垮侧栏。

- **Sanitize remote file names before saving downloads (#26).** SFTP downloads
  built the local path straight from the server-supplied name, so a malicious
  server could use path separators, shell-special characters or a Windows
  reserved device name (`CON`, `NUL`, `COM1`…) to write outside the chosen
  folder or hit a device. Downloads now run the name through `sanitize_filename`
  (already used by the open/edit flow), which also gained reserved-device-name
  and leading-whitespace handling.
  **保存下载前清洗远程文件名 (#26)。** SFTP 下载直接用服务器给的文件名拼本地路径,
  恶意服务器可借路径分隔符、shell 特殊字符或 Windows 保留设备名(`CON`、`NUL`、
  `COM1`…)写到目标目录之外或命中设备。现在下载会先经 `sanitize_filename`
  (查看/编辑流程已在用)清洗,并新增了保留设备名与前导空白的处理。

- **Stop logging raw keystroke bytes (#15).** Debug logs recorded the hex of SSH
  input, which could include passwords; now they record only the byte length.
  A follow-up found two more leak sites in the key handler: `send_key` logged
  the raw key string (`key={:?}`) at debug level, and the `[KEY_DIAG]` IME
  diagnostic logged each Shift-typed key's code point at **info** level (no
  `RUST_LOG` needed) — both could expose password characters. They now go
  through a `redact_key` helper that reveals only C0/C1 control codes (what the
  IME diagnostics actually need) and masks every printable character.
  **不再记录原始按键字节 (#15)。** debug 日志原本记录 SSH 输入的十六进制(可能含
  密码),现在只记录字节长度。后续又发现按键处理里还有两处泄露:`send_key` 以
  debug 级打印按键原文(`key={:?}`),`[KEY_DIAG]` IME 诊断更是以 **info 级**
  (无需 `RUST_LOG`)打印每个带 Shift 按键的码位——都可能暴露密码字符。现在统一
  经 `redact_key` 处理,只保留 C0/C1 控制码(IME 诊断真正需要的),可打印字符一律掩码。

## [0.2.3] - 2026-06-05

### Added / 新增

- **Proxy support for SSH / SFTP (#7).** Connections can tunnel through a
  **SOCKS5** (`socks5://`) or **HTTP CONNECT** (`http://`) proxy, with optional
  `user:pass@` credentials. Set it per session in the dialog, or leave it blank
  to use the `$ALL_PROXY` environment variable; empty = direct.
  **SSH / SFTP 代理支持 (#7)。** 连接可经 **SOCKS5**(`socks5://`)或
  **HTTP CONNECT**(`http://`)代理(支持 `user:pass@` 认证)。会话对话框里按需
  填写,留空则用 `$ALL_PROXY` 环境变量,再空则直连。

- **Import hosts from `~/.ssh/config` (#1).** The "Import ~/.ssh/config" action
  (in the settings menu) parses the standard SSH config (`Host` / `HostName` /
  `User` / `Port` / `IdentityFile`, wildcard `Host *` blocks skipped) and adds
  each host as a session, skipping duplicates. Hosts with an `IdentityFile`
  default to key auth.
  **从 `~/.ssh/config` 导入主机 (#1)。** 设置菜单里的「导入 ~/.ssh/config」解析
  标准 SSH 配置(`Host` / `HostName` / `User` / `Port` / `IdentityFile`,跳过
  `Host *` 通配块),将每个主机加为会话并跳过重复;带 `IdentityFile` 的默认用密钥。

- **GitHub Actions release workflow** building native binaries for Windows /
  Linux / macOS (arm64 + x86_64) on each `v*` tag.
  **GitHub Actions 发布工作流**,每个 `v*` 标签自动构建 Windows / Linux /
  macOS(arm64 + x86_64)三平台二进制。

### Fixed / 修复

- The full-width `＋` before "New session" rendered as a tofu box in English;
  switched to an ASCII `+`.
  英文下「New session」前的全角 `＋` 显示为豆腐块,改用 ASCII `+`。

- `install-linux.sh` now auto-detects the `meatshell` binary sitting next to it
  in a release package, so it works with no arguments (it previously defaulted to
  the source-tree `./target/release` path and failed for end users).
  `install-linux.sh` 现在自动识别发布包里同目录的 `meatshell`,无需传参即可使用
  (之前默认指向源码树的 `./target/release`,普通用户直接跑会报错)。

## [0.2.2] - 2026-06-05

### Security / 安全

- **Fix Windows command injection (#12)** — `open_with_os` no longer shells out
  via `cmd /C start`; it calls `ShellExecuteW` directly so a malicious remote
  file name (e.g. `foo&calc.exe`) can't inject commands. Added `sanitize_filename`
  as defence-in-depth.
  **修复 Windows 命令注入 (#12)** —— 打开文件不再经 `cmd /C start`，改用
  `ShellExecuteW` 直接打开，恶意远程文件名（如 `foo&calc.exe`）无法注入命令；
  并新增 `sanitize_filename` 清洗作为纵深防御。

- **Stop echoing the saved password when editing a session (#10)** — the field
  is left blank with a "leave blank to keep" hint; an empty field on save keeps
  the existing password.
  **编辑会话时不再回显已保存密码 (#10)** —— 密码框留空并提示「留空则不修改」，
  保存时为空则保留原密码。

- **Zero passwords in memory on drop (#8)** — passwords now use a `Secret` type
  (`zeroize`) that wipes its heap buffer on drop and redacts itself in logs; the
  on-disk JSON format is unchanged.
  **密码内存清零 (#8)** —— 密码改用 `Secret` 类型（`zeroize`），Drop 时清零堆
  内存、日志中脱敏；磁盘 JSON 格式不变。

### Added / 新增

- **Internationalization — Chinese / English with runtime switching (#9).**
  Static UI uses Slint `@tr` + bundled `.po`; dynamic Rust strings use a `t()`
  helper. Switch via the gear menu; the choice is persisted and the default
  follows the system locale.
  **国际化 —— 中 / 英双语，运行时实时切换 (#9)。** 静态界面用 Slint `@tr` +
  bundled `.po`；Rust 动态文本用 `t()`。设置菜单里切换，选择会持久化，首次启动
  跟随系统语言。

- **Private-key file picker** in the session dialog, plus `.pub` fallback (auto
  strips the suffix to load the matching private key) and uniform `/` path
  separators across platforms.
  **会话弹窗的私钥文件选择器**，并支持 `.pub` 容错（自动去后缀加载对应私钥）、
  路径分隔符统一为 `/`。

- **Linux desktop integration** — `assets/meatshell.desktop` + `install-linux.sh`
  and an `xdg_app_id` so the GNOME/Ubuntu dock shows the app icon on Wayland.
  **Linux 桌面集成** —— `assets/meatshell.desktop` + `install-linux.sh`，并设置
  `xdg_app_id`，使 Wayland 下 GNOME/Ubuntu 任务栏显示应用图标。

- **Screenshots in the README** (`docs/screenshots/`, sensitive info redacted).
  **README 增加截图**（`docs/screenshots/`，敏感信息已打码）。

[0.3.8]: https://github.com/yituorou/meatshell/releases/tag/v0.3.8
[0.3.7]: https://github.com/yituorou/meatshell/releases/tag/v0.3.7
[0.3.3]: https://github.com/yituorou/meatshell/releases/tag/v0.3.3
[0.3.2]: https://github.com/yituorou/meatshell/releases/tag/v0.3.2
[0.3.1]: https://github.com/yituorou/meatshell/releases/tag/v0.3.1
[0.3.0]: https://github.com/yituorou/meatshell/releases/tag/v0.3.0
[0.2.2]: https://github.com/yituorou/meatshell/releases/tag/v0.2.2
