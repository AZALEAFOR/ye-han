// Settings center (gear): a full-height sheet with calm sections.
import { useEffect, useId, useRef, useState } from "react";
import { api } from "../bridge/api";
import type { AppInfo, BackupInfo, ImportResult, InstallationReport, Settings, SettingsPatch, UpdateStatus } from "../bridge/types";
import { reportError, useController } from "../state/controller";
import { showToast } from "../state/toasts";
import { Segmented, Switch } from "./controls";
import { Icon } from "./icons/Icon";
import { LogoMark } from "./icons/Brass";
import { Overlay } from "./Overlay";
import { SERIF } from "./serif";
import { INSTALL_ISSUE, INSTALL_SOURCE, INSTALL_STATUS, formatBytes, formatDay, formatTime } from "./text";
import { UpdateSection } from "./UpdateSection";

export type SettingsSection = "game" | "data" | "update" | null;

function importOutcome({ added, skipped, unreadable }: ImportResult) {
  const parts = [added ? `已导入 ${added} 个账号` : "没有导入新账号"];
  if (skipped) parts.push(`${skipped} 个已经有了，没有改动`);
  if (unreadable) parts.push(`${unreadable} 个读不出来`);
  return { text: `${parts.join("，")}。`, tone: unreadable || !added ? ("warn" as const) : ("ok" as const), ttl: 6000 };
}

/** Inside the sheet, so that it runs once the sections are there. */
function ScrollTo({ section, settled }: { section: SettingsSection; settled: boolean }) {
  const here = useRef<HTMLSpanElement>(null);
  // Again when the list of backups has come and moved what is below it.
  useEffect(() => {
    if (section) here.current?.parentElement?.querySelector(`[data-section="${section}"]`)?.scrollIntoView?.({ block: "start" });
  }, [section, settled]);
  return <span ref={here} hidden />;
}

