# 素材来源与制作

所有素材随程序本地打包，运行时不联网。

| 素材 | 文件 | 来源与处理 |
|---|---|---|
| 夜景插画 | `src/assets/art/night-manor.webp` | 取自已确认的首页设计稿 `visuals/01-home.png` 的绘画部分。`scripts/build-art.py` 去掉稿中的全部界面元素（标题、选择器、按钮、窗口图标），被遮挡的左侧用画面镜像重建 |
| 分层控制图 | `src/assets/art/night-manor-map.png` | 同一脚本从插画计算：红=深度，绿=窗灯，蓝=雾可到达的区域 |
| 白天插画（浅色模式） | `src/assets/art/day-cathedral.webp`、`day-cathedral-map.png` | 项目作者用 Codex 的图像生成工具制作，提示词见 `prompts.md`，原图是 `visuals/04-day-cathedral.png`。`scripts/build-day-art.py` 转成 WebP，并按手工描的轮廓生成分层控制图，通道含义同上一行 |
| 信纸纹理 | `src/assets/art/parchment.webp` | 同一脚本从设计稿主按钮提取纸面，去掉文字、箭头与线框后补纹 |
| 徽章、罗盘、羽毛、火漆信封、渠道印记 | `src/ui/icons/Brass.tsx`、`src/ui/icons/engraving/` | 原创矢量，参照 `02-components.png` 的雕版风格。渠道只用文字印记，不使用任何第三方商标图形 |
| 线性图标 | `src/ui/icons/Icon.tsx` | 原创矢量 |
| 应用图标（0.1.3 起） | `scripts/assets/app-icon.png`、`scripts/assets/app-icon/` → `src-tauri/icons/` | 项目作者用图像生成工具制作，并从原图直接等比缩小成各个尺寸，没有重绘。`npm run icon`（`scripts/build-icon.py`，需要 pillow、numpy）只把这些尺寸放到位、合成 `icon.ico`，不改像素 |
| 旧应用图标（0.1.1 及以前） | `scripts/assets/app-icon.svg` | 原创矢量，已不使用。`scripts/build-icon.mjs` 可渲染成 PNG |
| 安装向导画面 | `src-tauri/installer/*.bmp` | `scripts/build-installer-art.py` 从夜景插画裁切 |
| 宋体 | `src/assets/fonts/yehan-serif-*.woff2` | Noto Serif SC（思源宋体），SIL OFL 1.1，`npm run fonts` 子集化。许可全文在同目录 |
| 边框、角花 | `src/styles/tokens.css` | 原创 SVG 九宫格 |

设计稿和白天插画由图像生成工具制作（见 `docs/superpowers/plans/visuals/prompts.md`）。本项目没有使用《第五人格》或网易的美术资源。
「第五人格 / IDENTITY V」只以文字形式用来说明所启动的游戏，商标归其权利人所有。

重新生成插画（一次性虚拟环境，需要 pillow、numpy、opencv-python-headless）：

```powershell
python -I scripts/build-art.py docs/superpowers/plans/visuals/01-home.png src/assets/art
python scripts/build-day-art.py docs/superpowers/plans/visuals/04-day-cathedral.png src/assets/art
```
