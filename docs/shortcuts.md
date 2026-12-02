# 快捷键一览 / Keyboard Shortcuts

macOS 上表中的 `Ctrl` 对应 `Cmd`（Command）。`F1`、`F2`、`F3`、`F5`、`Alt+Z`、`Ctrl+F2`、`Ctrl+Home`、`Ctrl+End`、方向键和 `Escape` 保持不变。

| 快捷键 | 功能（中文） | Action (English) |
|---|---|---|
| `Ctrl+O` | 打开文件 | Open File |
| `Ctrl+Shift+O` | 打开文件夹 | Open Folder |
| `Ctrl+N` | 新建无标题草稿 | New Untitled Draft |
| `Ctrl+S` / `Ctrl+Shift+S` | 保存 / 另存为 | Save / Save As |
| `Ctrl+H` | 打开查找与替换 | Find and Replace |
| `Alt+D` | 与已保存版本对比 | Compare with Saved |
| `Ctrl+Shift+D` | 新建 Diff 标签 | New Diff Tab |
| `F7` / `Shift+F7` | 下一处 / 上一处 Diff 变更 | Next / Previous Diff Hunk |
| `Ctrl+P` | 快速打开文件 | Quick Open File |
| `Ctrl+Shift+P` / `F1` | 打开命令面板 | Open Command Palette |
| `Ctrl+W` | 关闭当前标签页 | Close Active Tab |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | 切换上/下一个标签页 | Next / Previous Tab |
| `Ctrl+F` | 打开或聚焦搜索栏 | Find in Document |
| `F3` / `Shift+F3` | 下一个 / 上一个匹配项 | Next / Previous Match |
| `F2` / `Shift+F2` | 下一个 / 上一个书签 | Next / Previous Bookmark |
| `Ctrl+F2` | 在当前行添加或移除书签 | Toggle Bookmark |
| `Ctrl+G` | 跳转到指定行号 | Go to Line |
| `Ctrl+Home` / `Ctrl+End` | 跳至文件顶部 / 底部 | Jump to Top / Bottom |
| `Ctrl+B` | 折叠或展开左侧栏 | Toggle Sidebar |
| `Ctrl+1` / `Ctrl+2` / `Ctrl+3` | 切换 源码 / 预览 / 分栏 模式 | Source / Preview / Split Mode |
| `Alt+Z` | 切换自动换行 | Toggle Word Wrap |
| `Ctrl+=` / `Ctrl+-` / `Ctrl+0` | 放大 / 缩小 / 重置字体 | Zoom In / Out / Reset |
| `Ctrl+C` | 复制选中文本或表格区域（TSV） | Copy Selection (or TSV cells) |
| `Ctrl+A` | 全选文本 | Select All |
| `F5` | 重新加载当前文件 | Reload File |
| `Ctrl+,` | 打开设置页面 | Open Settings |
| `Escape` | 关闭搜索栏或浮层弹窗 | Close Overlay / Modal |

新安装默认自动换行。已经保存在配置里的 `word_wrap: false` 保持关闭，不会被改成开启。`Alt+Z` 是切换（开 ↔ 关），不是只负责开启。状态栏「换行: 开/关」和设置里的「自动换行」跟它是同一个开关，改任何一个都会立刻更新另外两个并写入配置。

New installs default to word wrap on. A saved config with `word_wrap` set to false stays off. `Alt+Z` toggles wrap. The status-bar wrap control and Settings → Word Wrap are the same switch: changing any one updates the other two and writes the config.
