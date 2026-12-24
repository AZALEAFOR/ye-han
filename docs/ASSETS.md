# 素材来源与制作

所有素材随程序本地打包，运行时不联网。界面里没有 AI 生成的图片。

| 素材 | 文件 | 来源与处理 |
|---|---|---|
| 账号卡片的图案（10 种，加空白页的小岛） | `src/ui/art/Poster.tsx`、`src/ui/art/motifs.tsx` | 原创矢量，用圆、矩形和曲线拼成。颜色在 `src/styles/posters.css`，深浅各一套 |
| 圆头像图案 | `src/ui/art/Face.tsx` | 与卡片共用 `motifs.tsx` 里的图形 |
| 渠道标记 | `src/ui/art/Face.tsx` | 只用渠道名的一个字或数字，不使用任何第三方商标图形 |
| 线性图标 | `src/ui/icons/Icon.tsx` | 原创矢量 |
| 应用图标（0.1.6 起） | `scripts/assets/app-icon.svg`、`scripts/assets/app-icon/` → `src-tauri/icons/` | 原创矢量：深色信封，封蜡是红底新月。`npm run icon` 画出各个尺寸（`scripts/build-icon.mjs`）并合成 `icon.ico`（`scripts/build-icon.py`，需要 pillow、numpy）。16、20、24 像素另画一版，封蜡更大，边线对齐像素 |
| 旧应用图标（0.1.3 到 0.1.5） | `scripts/assets/app-icon-0.1.3.png` | 项目作者用图像生成工具制作，已不使用 |
| 安装向导画面 | `src-tauri/installer/*.bmp` | `node scripts/build-installer-art.mjs`，画的是「新月」卡片 |
| 中文字体 | `src/assets/fonts/yehan-sans-*.woff2` | Noto Sans SC（思源黑体），SIL OFL 1.1，`npm run fonts` 子集化，字重保留 400–600 |
| 英文与数字字体 | `src/assets/fonts/yehan-inter.woff2` | Inter，SIL OFL 1.1，处理方式同上 |

两种字体的许可全文在 `src/assets/fonts/OFL-*.txt`。

0.1.5 及以前的界面用过 AI 生成的插画、宋体和雕版图标，已全部移除；制作记录在 git 历史和 `docs/superpowers/plans/visuals/`。

本项目没有使用《第五人格》或网易的美术资源。
「第五人格 / IDENTITY V」只以文字形式用来说明所启动的游戏，商标归其权利人所有。
