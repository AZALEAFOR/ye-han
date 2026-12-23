// 设置 › 更新: what is installed, what is out, and how to get it.
import { api } from "../bridge/api";
import type { AppInfo, UpdateStatus } from "../bridge/types";
import { reportError } from "../state/controller";
import { showToast } from "../state/toasts";
import { Switch } from "./controls";
import { Icon } from "./icons/Icon";
import { SERIF } from "./serif";
import { formatBytes, formatTime } from "./text";

const run = (fn: () => Promise<unknown>) => () => void fn().catch(reportError);

/** 0–100, whole numbers. */
export function percent(u: Extract<UpdateStatus, { state: "downloading" }>): number {
  return Math.min(100, Math.floor((u.done_bytes / Math.max(1, u.release.size_bytes)) * 100));
}

function ReleasePage() {
  return (
    <button type="button" className="quiet" onClick={run(api.openReleasePage)}>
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
      return <p className="sset__hint">正在检查…</p>;
    case "up_to_date":
      return <p className="sset__hint">已经是最新版本（{formatTime(update.checked_at)} 检查）。</p>;
    case "failed":
      return (
        <div className="news">
          <p className="news__problem">{update.message}</p>
          <div className="btnrow">
            <ReleasePage />
          </div>
        </div>
      );
    case "available":
    case "downloading": {
      const { release } = update;
      const done = update.state === "downloading" ? percent(update) : null;
      return (
        <div className="news">
          <p className="news__title">
            <span className="serif">新版本 {release.version}</span>
            {release.size_bytes > 0 && (
              <span className="news__size">
                {formatBytes(release.size_bytes)}
                {release.package === "patch" && "，只下载改动的部分"}
              </span>
            )}
          </p>
          {release.notes && (
            <div className="news__notes" tabIndex={0} aria-label="更新说明">
              {release.notes}
            </div>
          )}
          {release.package === "full_instead" && <p className="sset__hint">补丁没有用上，改为下载完整安装包。</p>}
          {done !== null ? (
            <>
              <div className="progress" role="progressbar" aria-label="下载进度" aria-valuemin={0} aria-valuemax={100} aria-valuenow={done}>
                <span className="progress__bar" style={{ transform: `scaleX(${done / 100})` }} />
              </div>
              <div className="news__row">
                <span className="sset__hint">{done < 100 ? `正在下载 ${done}%` : release.package === "patch" ? "正在换成新版，夜函会自己重新打开。" : "正在启动安装，夜函会自己重新打开。"}</span>
                {done < 100 && (
                  <button type="button" className="quiet" onClick={run(api.cancelUpdate)}>
                    取消
                  </button>
                )}
              </div>
            </>
          ) : (
            <>
              {update.state === "available" && update.problem && <p className="news__problem">{update.problem}</p>}
              <div className="btnrow">
                {release.installable && (
                  <button type="button" className="outlinebtn outlinebtn--sm" onClick={run(api.startUpdate)}>
                    下载并安装
                  </button>
                )}
                <ReleasePage />
              </div>
            </>
          )}
        </div>
      );
    }
  }
}

export function UpdateSection({
  id,
  app,
  update,
  automatic,
  onAutomatic,
}: {
  id: string;
  app: AppInfo | null;
  update: UpdateStatus;
  automatic: boolean;
  onAutomatic: (on: boolean) => void;
}) {
  const working = update.state === "checking" || update.state === "downloading";
  return (
    <section className="sset" data-section="update" aria-labelledby={id}>
      <h3 id={id} className="sset__title serif">
        {SERIF.secUpdate}
      </h3>
      <p className="sset__row sset__row--plain">
        <span className="sset__label">当前版本</span>
        <span className="sset__value">{app ? `${app.version}（${app.build}）` : "—"}</span>
      </p>
      <div role="status" className="updatestate">
        <News update={update} />
      </div>
      {update.state !== "off" && (
        <Switch checked={automatic} onChange={onAutomatic} label="自动检查更新" hint="启动后到 Gitee 或 GitHub 的发布页查看有没有新版本，不上传账号或使用情况。只提示，不会自己安装。" />
      )}
      <div className="btnrow">
        {update.state !== "off" && (
          <button type="button" className="outlinebtn outlinebtn--sm" disabled={working} aria-busy={update.state === "checking" || undefined} onClick={run(api.checkUpdate)}>
            检查更新
          </button>
        )}
        <button
          type="button"
          className="quiet"
          disabled={working}
          onClick={run(async () => {
            const r = await api.installUpdatePackage();
            if (r.status === "started") showToast({ text: "正在安装更新，夜函将关闭。", tone: "ok" });
          })}
        >
          <Icon name="folder" size={15} />
          选择安装包
        </button>
      </div>
      <p className="sset__hint">也可以自己下载安装包，再在这里选择它。</p>
    </section>
  );
}
