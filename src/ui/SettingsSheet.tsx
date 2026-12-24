// Settings (gear): groups of rows on one sheet.
import { useCallback, useEffect, useId, useRef, useState } from "react";
import { api } from "../bridge/api";
import type { AppInfo, BackupInfo, ImportResult, InstallationReport, Profile, ProviderInfo, Settings, SettingsPatch, UpdateStatus } from "../bridge/types";
import { reportError, useController } from "../state/controller";
import { showToast } from "../state/toasts";
import { Face } from "./art/Face";
import { Part, Segmented, Switch } from "./controls";
import { Icon, type IconName } from "./icons/Icon";
import { MiddleEllipsis } from "./MiddleEllipsis";
import { Sheet } from "./Sheet";
import { formatBytes, formatDay, formatTime, INSTALL_ISSUE, INSTALL_SOURCE, INSTALL_STATUS, ownershipLine } from "./text";
import { UpdateSection } from "./UpdateSection";

export type SettingsSection = "game" | "data" | "update" | null;

export function importOutcome({ added, skipped, unreadable }: ImportResult) {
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

function Act({ icon, children, onClick, busy, disabled, fold }: { icon: IconName; children: React.ReactNode; onClick: () => void; busy?: boolean; disabled?: boolean; fold?: boolean }) {
  return (
    <button type="button" className="row row--act" onClick={onClick} aria-busy={busy || undefined} disabled={disabled} aria-expanded={fold}>
      <Icon name={icon} size={18} strokeWidth={1.7} />
      {children}
    </button>
  );
}

export function SettingsSheet({
  open,
  focusSection,
  onClose,
  settings,
  install,
  app,
  update,
  profiles,
  providers,
  readOnly,
  onDiagnostics,
}: {
  open: boolean;
  focusSection: SettingsSection;
  onClose: () => void;
  settings: Settings;
  install: InstallationReport;
  app: AppInfo | null;
  update: UpdateStatus;
  profiles: Profile[];
  providers: ProviderInfo[];
  readOnly: boolean;
  onDiagnostics: () => void;
}) {
  const id = useId();
  const controller = useController();
  const [backups, setBackups] = useState<BackupInfo[] | null>(null);
  const [removed, setRemoved] = useState<Profile[]>([]);
  const [busy, setBusy] = useState<string | null>(null);
  const [restoring, setRestoring] = useState<string | null>(null);
  const [licences, setLicences] = useState(false);

  const loadBackups = useCallback(
    () =>
      void api
        .listBackups()
        .then(setBackups)
        .catch(() => setBackups([])),
    [],
  );
  useEffect(() => {
    if (!open) return;
    setRestoring(null);
    setLicences(false);
    loadBackups();
  }, [open, loadBackups]);
  useEffect(() => {
    if (open) void api.listRemovedProfiles().then(setRemoved, () => setRemoved([]));
  }, [open, profiles]);

  const patch = (p: SettingsPatch) => void api.updateSettings(p).catch(reportError);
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
  const bringBack = (p: Profile, row: Element | null) =>
    task(`back-${p.id}`, async () => {
      const next = row?.nextElementSibling ?? row?.previousElementSibling;
      const sheet = row?.closest<HTMLElement>("[role=dialog]");
      await api.restoreProfile(p.id);
      showToast({ text: `已恢复「${p.remark}」。`, tone: "ok" });
      await controller.reloadCards();
      // The row leaves with the focus: the keyboard goes on with the next one.
      window.setTimeout(() => document.activeElement === document.body && (next?.querySelector("button") ?? sheet)?.focus());
    });

  const st = INSTALL_STATUS[install.status];
  const lost = install.status === "missing" || install.status === "invalid";
  return (
    <Sheet open={open} onClose={onClose} title="设置" width={620}>
      <div className="sheet__body scrolls">
        <ScrollTo section={focusSection} settled={backups !== null} />

        <Part id={`${id}-look`} title="外观">
          <div className="row">
            <span className="row__text" id={`${id}-theme`}>
              界面颜色
            </span>
            <Segmented
              labelledBy={`${id}-theme`}
              value={settings.theme}
              onChange={(v) => patch({ theme: v })}
              options={[
                { value: "dark", label: "深色" },
                { value: "light", label: "浅色" },
                { value: "system", label: "跟随系统" },
              ]}
            />
          </div>
          <div className="row">
            <span className="row__text" id={`${id}-motion`}>
              界面动效
            </span>
            <Segmented
              labelledBy={`${id}-motion`}
              value={settings.motion}
              onChange={(v) => patch({ motion: v })}
              options={[
                { value: "full", label: "完整" },
                { value: "reduced", label: "减少" },
                { value: "system", label: "跟随系统" },
              ]}
            />
          </div>
        </Part>

        <Part id={`${id}-game`} title="游戏位置" section="game">
          <div className="row">
            <div className="row__text">
              <span className={`row__label tone-${st.tone}`}>
                <i className="dot" />
                {st.label}
                {install.source && <span className="row__value">{INSTALL_SOURCE[install.source]}</span>}
              </span>
              <code className="path">{install.game_dir ?? "尚未找到游戏目录"}</code>
              {install.issues.length > 0 && <span className="problem">{install.issues.map((i) => INSTALL_ISSUE[i]).join("；")}</span>}
              {install.checked_at > 0 && <span className="row__hint">检测于 {formatTime(install.checked_at)}</span>}
            </div>
          </div>
          <Act icon="folder" busy={busy === "choose"} onClick={() => task("choose", () => controller.chooseGameDir())}>
            选择位置
          </Act>
          <Act
            icon="refresh"
            busy={busy === "redetect"}
            onClick={() =>
              task("redetect", async () => {
                const r = await controller.redetect();
                if (!r) return;
                const found = r.status === "ready" || r.status === "running";
                showToast({ text: found ? "已重新检测，游戏可用。" : "已重新检测，仍未找到游戏。", tone: found ? "ok" : "neutral" });
              })
            }
          >
            重新检测
          </Act>
          {settings.game_dir && (
            <Act
              icon="undo"
              onClick={() =>
                task("clear", async () => {
                  await api.clearGameDir();
                  await controller.refresh();
                  showToast({ text: "已恢复自动识别。", tone: "ok" });
                })
              }
            >
              恢复自动识别
            </Act>
          )}
          {lost && (
            <Act icon="out" onClick={() => task("site", api.openOfficialSite)}>
              去官网下载
            </Act>
          )}
        </Part>

        <Part id={`${id}-login`} title="登录">
          <Switch checked={settings.network_check} onChange={(v) => patch({ network_check: v })} label="启动前检查网络" />
          <Switch
            checked={settings.observe_client_log}
            onChange={(v) => patch({ observe_client_log: v })}
            label="读取游戏日志以判断登录结果"
            hint="只读游戏自身的日志，用来得知是否登录成功、是否在更新资源，不提取任何账号信息。"
          />
          <Act
            icon="remove"
            disabled={!!busy}
            onClick={() =>
              task("forget", async () => {
                await api.forgetAccount(null);
                showToast({ text: "已清除，下次直接登录时会重新询问。", tone: "ok" });
              })
            }
          >
            清除「直接登录」保存的登录
          </Act>
        </Part>

        <Part id={`${id}-win`} title="窗口">
          <div className="row">
            <span className="row__text" id={`${id}-close`}>
              关闭按钮
            </span>
            <Segmented
              labelledBy={`${id}-close`}
              value={settings.close_behavior}
              onChange={(v) => patch({ close_behavior: v })}
              options={[
                { value: "exit", label: "退出" },
                { value: "tray", label: "最小化到托盘" },
              ]}
            />
          </div>
          <Switch checked={settings.tray_after_launch} onChange={(v) => patch({ tray_after_launch: v })} label="进入游戏后隐藏到托盘" />
        </Part>

        {removed.length > 0 && (
          <Part id={`${id}-removed`} title="最近移除" note="30 天内可以恢复，之后连同保存的登录一起删除，真实账号不受影响。">
            <ul aria-label="最近移除">
              {removed.map((p) => (
                <li key={p.id} className="row">
                  <Face kind={p.avatar} image={p.avatar_image} size={34} />
                  <span className="row__text">
                    <MiddleEllipsis text={p.remark} />
                    <span className="row__hint">{ownershipLine(p, providers)}</span>
                  </span>
                  <button type="button" className="link" aria-label={`恢复「${p.remark}」`} disabled={readOnly || !!busy} onClick={(e) => bringBack(p, e.currentTarget.closest("li"))}>
                    恢复
                  </button>
                </li>
              ))}
            </ul>
          </Part>
        )}

        <Part
          id={`${id}-move`}
          title="换电脑"
          section="data"
          note="在旧电脑上导出，把文件带到新电脑上导入。文件里有名字、说明、头像、背景和顺序，没有登录：到新电脑上要重新登录一次。"
        >
          <Act
            icon="out"
            busy={busy === "export"}
            onClick={() =>
              task("export", async () => {
                const done = await api.exportAccounts(`夜函账号-${formatDay(Date.now())}`);
                if (done) showToast({ text: `已导出 ${done.accounts} 个账号。`, tone: "ok" });
              })
            }
          >
            导出账号
          </Act>
          <Act
            icon="in"
            busy={busy === "import"}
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
          </Act>
        </Part>

        <Part id={`${id}-data`} title="备份">
          {backups === null ? (
            <p className="row row__value">正在读取备份…</p>
          ) : backups.length === 0 ? (
            <p className="row row__value">还没有备份。</p>
          ) : (
            <ul aria-label="备份">
              {backups.map((b) => (
                <li key={b.file_name} className="row">
                  <span className="row__text">
                    {formatTime(b.created_at)}
                    <span className="row__hint">
                      {restoring === b.file_name ? "会换掉现在的账号档案和设置；现在的数据会先自动备份。" : `${formatBytes(b.size_bytes)} · 数据版本 ${b.schema_version}`}
                    </span>
                  </span>
                  {/* Works on read-only data too: this is how an older 夜函 gets back to its own data. */}
                  <span className="row__do">
                    {restoring === b.file_name && (
                      <button type="button" className="link" disabled={!!busy} onClick={() => setRestoring(null)}>
                        取消
                      </button>
                    )}
                    <button
                      type="button"
                      className={restoring === b.file_name ? "btn btn--main btn--sm" : "link"}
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
                  </span>
                </li>
              ))}
            </ul>
          )}
          <Act
            icon="plus"
            busy={busy === "backup"}
            onClick={() =>
              task("backup", async () => {
                const b = await api.backupNow();
                setBackups((x) => [b, ...(x ?? [])]);
                showToast({ text: "已备份。", tone: "ok" });
              })
            }
          >
            立即备份
          </Act>
          <Act icon="folder" onClick={() => task("folder", () => api.openFolder("data"))}>
            打开数据目录
          </Act>
        </Part>

        <UpdateSection id={`${id}-upd`} app={app} update={update} automatic={settings.update_check} onAutomatic={(v) => patch({ update_check: v })} />

        <Part id={`${id}-diag`} title="诊断" note="遇到问题时在这里查看系统、游戏和网络状态，也可以导出诊断包发给别人看；其中不含账号信息。">
          <Act icon="info" onClick={onDiagnostics}>
            打开诊断
          </Act>
        </Part>

        <Part
          id={`${id}-about`}
          title="关于"
          note="独立的第五人格 Windows 登录器。官服在网易自己的登录窗口里登录，夜函不接触密码；渠道服在各渠道的登录页里登录，密码不保存，登录凭据加密存在本机。与网易及各渠道无隶属关系。"
        >
          <div className="row">
            <span className="row__text">{app?.name ?? "夜函"}</span>
            <span className="row__value">{app?.version ?? ""}</span>
          </div>
          <Act icon={licences ? "chevron-up" : "chevron-down"} fold={licences} onClick={() => setLicences((v) => !v)}>
            开源许可
          </Act>
          {licences && (
            <ul className="fold hint">
              <li>夜函：GPL-3.0-or-later</li>
              <li>中文字体：Noto Sans SC（思源黑体）子集，SIL Open Font License 1.1，© Adobe，保留字体名称 “Source”</li>
              <li>英文与数字字体：Inter 子集，SIL Open Font License 1.1，© The Inter Project Authors</li>
              <li>卡片图案、图标与渠道标记：夜函自己画的，不含第三方标志</li>
              <li>Tauri、React：MIT / Apache-2.0</li>
            </ul>
          )}
        </Part>
      </div>
    </Sheet>
  );
}
