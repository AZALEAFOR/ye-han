// Display strings set in the Bold Song cut (title, buttons, headings). The Bold font file only
// carries glyphs from this file and labels.ts: add a string here, then run `npm run fonts`.
// Everything else uses the Medium / SemiBold cuts, which cover all common hanzi.

export const SERIF = {
  brand: "夜函",
  title: "第五人格",
  subtitle: "IDENTITY V",
  tabOfficial: "官服",
  tabChannel: "渠道服",
  switchAccount: "切换账号",
  chooseChannel: "选择渠道",
  addProfile: "添加账号",
  editProfile: "编辑账号",
  manageProfiles: "管理账号",
  recentlyRemoved: "最近移除",
  commonChannels: "常用渠道",
  allChannels: "全部渠道",
  signedOutTitle: "需要重新登录",
  runningGames: "运行中的游戏",
  steps: "登录步骤",
  settings: "设置",
  diagnostics: "诊断",
  about: "关于",
  noProfile: "未选择账号",
  officialServer: "网易官服",
  opening: "正在打开…",
  starting: "正在启动…",
  entering: "正在登录…",
  checking: "正在检测…",
  // Settings section headings
  secGame: "游戏位置",
  secWindow: "窗口",
  secMotion: "界面动效",
  secClient: "客户端",
  secData: "数据",
  secUpdate: "更新",
  readOnly: "只读模式",
} as const;