export function SettingsSheet({
  open,
  focusSection,
  onClose,
  settings,
  install,
  app,
  update,
  onDiagnostics,
}: {
  open: boolean;
  focusSection: SettingsSection;
  onClose: () => void;
  settings: Settings;
  install: InstallationReport;
  app: AppInfo | null;
  update: UpdateStatus;
  onDiagnostics: () => void;
}) {
  const titleId = useId();
  const controller = useController();
  const [backups, setBackups] = useState<BackupInfo[] | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [restoring, setRestoring] = useState<string | null>(null);
  const [licences, setLicences] = useState(false);

  const loadBackups = () =>
    void api
      .listBackups()
      .then(setBackups)
      .catch(() => setBackups([]));

  useEffect(() => {
    if (!open) return;
    setRestoring(null);
    loadBackups();
  }, [open]);

  const patch = async (p: SettingsPatch) => {
    try {
      await api.updateSettings(p);
    } catch (e) {
      reportError(e);
    }
  };
  const task = async (key: string, fn: () => Promise<unknown>) => {
    if (busy) return;
    setBusy(key);
    try {
      await fn();
    } catch (e) {
      reportError(e);
    } finally {
      setBusy(null);
    }
  };

  const st = INSTALL_STATUS[install.status];
  return (
    <Overlay open={open} onClose={onClose} variant="sheet" width={480} labelledBy={titleId} className="sheet settings">
      <header className="sheet__head">
        <h2 id={titleId} className="sheet__title serif">
          {SERIF.settings}
        </h2>
        <button type="button" className="iconbtn" aria-label="关闭设置" data-tip="关闭" data-tip-align="end" onClick={onClose}>
          <Icon name="close" size={18} />
        </button>
      </header>
      <div className="sheet__body">
        <ScrollTo section={focusSection} settled={backups !== null} />
        <section className="sset" data-section="game" aria-labelledby={`${titleId}-game`}>
          <h3 id={`${titleId}-game`} className="sset__title serif">
            {SERIF.secGame}
          </h3>
          <div className="pathcard">
            <span className={`pathcard__state tone-${st.tone}`}>
              <span className="dot" aria-hidden="true" />
              {st.label}
              {install.source && <span className="pathcard__src"> · {INSTALL_SOURCE[install.source]}</span>}
            </span>
            <code className="pathcard__path" title={install.game_dir ?? undefined}>
              {install.game_dir ?? "尚未找到游戏目录"}
            </code>
            {install.issues.length > 0 && (
              <ul className="pathcard__issues">
                {install.issues.map((i) => (
                  <li key={i}>{INSTALL_ISSUE[i]}</li>
                ))}
              </ul>
            )}
            <p className="pathcard__meta">
              夜函直接启动该目录中的游戏程序。{install.checked_at ? `检测于 ${formatTime(install.checked_at)}` : ""}
            </p>
          </div>
          <div className="btnrow">
            <button
              type="button"
              className="outlinebtn outlinebtn--sm"
              aria-busy={busy === "choose" || undefined}
              onClick={() => task("choose", () => controller.chooseGameDir())}
            >
              <Icon name="folder" size={16} />
              选择位置
            </button>
            <button
              type="button"
              className="outlinebtn outlinebtn--sm"
              aria-busy={busy === "redetect" || undefined}
              onClick={() =>
                task("redetect", async () => {
                  const r = await controller.redetect();
                  if (r)
                    showToast({
                      text: r.status === "ready" || r.status === "running" ? "已重新检测，游戏可用。" : "已重新检测，仍未找到游戏。",
                      tone: r.status === "ready" || r.status === "running" ? "ok" : "neutral",
                    });
                })
              }
            >
              <Icon name="refresh" size={16} />
              重新检测
            </button>
            {(install.status === "missing" || install.status === "invalid") && (
              <button type="button" className="quiet" onClick={() => task("site", api.openOfficialSite)}>
                去官网下载
              </button>
            )}
            {settings.game_dir && (
              <button
                type="button"
                className="quiet"
                onClick={() =>
                  task("clear", async () => {
                    await api.clearGameDir();
                    await controller.refresh();
                    showToast({ text: "已恢复自动识别。", tone: "ok" });
                  })
                }
              >
                恢复自动识别
              </button>
            )}
          </div>
        </section>

        <section className="sset" aria-labelledby={`${titleId}-win`}>
          <h3 id={`${titleId}-win`} className="sset__title serif">
            {SERIF.secWindow}
          </h3>
          <div className="sset__row">
            <span className="sset__label" id={`${titleId}-close`}>
              关闭按钮
            </span>
            <Segmented
              labelledBy={`${titleId}-close`}
              value={settings.close_behavior}
              onChange={(v) => patch({ close_behavior: v })}
              options={[
                { value: "exit", label: "退出" },
                { value: "tray", label: "最小化到托盘" },
              ]}
            />
          </div>
          <Switch checked={settings.tray_after_launch} onChange={(v) => patch({ tray_after_launch: v })} label="进入游戏后隐藏到托盘" />
        </section>

        <section className="sset" aria-labelledby={`${titleId}-theme`}>
          <h3 id={`${titleId}-theme`} className="sset__title serif">
            {SERIF.secTheme}
          </h3>
          <Segmented
            labelledBy={`${titleId}-theme`}
            value={settings.theme}
            onChange={(v) => patch({ theme: v })}
            options={[
              { value: "dark", label: "深色" },
              { value: "light", label: "浅色" },
              { value: "system", label: "跟随系统" },
            ]}
          />
        </section>

        <section className="sset" aria-labelledby={`${titleId}-motion`}>
          <h3 id={`${titleId}-motion`} className="sset__title serif">
            {SERIF.secMotion}
          </h3>
          <Segmented
            labelledBy={`${titleId}-motion`}
            value={settings.motion}
            onChange={(v) => patch({ motion: v })}
            options={[
              { value: "system", label: "跟随系统" },
              { value: "reduced", label: "减少" },
              { value: "full", label: "完整" },
            ]}
          />
        </section>

        <section className="sset" aria-labelledby={`${titleId}-client`}>
          <h3 id={`${titleId}-client`} className="sset__title serif">
            {SERIF.secClient}
          </h3>
          <Switch
            checked={settings.observe_client_log}
            onChange={(v) => patch({ observe_client_log: v })}
            label="读取游戏日志以判断登录结果"
            hint="只读游戏自身的日志，用来得知是否登录成功、是否在更新资源，不提取任何账号信息。"
          />
          <Switch checked={settings.network_check} onChange={(v) => patch({ network_check: v })} label="启动前检查网络" />
          <div className="btnrow">
            <button
              type="button"
              className="quiet"
              disabled={!!busy}
              onClick={() =>
                task("forget", async () => {
                  await api.forgetAccount(null);
                  showToast({ text: "已清除，下次不选账号登录时会重新询问。", tone: "ok" });
                })
              }
            >
              清除未关联账号的登录
            </button>
          </div>
        </section>

        <section className="sset" data-section="data" aria-labelledby={`${titleId}-data`}>
          <h3 id={`${titleId}-data`} className="sset__title serif">
            {SERIF.secData}
          </h3>
          {backups === null ? (
            <p className="sset__hint">正在读取备份…</p>
          ) : backups.length === 0 ? (
            <p className="sset__hint">还没有备份。</p>
          ) : (
            <ul className="backups">
              {backups.map((b) => (
                <li key={b.file_name}>
                  <span className="backups__name">{formatTime(b.created_at)}</span>
                  <span className="backups__meta">
                    {restoring === b.file_name ? "会换掉现在的账号档案和设置；现在的数据会先自动备份。" : `${formatBytes(b.size_bytes)} · 数据版本 ${b.schema_version}`}
                  </span>
                  {/* Works on read-only data too: this is how an older 夜函 gets back to its own data. */}
                  <span className="backups__tools">
                    <button
                      type="button"
                      className="quiet"
                      disabled={!!busy}
                      onClick={() => {
                        if (restoring !== b.file_name) {
                          setRestoring(b.file_name);
                          return;
                        }
                        void task("restore", async () => {
                          const h = await controller.restoreBackup(b.file_name);
                          setRestoring(null);
                          loadBackups();
                          showToast({ text: h.state === "healthy" ? "已从备份恢复。" : "已恢复，部分数据需要检查。", tone: "ok" });
                        });
                      }}
                    >
                      {restoring === b.file_name ? "确认恢复" : "恢复"}
                    </button>
                    {restoring === b.file_name && (
                      <button type="button" className="quiet" disabled={!!busy} onClick={() => setRestoring(null)}>
                        取消
                      </button>
                    )}
                  </span>
                </li>
              ))}
            </ul>
          )}
          <div className="btnrow">
            <button
              type="button"
              className="outlinebtn outlinebtn--sm"
              aria-busy={busy === "backup" || undefined}
              onClick={() =>
                task("backup", async () => {
                  const b = await api.backupNow();
                  setBackups((x) => [b, ...(x ?? [])]);
                  showToast({ text: "已备份。", tone: "ok" });
                })
              }
            >
              立即备份
            </button>
            <button type="button" className="quiet" onClick={() => task("folder", () => api.openFolder("data"))}>
              <Icon name="folder" size={15} />
              打开数据目录
            </button>
          </div>
          <p className="sset__hint">
            换电脑时，在旧电脑上导出账号，把文件带到新电脑上导入。文件里有备注、说明、头像、背景和顺序，没有登录：到新电脑上要重新登录一次。
          </p>
          <div className="btnrow">
            <button
              type="button"
              className="outlinebtn outlinebtn--sm"
              aria-busy={busy === "export" || undefined}
              onClick={() =>
                task("export", async () => {
                  const done = await api.exportAccounts(`夜函账号-${formatDay(Date.now())}`);
                  if (done) showToast({ text: `已导出 ${done.accounts} 个账号。`, tone: "ok" });
                })
              }
            >
              导出账号
            </button>
            <button
              type="button"
              className="outlinebtn outlinebtn--sm"
              aria-busy={busy === "import" || undefined}
              onClick={() =>
                task("import", async () => {
                  const done = await controller.importAccounts();
                  if (!done) return;
                  if (done.added) loadBackups();
                  showToast(importOutcome(done));
                })
              }
            >
              导入账号
            </button>
          </div>
        </section>

        <UpdateSection
          id={`${titleId}-upd`}
          app={app}
          update={update}
          automatic={settings.update_check}
          onAutomatic={(v) => patch({ update_check: v })}
        />

        <section className="sset" aria-labelledby={`${titleId}-diag`}>
          <h3 id={`${titleId}-diag`} className="sset__title serif">
            {SERIF.diagnostics}
          </h3>
          <p className="sset__hint">遇到问题时在这里查看系统、游戏和网络状态，也可以导出诊断包发给别人看；其中不含账号信息。</p>
          <div className="btnrow">
            <button type="button" className="outlinebtn outlinebtn--sm" onClick={onDiagnostics}>
              打开诊断
            </button>
          </div>
        </section>

        <section className="sset about" aria-labelledby={`${titleId}-about`}>
          <h3 id={`${titleId}-about`} className="sset__title serif">
            {SERIF.about}
          </h3>
          <div className="about__brand">
            <LogoMark size={22} />
            <span>
              {app?.name ?? "夜函"} {app?.version ?? ""}
            </span>
          </div>
          <p className="sset__hint">独立的第五人格 Windows 登录器。官服在网易自己的登录窗口里登录，夜函不接触密码；渠道服在各渠道的登录页里登录，密码不保存，登录凭据加密存在本机。与网易及各渠道无隶属关系。</p>
          <button type="button" className="quiet" aria-expanded={licences} onClick={() => setLicences((v) => !v)}>
            开源许可
            <Icon name={licences ? "chevron-up" : "chevron-down"} size={14} />
          </button>
          {licences && (
            <ul className="licences">
              <li>夜函 — GPL-3.0-or-later</li>
              <li>标题字体：Noto Serif SC（思源宋体）子集 — SIL Open Font License 1.1，© Adobe，保留字体名称 “Source”</li>
              <li>正文字体：系统自带微软雅黑，未随应用分发</li>
              <li>界面插画：为本项目用图像生成工具制作</li>
              <li>图标、头像与渠道印章：夜函原创线稿，不含第三方标志</li>
              <li>Tauri、React — MIT / Apache-2.0</li>
            </ul>
          )}
        </section>
      </div>
    </Overlay>
  );
}
