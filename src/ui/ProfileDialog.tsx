// Add / edit an account: how its card looks, and which real account it stands for. Never credentials.
import { useEffect, useId, useRef, useState } from "react";
import { api } from "../bridge/api";
import type { AvatarKind, ChannelId, Profile, ProfileInput, ProviderInfo, RolePlatform, ServerMode } from "../bridge/types";
import { reportError, useController } from "../state/controller";
import type { Card } from "../state/store";
import { showToast } from "../state/toasts";
import { Face, Mono } from "./art/Face";
import { AVATAR_KINDS, AVATAR_LABEL } from "./art/motifs";
import { Poster } from "./art/Poster";
import { ChannelChooser } from "./ChannelChooser";
import { Field, Segmented } from "./controls";
import { CardLook } from "./Home";
import { Icon } from "./icons/Icon";
import { BackgroundEditor, FileInput, PictureCropper, type BackgroundAsk } from "./PictureCropper";
import { Sheet } from "./Sheet";
import { channelName, closingOf, ownershipLine } from "./text";

export interface ProfileDialogState {
  editing: Profile | null;
  defaultMode: ServerMode;
  defaultChannel: ChannelId | null;
}

const REMARK_MAX = 24;
const NOTE_MAX = 60;

export function ProfileDialog({
  state,
  card,
  onClose,
  providers,
  recent,
  onSaved,
  onShowDetails,
  onClosing,
}: {
  state: ProfileDialogState | null;
  /** The background the account has now. */
  card: Card | null;
  onClose: () => void;
  providers: ProviderInfo[];
  recent: ChannelId[];
  onSaved: (p: Profile, created: boolean) => void;
  onShowDetails: (p: ProviderInfo) => void;
  /** How to move away from a channel that ends. */
  onClosing: (p: ProviderInfo) => void;
}) {
  const controller = useController();
  const id = useId();
  const [remark, setRemark] = useState("");
  const [note, setNote] = useState("");
  const [mode, setMode] = useState<ServerMode>("official");
  const [channel, setChannel] = useState<ChannelId | null>(null);
  const [chosenPlatform, setPlatform] = useState<RolePlatform | null>(null);
  // Only a note on the card, the character is chosen in the game: never a reason to stop anybody.
  const platform = chosenPlatform ?? (mode === "official" ? "android" : null);
  const [kind, setKind] = useState<AvatarKind>("moon");
  /** The player's own background stays at hand while a drawn one is tried. */
  const [picture, setPicture] = useState<Card | null>(null);
  const [own, setOwn] = useState(false);
  const [part, setPart] = useState<"face" | "back">("face");
  const [ask, setAsk] = useState<BackgroundAsk | null>(null);
  const [avatar, setAvatar] = useState<string | null>(null);
  const [avatarFile, setAvatarFile] = useState<File | null>(null);
  const [errors, setErrors] = useState<Record<string, string | null>>({});
  const [saving, setSaving] = useState(false);
  const [chooser, setChooser] = useState(false);
  const composing = useRef(false);
  const remarkRef = useRef<HTMLInputElement>(null);
  const formRef = useRef<HTMLFormElement>(null);
  const avatarInput = useRef<HTMLInputElement>(null);
  const avatarButton = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    if (!state) return;
    const e = state.editing;
    setRemark(e?.remark ?? "");
    setNote(e?.note ?? "");
    setMode(e?.mode ?? state.defaultMode);
    setChannel(e?.channel ?? state.defaultChannel);
    setPlatform(e?.role_platform ?? null);
    setKind(e?.avatar ?? AVATAR_KINDS[Math.floor(Math.random() * AVATAR_KINDS.length)]);
    setPicture(card);
    setOwn(!!card);
    setPart("face");
    setAvatar(e?.avatar_image ?? null);
    setAvatarFile(null);
    setAsk(null);
    setErrors({});
    setSaving(false);
    // Only when it opens: what is saved meanwhile must not undo what is being changed.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [state]);

  const clearError = (...fields: string[]) => setErrors((er) => ({ ...er, ...Object.fromEntries(fields.map((f) => [f, null])) }));

  const validate = (): Record<string, string | null> => {
    const r = remark.trim();
    return {
      remark: !r ? "请填写名字，方便认出这个账号。" : [...r].length > REMARK_MAX ? `名字最多 ${REMARK_MAX} 个字。` : null,
      note: [...note.trim()].length > NOTE_MAX ? `说明最多 ${NOTE_MAX} 个字。` : null,
      channel: mode === "channel" && !channel ? "请选择这个账号所属的渠道。" : null,
    };
  };

  const editing = state?.editing ?? null;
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
      avatar: kind,
      avatar_image: avatar,
    };
    setSaving(true);
    try {
      const saved = editing ? await api.updateProfile(editing.id, input) : await api.createProfile(input);
      await controller.saveCard(saved.id, own ? picture : null, card);
      showToast({ text: editing ? `已保存「${saved.remark}」。` : `已添加「${saved.remark}」。`, tone: "ok" });
      onSaved(saved, !editing);
      onClose();
    } catch (e) {
      reportError(e);
    } finally {
      setSaving(false);
    }
  };

  const infoOf = (c: ChannelId | null) => (c ? providers.find((p) => p.provider.kind === "channel" && p.provider.channel === c) : null);
  const channelInfo = infoOf(channel);
  const closing = mode === "channel" ? closingOf(channelInfo) : null;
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

  const shown = own ? picture : null;
  const look = {
    kind,
    avatar,
    name: remark.trim() || "名字",
    sub: mode === "channel" && !channel ? "渠道服" : ownershipLine({ mode, channel, role_platform: platform }, providers),
  };
  const editPicture = () =>
    setAsk({
      card: picture,
      over: (
        <div className="card card--photo">
          <CardLook {...look} card={null} bare />
        </div>
      ),
      done: (c) => {
        setPicture(c);
        setOwn(!!c);
      },
    });

  return (
    <Sheet
      open={!!state}
      onClose={onClose}
      title={editing ? "编辑账号" : "添加账号"}
      width={740}
      initialFocus={remarkRef}
      start={
        <button type="button" className="btn btn--sm" onClick={onClose}>
          取消
        </button>
      }
      end={
        <button type="submit" form={`${id}-form`} className="btn btn--main btn--sm" aria-busy={saving || undefined}>
          {saving ? "正在保存" : "保存"}
        </button>
      }
    >
      <form
        ref={formRef}
        id={`${id}-form`}
        className="sheet__body scrolls form"
        noValidate
        onSubmit={(e) => {
          e.preventDefault();
          void submit();
        }}
      >
        <div className="look">
          <div className="look__card" aria-hidden="true">
            <div className={`card k-${kind}${shown ? " card--photo" : ""}`}>
              <CardLook {...look} card={shown} />
              <span className="pill">登录</span>
            </div>
          </div>
          <Segmented
            label="头像和背景图片"
            value={part}
            onChange={setPart}
            options={[
              { value: "face", label: "头像" },
              { value: "back", label: "背景图片" },
            ]}
          />
          {part === "face" ? (
            <div className="portrait">
              {avatar ? (
                <Face kind={kind} image={avatar} size={72} />
              ) : (
                <span className="portrait__none" aria-hidden="true">
                  <Icon name="picture" size={24} strokeWidth={1.5} />
                </span>
              )}
              <div>
                <div className="portrait__do">
                  <button ref={avatarButton} type="button" className="btn btn--sm" onClick={() => avatarInput.current?.click()}>
                    {avatar ? "更换头像" : "选择头像"}
                  </button>
                  {avatar && (
                    <button
                      type="button"
                      className="link link--red"
                      aria-label="移除头像"
                      onClick={() => {
                        setAvatar(null);
                        avatarButton.current?.focus();
                      }}
                    >
                      移除
                    </button>
                  )}
                </div>
                <p className="hint">显示在名字左边，可不选。</p>
              </div>
            </div>
          ) : (
            <div className="backs">
              <button type="button" className={`back back--own${own ? " is-on" : ""}`} aria-pressed={own} onClick={() => (picture && !own ? setOwn(true) : editPicture())}>
                {picture ? (
                  <>
                    <img className="card__photo" src={picture.image} style={{ objectPosition: `${picture.position}% 50%` }} alt="" draggable={false} />
                    <span className="back__text">{own ? "调整或更换" : "用上传的图片"}</span>
                  </>
                ) : (
                  <>
                    <Icon name="plus" size={16} strokeWidth={2} />
                    上传图片
                  </>
                )}
              </button>
              <div
                className="backs__drawn"
                role="radiogroup"
                aria-label="自带的背景图片"
                onKeyDown={(e) => {
                  const d = { ArrowRight: 1, ArrowLeft: -1, ArrowDown: 4, ArrowUp: -4 }[e.key];
                  if (!d) return;
                  e.preventDefault();
                  const n = AVATAR_KINDS[(AVATAR_KINDS.indexOf(kind) + d + AVATAR_KINDS.length) % AVATAR_KINDS.length];
                  setKind(n);
                  setOwn(false);
                  e.currentTarget.querySelector<HTMLElement>(`[data-kind="${n}"]`)?.focus();
                }}
              >
                {AVATAR_KINDS.map((k) => (
                  <button
                    key={k}
                    type="button"
                    role="radio"
                    data-kind={k}
                    aria-checked={!own && kind === k}
                    aria-label={AVATAR_LABEL[k]}
                    title={AVATAR_LABEL[k]}
                    tabIndex={kind === k ? 0 : -1}
                    className="back"
                    onClick={() => {
                      setKind(k);
                      setOwn(false);
                    }}
                  >
                    <Poster kind={k} />
                  </button>
                ))}
              </div>
            </div>
          )}
          <FileInput inputRef={avatarInput} testId="avatar-file" onFile={setAvatarFile} />
        </div>

        <div>
          <Field label="名字" htmlFor={`${id}-remark`} error={errors.remark}>
            <input
              ref={remarkRef}
              id={`${id}-remark`}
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
          <Field label="说明" htmlFor={`${id}-note`} optional error={errors.note}>
            <input
              id={`${id}-note`}
              className="input"
              value={note}
              autoComplete="off"
              placeholder="例如：主号，常玩监管者"
              aria-invalid={!!errors.note || undefined}
              onChange={(e) => {
                setNote(e.target.value);
                clearError("note");
              }}
              {...imeGuard}
            />
          </Field>
          <Field label="服务器" id={`${id}-mode`}>
            <Segmented
              labelledBy={`${id}-mode`}
              value={mode}
              onChange={(m) => {
                setMode(m);
                clearError("channel");
              }}
              options={[
                { value: "official", label: "官服" },
                { value: "channel", label: "渠道服" },
              ]}
            />
          </Field>
          {mode === "channel" && (
            <Field label="渠道" id={`${id}-ch`} error={errors.channel}>
              <div className="group">
                <button type="button" className="row" aria-labelledby={`${id}-ch ${id}-chosen`} aria-haspopup="dialog" onClick={() => setChooser(true)}>
                  {channelInfo && <Mono text={channelInfo.monogram} size={26} />}
                  <span id={`${id}-chosen`} className={`row__text${channelInfo ? "" : " row__value"}`}>
                    {channelInfo ? channelName(providers, channel) : "选择渠道"}
                  </span>
                  <Icon name="chevron-right" size={16} />
                </button>
              </div>
              {closing && (
                <p className="hint">
                  {closing.over ? `${closing.day}已停运，不能再登录。` : `${closing.day}停运，请尽快转到官服。`}
                  <button type="button" className="link" onClick={() => onClosing(channelInfo!)}>
                    怎么转
                  </button>
                </p>
              )}
            </Field>
          )}
          <Field label="角色平台" id={`${id}-pf`} optional={mode === "channel"}>
            <Segmented
              labelledBy={`${id}-pf`}
              value={platform}
              onChange={(v) => setPlatform(v === platform && mode === "channel" ? null : v)}
              options={[
                { value: "android", label: "安卓" },
                { value: "ios", label: "iOS" },
              ]}
            />
          </Field>
          <p className="hint">
            角色平台只标在卡片上，方便区分，不影响登录。
            {scanOnly ? `${channelInfo?.display_name}只能扫码登录，大约保存三天，到期后要重新扫码。` : mode === "channel" ? "渠道账号在该渠道自己的登录页里登录，夜函不保存密码。" : "账号密码在网易的登录窗口里输入，夜函不接触。"}
          </p>
          {editing && (
            <div className="group" style={{ marginTop: "1rem" }}>
              <div className="row">
                <span className="row__text">
                  保存的登录
                  <span className="row__hint">
                    {savedByScan ? "扫码后由网易的组件保存在本机，大约三天。" : editing.mode === "channel" ? "渠道登录成功后得到的凭据，加密保存在本机。" : "登录窗口勾选「记住账号」后，由网易的组件保存在本机。"}
                  </span>
                </span>
                <button type="button" className="link link--red" onClick={() => void controller.forget(editing)}>
                  清除
                </button>
              </div>
            </div>
          )}
        </div>
      </form>
      <ChannelChooser
        open={chooser}
        onClose={() => setChooser(false)}
        providers={providers}
        recent={recent}
        current={channel}
        onChoose={(c) => {
          setChannel(c);
          clearError("channel");
        }}
        onDetails={onShowDetails}
        onClosing={onClosing}
      />
      <BackgroundEditor ask={ask} onClose={() => setAsk(null)} />
      <PictureCropper source={avatarFile} shape="round" returnFocus={avatarButton} onClose={() => setAvatarFile(null)} onDone={setAvatar} />
    </Sheet>
  );
}
