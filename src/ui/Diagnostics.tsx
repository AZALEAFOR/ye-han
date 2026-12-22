// Diagnostics: environment, install, network, data health, recent redacted logs.
import { useEffect, useId, useState } from "react";
import { api, toCommandError } from "../bridge/api";
import type { DataHealth, DiagnosticsReport } from "../bridge/types";
import { reportError } from "../state/controller";
import { showToast } from "../state/toasts";
import { Icon } from "./icons/Icon";
import { Overlay } from "./Overlay";
import { SERIF } from "./serif";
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
  const titleId = useId();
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
    <Overlay open={open} onClose={onClose} variant="sheet" width={560} labelledBy={titleId} className="sheet diag">
      <header className="sheet__head">
        <h2 id={titleId} className="sheet__title serif">
          {SERIF.diagnostics}
        </h2>
        <button type="button" className="iconbtn" aria-label="关闭诊断" data-tip="关闭" data-tip-align="end" onClick={onClose}>
          <Icon name="close" size={18} />
        </button>
      </header>
      <div className="sheet__body">
        {error ? (
          <p className="field__error">{error}</p>
        ) : !r ? (
          <p className="sset__hint">正在收集…</p>
        ) : (
          <>
            <dl className="kv">
              <dt>夜函</dt>
              <dd>{r.env.app_version}</dd>
              <dt>系统</dt>
              <dd>
                {r.env.os} · {r.env.arch}
                {r.env.scale_factor ? ` · 缩放 ${Math.round(r.env.scale_factor * 100)}%` : ""}
              </dd>
              <dt>WebView2</dt>
              <dd>{r.env.webview2 ?? <span className="tone-error">未找到</span>}</dd>
              <dt>游戏</dt>
              <dd>
                <span className={`tone-${INSTALL_STATUS[r.install.status].tone}`}>{INSTALL_STATUS[r.install.status].label}</span>
                {r.install.source ? ` · ${INSTALL_SOURCE[r.install.source]}` : ""}
                {r.install.game_dir && <code className="kv__path">{r.install.game_dir}</code>}
                {r.install.issues.length > 0 && <span className="kv__sub">{r.install.issues.map((i) => INSTALL_ISSUE[i]).join("；")}</span>}
                <span className="kv__sub">签名{r.install.signature_ok ? "有效" : "未通过"} · 检测于 {formatTime(r.install.checked_at)}</span>
              </dd>
              <dt>网络</dt>
              <dd>{r.network === "online" ? "可用" : r.network === "offline" ? <span className="tone-error">不可用</span> : "未检测"}</dd>
              <dt>数据</dt>
              <dd>
                {healthText(r.health)} · {r.profile_count} 个档案
              </dd>
            </dl>
            <h3 className="section-label">渠道验证范围</h3>
            <ul className="chips">
              {r.providers_summary.map(([name, v]) => (
                <li key={name}>
                  {name}
                  <span className="chips__v">{VERIFICATION_LABEL[v]}</span>
                </li>
              ))}
            </ul>
            <h3 className="section-label">最近日志（已去除个人信息）</h3>
            <pre className="logbox" ref={showNewest} tabIndex={0} aria-label="最近日志">
              {r.recent.length === 0 ? "（暂无）" : r.recent.map((l) => `${logTime(l.at)}  ${l.level.padEnd(5)} ${l.target}  ${l.message}`).join("\n")}
            </pre>
          </>
        )}
        <div className="btnrow">
          <button type="button" className="outlinebtn outlinebtn--sm" aria-busy={exporting || undefined} onClick={exportPack}>
            {exporting ? "正在导出…" : "导出诊断包"}
          </button>
          <button type="button" className="quiet" onClick={() => api.openFolder("logs").catch(reportError)}>
            <Icon name="folder" size={15} />
            打开日志目录
          </button>
        </div>
        <p className="sset__hint">诊断包不含账号档案，路径和账号信息已去除。</p>
      </div>
    </Overlay>
  );
}
