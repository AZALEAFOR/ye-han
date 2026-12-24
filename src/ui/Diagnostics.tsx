// Diagnostics: environment, install, network, data health, recent redacted logs.
import { useEffect, useState, type ReactNode } from "react";
import { api, toCommandError } from "../bridge/api";
import type { DataHealth, DiagnosticsReport } from "../bridge/types";
import { reportError } from "../state/controller";
import { showToast } from "../state/toasts";
import { Icon } from "./icons/Icon";
import { Sheet } from "./Sheet";
import { INSTALL_ISSUE, INSTALL_SOURCE, INSTALL_STATUS, VERIFICATION_LABEL, formatTime } from "./text";

function healthText(h: DataHealth): string {
  switch (h.state) {
    case "healthy":
      return "正常";
    case "migrated":
      return `已从数据版本 ${h.from_version} 升级到 ${h.to_version}（备份 ${h.backup}）`;
    case "recovered_from_corrupt":
      return `已从损坏中恢复，原文件保留为 ${h.preserved}`;
    case "newer_version":
      return `数据来自更新版本（${h.found}，本版支持 ${h.supported}），只读`;
  }
}

/** Log files are written in UTC; people compare them with their own clock. */
function logTime(at: string): string {
  const d = new Date(at);
  if (Number.isNaN(d.getTime())) return at;
  const n = (v: number, w = 2) => String(v).padStart(w, "0");
  return `${n(d.getMonth() + 1)}-${n(d.getDate())} ${n(d.getHours())}:${n(d.getMinutes())}:${n(d.getSeconds())}.${n(d.getMilliseconds(), 3)}`;
}

const showNewest = (el: HTMLPreElement | null) => {
  if (el) el.scrollTop = el.scrollHeight;
};

export function Diagnostics({ open, onClose }: { open: boolean; onClose: () => void }) {
  const [report, setReport] = useState<DiagnosticsReport | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [exporting, setExporting] = useState(false);

  useEffect(() => {
    if (!open) return;
    setError(null);
    api.diagnostics().then(setReport).catch((e) => setError(toCommandError(e).message));
  }, [open]);

  const exportPack = async () => {
    if (exporting) return;
    setExporting(true);
    try {
      const path = await api.exportDiagnostics();
      if (path) showToast({ text: `诊断包已保存到 ${path}`, tone: "ok" });
    } catch (e) {
      reportError(e);
    } finally {
      setExporting(false);
    }
  };

  const r = report;
  return (
    <Sheet open={open} onClose={onClose} title="诊断" width={640}>
      <div className="sheet__body scrolls">
        {error ? (
          <p className="problem">{error}</p>
        ) : !r ? (
          <p className="hint">正在收集…</p>
        ) : (
          <>
            <div className="group part">
              <Line name="夜函">{r.env.app_version}</Line>
              <Line name="系统">
                {r.env.os} · {r.env.arch}
                {r.env.scale_factor ? ` · 缩放 ${Math.round(r.env.scale_factor * 100)}%` : ""}
              </Line>
              <Line name="WebView2">{r.env.webview2 ?? <span className="problem">未找到</span>}</Line>
              <Line
                name="游戏"
                more={
                  <>
                    {r.install.game_dir && <code className="path">{r.install.game_dir}</code>}
                    {r.install.issues.length > 0 && <span className="problem">{r.install.issues.map((i) => INSTALL_ISSUE[i]).join("；")}</span>}
                    <span className="row__hint">
                      签名{r.install.signature_ok ? "有效" : "未通过"} · 检测于 {formatTime(r.install.checked_at)}
                    </span>
                  </>
                }
              >
                {INSTALL_STATUS[r.install.status].label}
                {r.install.source ? ` · ${INSTALL_SOURCE[r.install.source]}` : ""}
              </Line>
              <Line name="网络">{r.network === "online" ? "可用" : r.network === "offline" ? <span className="problem">不可用</span> : "未检测"}</Line>
              <Line name="数据">
                {healthText(r.health)} · {r.profile_count} 个账号
              </Line>
            </div>
            <section className="part">
              <h3 className="part__title">渠道验证范围</h3>
              <ul className="chips">
                {r.providers_summary.map(([name, v]) => (
                  <li key={name}>
                    {name}
                    <span>{VERIFICATION_LABEL[v]}</span>
                  </li>
                ))}
              </ul>
            </section>
            <section className="part">
              <h3 className="part__title">最近日志（已去除个人信息）</h3>
              <pre className="logbox" ref={showNewest} tabIndex={0} aria-label="最近日志">
                {r.recent.length === 0 ? "（暂无）" : r.recent.map((l) => `${logTime(l.at)}  ${l.level.padEnd(5)} ${l.target}  ${l.message}`).join("\n")}
              </pre>
            </section>
          </>
        )}
        <div className="group">
          <button type="button" className="row row--act" aria-busy={exporting || undefined} onClick={exportPack}>
            <Icon name="out" size={18} strokeWidth={1.7} />
            {exporting ? "正在导出…" : "导出诊断包"}
          </button>
          <button type="button" className="row row--act" onClick={() => api.openFolder("logs").catch(reportError)}>
            <Icon name="folder" size={18} strokeWidth={1.7} />
            打开日志目录
          </button>
        </div>
        <p className="part__note hint">诊断包不含账号档案，路径和账号信息已去除。</p>
      </div>
    </Sheet>
  );
}

function Line({ name, children, more }: { name: string; children: ReactNode; more?: ReactNode }) {
  return (
    <div className="row">
      <span className="row__text">
        {name}
        {more}
      </span>
      <span className="row__value" style={{ textAlign: "right", maxWidth: "66%" }}>
        {children}
      </span>
    </div>
  );
}
