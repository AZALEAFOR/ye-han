// Add / edit a local profile (a note about which real account it is — never credentials).
import { useEffect, useId, useRef, useState } from "react";
import { api } from "../bridge/api";
import type { AvatarKind, ChannelId, Profile, ProfileInput, ProviderInfo, RolePlatform, ServerMode } from "../bridge/types";
import { reportError } from "../state/controller";
import { showToast } from "../state/toasts";
import { PICTURE_TYPES, PictureCropper } from "./PictureCropper";
import { ChannelChooser } from "./ChannelChooser";
import { Field, Segmented } from "./controls";
import { Icon } from "./icons/Icon";
import { AVATAR_KINDS, AVATAR_LABEL, Medallion, MonogramSeal } from "./icons/Brass";
import { Overlay } from "./Overlay";
import { SERIF } from "./serif";
import { channelName } from "./text";

export interface ProfileDialogState {
  editing: Profile | null;
  defaultMode: ServerMode;
  defaultChannel: ChannelId | null;
}

/** A built-in avatar, or the picture the player chose. */
type Choice = AvatarKind | "own";

const REMARK_MAX = 24;
const NOTE_MAX = 60;

export function ProfileDialog({
  state,
  onClose,
  providers,
  recent,
  onSaved,
  onShowDetails,
}: {
  state: ProfileDialogState | null;
  onClose: () => void;
  providers: ProviderInfo[];
  recent: ChannelId[];
  onSaved: (p: Profile, created: boolean) => void;
  onShowDetails: (p: ProviderInfo) => void;
}) {
  const titleId = useId();
  const remarkId = useId();
  const noteId = useId();
  const [remark, setRemark] = useState("");
  const [note, setNote] = useState("");
  const [mode, setMode] = useState<ServerMode>("official");
  const [channel, setChannel] = useState<ChannelId | null>(null);
  const [platform, setPlatform] = useState<RolePlatform | null>(null);
  const [avatar, setAvatar] = useState<AvatarKind>("moon");
  /** The player's own picture; it stays at hand while a built-in avatar is tried. */
  const [picture, setPicture] = useState<string | null>(null);
  const [ownPicture, setOwnPicture] = useState(false);
  const [file, setFile] = useState<File | null>(null);
  const [errors, setErrors] = useState<Record<string, string | null>>({});
  const [saving, setSaving] = useState(false);
  const [chooser, setChooser] = useState(false);
  const composing = useRef(false);
  const remarkRef = useRef<HTMLInputElement>(null);
  const channelBtn = useRef<HTMLButtonElement>(null);
  const formRef = useRef<HTMLFormElement>(null);
  const fileRef = useRef<HTMLInputElement>(null);
  const ownRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    if (!state) return;
    const e = state.editing;
    setRemark(e?.remark ?? "");
    setNote(e?.note ?? "");
    setMode(e?.mode ?? state.defaultMode);
    setChannel(e?.channel ?? state.defaultChannel);
    setPlatform(e?.role_platform ?? null);
    setAvatar(e?.avatar ?? AVATAR_KINDS[Math.floor(Math.random() * AVATAR_KINDS.length)]);
    setPicture(e?.avatar_image ?? null);
    setOwnPicture(!!e?.avatar_image);
    setFile(null);
    setErrors({});
    setSaving(false);
  }, [state]);

  const clearError = (...fields: string[]) => setErrors((er) => ({ ...er, ...Object.fromEntries(fields.map((f) => [f, null])) }));

  const validate = (): Record<string, string | null> => {
    const r = remark.trim();
    return {
      remark: !r ? "请填写备注名，方便在列表中认出这个账号。" : [...r].length > REMARK_MAX ? `备注名最多 ${REMARK_MAX} 个字。` : null,
      note: [...note.trim()].length > NOTE_MAX ? `说明最多 ${NOTE_MAX} 个字。` : null,
      channel: mode === "channel" && !channel ? "请选择这个账号所属的渠道。" : null,
      platform: mode === "official" && !platform ? "请选择角色所在平台：安卓和 iOS 的角色数据不互通。" : null,
    };
  };

  const submit = async () => {
    if (composing.current || saving || !state) return;
    const errs = validate();
    setErrors(errs);
    if (Object.values(errs).some(Boolean)) {
      // Go to the first problem: it may be scrolled out of view.
      requestAnimationFrame(() => formRef.current?.querySelector<HTMLElement>(".has-error :is(input, button:not([tabindex='-1']))")?.focus());
      return;
    }
    const input: ProfileInput = {
      remark: remark.trim(),
      note: note.trim() || null,
      mode,
      channel: mode === "channel" ? channel : null,
      role_platform: platform,
      avatar,
      avatar_image: ownPicture ? picture : null,
    };
    setSaving(true);
    try {
      const saved = state.editing ? await api.updateProfile(state.editing.id, input) : await api.createProfile(input);
      showToast({ text: state.editing ? `已保存「${saved.remark}」。` : `已添加「${saved.remark}」。`, tone: "ok" });
      onSaved(saved, !state.editing);
      onClose();
    } catch (e) {
      reportError(e);
    } finally {
      setSaving(false);
    }
  };

  const editing = state?.editing ?? null;
  const forget = async () => {
    if (!editing || saving) return;
    setSaving(true);
    try {
      await api.forgetAccount(editing.id);
      showToast({ text: `已清除「${editing.remark}」保存的登录，下次会重新询问账号。`, tone: "ok" });
    } catch (e) {
      reportError(e);
    } finally {
      setSaving(false);
    }
  };

  const choices: Choice[] = picture ? [...AVATAR_KINDS, "own"] : AVATAR_KINDS;
  const chosen: Choice = ownPicture && picture ? "own" : avatar;
  const choose = (c: Choice) => {
    setOwnPicture(c === "own");
    if (c !== "own") setAvatar(c);
  };
  const browse = () => fileRef.current?.click();

  const infoOf = (c: ChannelId | null) => (c ? providers.find((p) => p.provider.kind === "channel" && p.provider.channel === c) : null);
  const channelInfo = infoOf(channel);
  const scanOnly = mode === "channel" && channelInfo?.route === "channel_scan";
  // The stored login belongs to the channel as saved, not to the one being chosen.
  const savedByScan = editing?.mode === "channel" && infoOf(editing.channel)?.route === "channel_scan";
  const imeGuard = {
    onCompositionStart: () => (composing.current = true),
    onCompositionEnd: () => (composing.current = false),
    onKeyDown: (e: React.KeyboardEvent) => {
      if (e.key === "Enter" && (e.nativeEvent.isComposing || e.keyCode === 229)) e.preventDefault();
    },
  };

  return (
    <Overlay
      open={!!state}
      onClose={onClose}
      variant="dialog"
      width={460}
      height={600}
      labelledBy={titleId}
      initialFocus={remarkRef}
      className="panel form-dialog"
    >
      <header className="panel__head panel__head--center">
        <h2 id={titleId} className="panel__title serif">
          {state?.editing ? SERIF.editProfile : SERIF.addProfile}
        </h2>
        <button type="button" className="iconbtn panel__close" aria-label="关闭" data-tip="关闭" data-tip-align="end" onClick={onClose}>
          <Icon name="close" size={18} />
        </button>
      </header>
      <form
        ref={formRef}
        className="form-dialog__form"
        noValidate
        onSubmit={(e) => {
          e.preventDefault();
          void submit();
        }}
      >
        <div className="panel__body form">
          <p className="form__lead">
            备注只保存在本机。
            {scanOnly ? `${channelInfo?.display_name}只能扫码登录，大约保存三天，到期后要重新扫码。` : mode === "channel" ? "渠道账号在该渠道自己的登录页里登录，夜函不保存密码。" : "账号密码在网易的登录窗口里输入，夜函不接触。官服的安卓与 iOS 角色互不相通。"}
          </p>
          <Field label="备注名" htmlFor={remarkId} error={errors.remark}>
            <input
              ref={remarkRef}
              id={remarkId}
              className="input"
              value={remark}
              maxLength={40}
              autoComplete="off"
              placeholder="例如：晚枫"
              aria-invalid={!!errors.remark || undefined}
              onChange={(e) => {
                setRemark(e.target.value);
                clearError("remark");
              }}
              {...imeGuard}
            />
          </Field>
          <Field label="说明" htmlFor={noteId} optional error={errors.note}>
            <input
              id={noteId}
              className="input"
              value={note}
              autoComplete="off"
              placeholder="例如：主号，常玩监管者"
              onChange={(e) => {
                setNote(e.target.value);
                clearError("note");
              }}
              {...imeGuard}
            />
          </Field>
          <div className="form__row">
            <Field label="服务器" id={`${titleId}-mode`}>
              <Segmented
                labelledBy={`${titleId}-mode`}
                value={mode}
                onChange={(m) => {
                  setMode(m);
                  clearError("channel", "platform");
                }}
                options={[
                  { value: "official", label: "官服" },
                  { value: "channel", label: "渠道服" },
                ]}
              />
            </Field>
            <Field label="角色平台" id={`${titleId}-pf`} optional={mode === "channel"} error={errors.platform}>
              <Segmented
                labelledBy={`${titleId}-pf`}
                value={platform}
                invalid={!!errors.platform}
                onChange={(v) => {
                  setPlatform(v === platform && mode === "channel" ? null : v);
                  clearError("platform");
                }}
                options={[
                  { value: "android", label: "安卓" },
                  { value: "ios", label: "iOS" },
                ]}
              />
            </Field>
          </div>
          {mode === "channel" && (
            <Field label="渠道" id={`${titleId}-ch`} error={errors.channel}>
              <button
                ref={channelBtn}
                type="button"
                className={`input input--button${errors.channel ? " is-invalid" : ""}`}
                aria-labelledby={`${titleId}-ch`}
                aria-haspopup="dialog"
                onClick={() => setChooser(true)}
              >
                {channelInfo ? (
                  <>
                    <MonogramSeal text={channelInfo.monogram} size={24} />
                    <span>{channelName(providers, channel)}</span>
                  </>
                ) : (
                  <span className="input__placeholder">选择渠道</span>
                )}
                <Icon name="chevron-down" size={16} className="input__chev" />
              </button>
            </Field>
          )}
          <Field label="头像" id={`${titleId}-av`}>
            <div className="avatarfield">
              <div
                className="avatarfield__choices"
                role="radiogroup"
                aria-labelledby={`${titleId}-av`}
                onKeyDown={(e) => {
                  const i = choices.indexOf(chosen);
                  const row = chosen === "own" ? 1 : 5;
                  const d = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : e.key === "ArrowDown" ? row : e.key === "ArrowUp" ? -row : 0;
                  if (!d) return;
                  e.preventDefault();
                  // Up and down stay among the two rows of built-in ones.
                  const n = Math.abs(d) === 1 ? (i + d + choices.length) % choices.length : (i + d + AVATAR_KINDS.length) % AVATAR_KINDS.length;
                  choose(choices[n]);
                  (e.currentTarget.querySelector(`[data-kind="${choices[n]}"]`) as HTMLElement | null)?.focus();
                }}
              >
                <div className="avatars">
                  {AVATAR_KINDS.map((k) => (
                    <button
                      key={k}
                      type="button"
                      role="radio"
                      data-kind={k}
                      aria-checked={chosen === k}
                      aria-label={AVATAR_LABEL[k]}
                      data-tip={AVATAR_LABEL[k]}
                      tabIndex={chosen === k ? 0 : -1}
                      className={`avatar-opt${chosen === k ? " is-on" : ""}`}
                      onClick={() => choose(k)}
                    >
                      <Medallion kind={k} size={40} />
                    </button>
                  ))}
                </div>
                {picture && (
                  <button
                    ref={ownRef}
                    type="button"
                    role="radio"
                    data-kind="own"
                    aria-checked={chosen === "own"}
                    aria-label="自己的图片"
                    tabIndex={chosen === "own" ? 0 : -1}
                    className={`avatar-opt avatar-opt--own${chosen === "own" ? " is-on" : ""}`}
                    onClick={() => choose("own")}
                  >
                    <Medallion kind={avatar} image={picture} size={58} />
                  </button>
                )}
              </div>
              {!picture && (
                <button type="button" className="avatar-opt avatar-opt--own avatar-opt--blank" aria-hidden="true" tabIndex={-1} onClick={browse}>
                  <Icon name="picture" size={24} strokeWidth={1.25} />
                </button>
              )}
              <button type="button" className="quiet avatarfield__pick" onClick={browse}>
                {picture ? "更换图片" : "选择图片"}
              </button>
              {/* aria-hidden also keeps it out of the dialog's Tab cycle (Overlay.focusables). */}
              <input
                ref={fileRef}
                type="file"
                hidden
                aria-hidden="true"
                tabIndex={-1}
                data-testid="avatar-file"
                accept={PICTURE_TYPES}
                onChange={(e) => {
                  setFile(e.target.files?.[0] ?? null);
                  // Choosing the same file again counts as a change.
                  e.target.value = "";
                }}
              />
            </div>
          </Field>
          {editing && (
            <div className="savedlogin">
              <span className="savedlogin__text">
                <span className="savedlogin__label">保存的登录</span>
                <span className="savedlogin__hint">
                  {savedByScan ? "扫码后由网易的组件保存在本机，大约三天。" : editing.mode === "channel" ? "渠道登录成功后得到的凭据，加密保存在本机。" : "登录窗口勾选「记住账号」后，由网易的组件保存在本机。"}
                </span>
              </span>
              <button type="button" className="quiet" onClick={() => void forget()}>
                清除
              </button>
            </div>
          )}
        </div>
        <div className="form__foot">
          <button type="button" className="quiet quiet--lg" onClick={onClose}>
            取消
          </button>
          <button type="submit" className="goldbtn" aria-busy={saving || undefined}>
            <span className="serif">{saving ? "正在保存…" : "保存"}</span>
          </button>
        </div>
      </form>
      <ChannelChooser
        open={chooser}
        variant="dialog"
        anchor={channelBtn}
        onClose={() => setChooser(false)}
        providers={providers}
        recent={recent}
        current={channel}
        onChoose={(c) => {
          setChannel(c);
          clearError("channel");
        }}
        onDetails={onShowDetails}
      />
      <PictureCropper
        source={file}
        returnFocus={ownRef}
        onClose={() => setFile(null)}
        onDone={(image) => {
          setPicture(image);
          setOwnPicture(true);
        }}
      />
    </Overlay>
  );
}
