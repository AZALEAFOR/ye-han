// 设置 › 更新: what is installed, what is out, and how to get it.
import { api } from "../bridge/api";
import type { AppInfo, UpdateStatus } from "../bridge/types";
import { reportError } from "../state/controller";
import { showToast } from "../state/toasts";
import { Part, Switch } from "./controls";
import { Icon } from "./icons/Icon";
import { formatBytes, formatTime } from "./text";

const run = (fn: () => Promise<unknown>) => () => void fn().catch(reportError);

/** 0–100, whole numbers. */
export function percent(u: Extract<UpdateStatus, { state: "downloading" }>): number {
  return Math.min(100, Math.floor((u.done_bytes / Math.max(1, u.release.size_bytes)) * 100));
}

function ReleasePage() {
  return (
    <button type="button" className="link" onClick={run(api.openReleasePage)}>
      打开发布页
    </button>
  );
}

function News({ update }: { update: UpdateStatus }) {
  switch (update.state) {
    case "off":
    case "idle":
      return null;
    case "checking":
      return <p className="hint">正在检查…</p>;
    case "up_to_date":
      return <p className="hint">已经是最新版本（{formatTime(update.checked_at)} 检查）。</p>;
    case "failed":
      return (
        <>
          <p className="problem">{update.message}</p>
          <div className="news__do">
            <ReleasePage />
          </div>
        </>
      );
    case "available":
    case "downloading": {
      const { release } = update;
      const done = update.state === "downloading" ? percent(update) : null;
      return (
        <>
          <p className="news__title">
            新版本 {release.version}
            {release.size_bytes > 0 && (
              <span className="hint">
                {formatBytes(release.size_bytes)}
                {release.package === "patch" && "，只下载改动的部分"}
              </span>
            )}
          </p>
          {release.notes && (
            <div className="news__notes scrolls" tabIndex={0} aria-label="更新说明">
              {release.notes}
            </div>
          )}
          {release.package === "full_instead" && <p className="hint">补丁没有用上，改为下载完整安装包。</p>}
          {done !== null ? (
            <>
              <div className="progress" role="progressbar" aria-label="下载进度" aria-valuemin={0} aria-valuemax={100} aria-valuenow={done}>
                <span className="progress__bar" style={{ transform: `scaleX(${done / 100})` }} />
              </div>
              <div className="news__do">
                <span className="hint">{done < 100 ? `正在下载 ${done}%` : release.package === "patch" ? "正在换成新版，夜函会自己重新打开。" : "正在启动安装，夜函会自己重新打开。"}</span>
                {done < 100 && (
                  <button type="button" className="link" onClick={run(api.cancelUpdate)}>
                    取消
                  </button>
                )}
              </div>
            </>
          ) : (
            <>
              {update.state === "available" && update.problem && <p className="problem">{update.problem}</p>}
              <div className="news__do">
                {release.installable && (
                  <button type="button" className="btn btn--main btn--sm" onClick={run(api.startUpdate)}>
                    下载并安装
                  </button>
                )}
                <ReleasePage />
              </div>
            </>
          )}
        </>
      );
    }
  }
}

export function UpdateSection({ id, app, update, automatic, onAutomatic }: { id: string; app: AppInfo | null; update: UpdateStatus; automatic: boolean; onAutomatic: (on: boolean) => void }) {
  const working = update.state === "checking" || update.state === "downloading";
  const quiet = update.state === "off" || update.state === "idle";
  return (
    <Part id={id} title="更新" section="update" note="也可以自己下载安装包，再用「选择安装包」安装。">
      <div className="row">
        <span className="row__text">当前版本</span>
        <span className="row__value">{app ? `${app.version}（${app.build}）` : "—"}</span>
      </div>
      <div role="status" className="row" hidden={quiet} style={quiet ? { display: "none" } : undefined}>
        <div className="news row__text" style={{ padding: "0.25rem 0" }}>
          <News update={update} />
        </div>
      </div>
      {update.state !== "off" && (
        <>
          <Switch checked={automatic} onChange={onAutomatic} label="自动检查更新" hint="启动后到 Gitee 或 GitHub 的发布页查看有没有新版本，不上传账号或使用情况。只提示，不会自己安装。" />
          <button type="button" className="row row--act" disabled={working} aria-busy={update.state === "checking" || undefined} onClick={run(api.checkUpdate)}>
            <Icon name="refresh" size={18} strokeWidth={1.7} />
            检查更新
          </button>
        </>
      )}
      <button
        type="button"
        className="row row--act"
        disabled={working}
        onClick={run(async () => {
          const r = await api.installUpdatePackage();
          if (r.status === "started") showToast({ text: "正在安装更新，夜函将关闭。", tone: "ok" });
        })}
      >
        <Icon name="folder" size={18} strokeWidth={1.7} />
        选择安装包
      </button>
    </Part>
  );
}
