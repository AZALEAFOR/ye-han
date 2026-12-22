// Views of the channel login window for the browser: /login.html?view=form|code|qr|choose|busy|page
import type { Port, ToPage, ViewInfo } from "../login/protocol";

// Not a real code: random modules in the shape of one.
function pattern(width: number): string {
  let seed = 7;
  const finder = (x: number, y: number) => {
    const ring = Math.max(Math.abs(x - 3), Math.abs(y - 3));
    return ring !== 2 && ring <= 3;
  };
  let out = "";
  for (let y = 0; y < width; y++) {
    for (let x = 0; x < width; x++) {
      seed = (seed * 1103515245 + 12345) & 0x7fffffff;
      const fx = x < 8 ? x : x >= width - 8 ? width - 1 - x : -1;
      const fy = y < 8 ? y : y >= width - 8 ? width - 1 - y : -1;
      const corner = fx >= 0 && fy >= 0 && !(x >= width - 8 && y >= width - 8);
      out += (corner ? fx < 7 && fy < 7 && finder(fx, fy) : (seed >> 16) & 1) ? "1" : "0";
    }
  }
  return out;
}

export const SAMPLES: Record<string, ViewInfo> = {
  busy: { kind: "busy", text: "正在确认账号" },
  page: { kind: "page", links: [{ action: "qr", label: "用手机扫码登录" }] },
  form: {
    kind: "form",
    title: "登录联想账号",
    note: "密码只用于这一次登录，不会保存。账号激活和实名认证需要在联想自己的客户端里完成。",
    fields: [
      { id: "account", label: "账号", kind: "text", button: null, value: "", maxLength: 64 },
      { id: "password", label: "密码", kind: "password", button: null, value: "", maxLength: 64 },
    ],
    submit: "登录",
    links: [],
    error: null,
    cooldown: null,
  },
  code: {
    kind: "form",
    title: "登录九游账号",
    note: "用九游账号绑定的手机号登录。",
    fields: [
      { id: "area", label: "国家或地区代码", kind: "phone", button: null, value: "86", maxLength: 4 },
      { id: "phone", label: "手机号", kind: "phone", button: null, value: "13800000000", maxLength: 15 },
      { id: "code", label: "验证码", kind: "code", button: { action: "send_code", label: "获取验证码" }, value: "", maxLength: 4 },
    ],
    submit: "登录",
    links: [{ action: "password", label: "用密码登录" }],
    error: "验证码不正确，请重新输入。",
    cooldown: { action: "send_code", seconds: 42 },
  },
  qr: {
    kind: "qr",
    title: "哔哩哔哩扫码登录",
    note: "用手机上的哔哩哔哩扫一扫，然后在手机上确认。",
    code: { kind: "matrix", width: 33, cells: pattern(33) },
    links: [{ action: "page", label: "用账号登录" }],
  },
  choose: {
    kind: "choose",
    title: "选择小号",
    note: "以后会一直使用选中的小号。",
    options: [
      { id: "1", label: "默认账号1", detail: "安卓一区 晚枫" },
      { id: "2", label: "雾岛", detail: "" },
      { id: "3", label: "一个名字特别特别长的小号用来检查换行和省略是否正常", detail: "安卓二区 名字同样很长的角色名字同样很长的角色" },
    ],
  },
};

export function samplePort(): Port {
  const query = new URLSearchParams(location.search);
  return {
    send: (m) => console.info("→ window", m),
    listen: (handler) => {
      const view = SAMPLES[query.get("view") ?? "form"] ?? SAMPLES.form;
      const messages: ToPage[] = [{ t: "init", channel: "哔哩哔哩" }, { t: "view", view }];
      if (view.kind === "page") messages.push({ t: "address", host: "passport.example.com", secure: !query.has("plain"), back: query.has("back") });
      if (query.has("toast")) messages.push({ t: "toast", text: "根据健康系统要求，今天还可以玩 1 小时。" });
      const timer = setTimeout(() => messages.forEach(handler));
      return () => clearTimeout(timer);
    },
  };
}
