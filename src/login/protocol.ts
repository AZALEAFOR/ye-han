// Messages between the channel login window (Rust: crates/yehan-mpay/src/web) and the page that
// draws its header, its footer and 夜函's own views. The channel's web pages never see these.

export interface LinkInfo {
  action: string;
  label: string;
}

export type FieldKind = "text" | "phone" | "password" | "code";

export interface FieldInfo {
  id: string;
  label: string;
  kind: FieldKind;
  /** The button next to a short code. */
  button: LinkInfo | null;
  value: string;
  maxLength: number;
}

export type QrInfo =
  | { kind: "matrix"; width: number; cells: string }
  | { kind: "image"; src: string }
  | { kind: "none" };

export type ViewInfo =
  | { kind: "page"; links: LinkInfo[] }
  | { kind: "busy"; text: string }
  | {
      kind: "form";
      title: string;
      note: string;
      fields: FieldInfo[];
      submit: string;
      links: LinkInfo[];
      error: string | null;
      cooldown: { action: string; seconds: number } | null;
    }
  | { kind: "choose"; title: string; note: string; options: { id: string; label: string; detail: string }[] }
  | { kind: "qr"; title: string; note: string; code: QrInfo; links: LinkInfo[] };

export type ToPage =
  | { t: "init"; channel: string }
  | { t: "view"; view: ViewInfo }
  | { t: "address"; host: string; secure: boolean; back: boolean }
  | { t: "loading"; on: boolean }
  | { t: "toast"; text: string };

export type FromPage =
  | { t: "ready" | "drag" | "minimize" | "close" | "scan" | "back" }
  | { t: "reply"; action: string; values: [string, string][] };

export interface Port {
  send(message: FromPage): void;
  listen(handler: (message: ToPage) => void): () => void;
}

interface WebViewPort {
  postMessage(message: unknown): void;
  addEventListener(type: "message", handler: (e: MessageEvent) => void): void;
  removeEventListener(type: "message", handler: (e: MessageEvent) => void): void;
}

export function hostPort(): Port | null {
  const webview = (window as { chrome?: { webview?: WebViewPort } }).chrome?.webview;
  if (!webview) return null;
  return {
    send: (message) => webview.postMessage(message),
    listen: (handler) => {
      const on = (e: MessageEvent) => handler(e.data as ToPage);
      webview.addEventListener("message", on);
      return () => webview.removeEventListener("message", on);
    },
  };
}
