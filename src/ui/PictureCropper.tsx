// Choosing the part of a picture that an avatar or a card shows. Everything happens in this window:
// the picture is never uploaded, and only the finished cut-out is handed on (as a data: address).
import { useCallback, useEffect, useId, useRef, useState, type ReactNode, type RefObject } from "react";
import type { Card } from "../state/store";
import { showToast } from "../state/toasts";
import { Icon } from "./icons/Icon";
import { AVATAR_CUT, CARD_CUT, clampView, isWide, panView, placeOf, sourceRect, viewAt, ZOOM_MAX, zoomView, type CropView, type Size } from "./crop";
import { Sheet } from "./Sheet";

/** What the file dialog offers; the browser engine decodes all of them. */
export const PICTURE_TYPES = "image/png,image/jpeg,image/webp,image/gif,image/bmp,image/avif";
const FILE_MAX = 30 * 1024 * 1024;
/** Width of the preview, sharp enough on scaled screens. */
const PREVIEW_PX = { round: 480, card: 1040 };
/** Larger pictures are drawn from a smaller copy while they move. */
const LIGHT_PX = 2400;
const START: CropView = { x: 0.5, y: 0.5, zoom: 1 };

function paint(canvas: HTMLCanvasElement, picture: ImageBitmap, view: CropView, cut: Size) {
  const ctx = canvas.getContext("2d");
  if (!ctx) return false;
  const r = sourceRect(picture, view, cut);
  ctx.imageSmoothingQuality = "high";
  ctx.clearRect(0, 0, canvas.width, canvas.height);
  ctx.drawImage(picture, r.x, r.y, r.width, r.height, 0, 0, canvas.width, canvas.height);
  return true;
}

/** A file just chosen, or the background an account has, to look at again. */
export type PictureSource = File | Card;

interface Opened {
  source: PictureSource;
  whole: ImageBitmap;
  light: ImageBitmap;
}

async function open(source: PictureSource): Promise<Opened> {
  let whole: ImageBitmap;
  if (source instanceof File) whole = await createImageBitmap(source);
  else {
    const image = new Image();
    image.src = source.image;
    await image.decode();
    whole = await createImageBitmap(image);
  }
  const light = whole.width > LIGHT_PX ? await createImageBitmap(whole, { resizeWidth: LIGHT_PX, resizeQuality: "high" }) : whole;
  return { source, whole, light };
}
function shut(o: Opened) {
  o.whole.close();
  if (o.light !== o.whole) o.light.close();
}

export function PictureCropper({
  source,
  shape,
  over,
  more,
  returnFocus,
  onClose,
  onDone,
  onPlace,
}: {
  source: PictureSource | null;
  /** An avatar, or the background of a card. */
  shape: "round" | "card";
  /** What will be in front of the picture. */
  over?: ReactNode;
  /** More buttons below. */
  more?: ReactNode;
  returnFocus?: RefObject<HTMLElement | null>;
  onClose: () => void;
  onDone: (image: string) => void;
  /** Another part of a wide background that stays as it is, in percent from the left. */
  onPlace?: (position: number) => void;
}) {
  const cut = shape === "round" ? AVATAR_CUT : CARD_CUT;
  const zoomId = useId();
  /** Stays while another picture is being opened. */
  const [picture, setPicture] = useState<Opened | null>(null);
  const [view, setView] = useState(START);
  // The sheet puts the canvas on the page one step after the picture is there: painting waits
  // for both.
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const [canvas, setCanvas] = useState<HTMLCanvasElement | null>(null);
  const attach = useCallback((el: HTMLCanvasElement | null) => {
    canvasRef.current = el;
    setCanvas(el);
  }, []);
  const drag = useRef<{ id: number; x: number; y: number } | null>(null);
  const start = useRef(START);
  const close = useRef(onClose);
  close.current = onClose;

  useEffect(() => {
    if (!source) {
      setPicture(null);
      return;
    }
    drag.current = null;
    let current = true;
    const refuse = (text: string) => {
      showToast({ text, tone: "error" });
      close.current();
    };
    if (source instanceof File && source.size > FILE_MAX) {
      refuse("这张图片太大了，请换一张 30 MB 以内的。");
      return;
    }
    open(source).then(
      (o) => {
        if (!current) return shut(o);
        start.current = source instanceof File ? START : viewAt(o.whole, CARD_CUT, source.position);
        setView(start.current);
        setPicture(o);
      },
      () => {
        if (current) refuse("打不开这张图片，请换一张 PNG、JPG 或 WebP 图片。");
      },
    );
    return () => {
      current = false;
    };
  }, [source]);
  // The one before stays until the next is ready.
  useEffect(() => () => void (picture && shut(picture)), [picture]);

  useEffect(() => {
    if (picture && canvas) paint(canvas, picture.light, view, cut);
  }, [picture, view, canvas, cut]);

  // A strip saved up to 0.1.5 stays whole; only the part that is seen moves.
  const strip = !!picture && !(picture.source instanceof File) && isWide(picture.whole, CARD_CUT);

  const change = (f: (v: CropView, size: Size) => CropView) => {
    if (picture) setView((v) => clampView(f(v, picture.whole), picture.whole, cut));
  };
  /** Distances are parts of the preview's width. */
  const pan = (dx: number, dy: number) => change((v, size) => panView(v, size, cut, dx, dy));
  const zoom = (factor: number) => !strip && change((v) => zoomView(v, v.zoom * factor));

  const loading = !!picture && picture.source !== source;
  const finish = () => {
    if (!picture || loading) return;
    // Looked at and left as it was: packing it again would only cost quality.
    if (!(picture.source instanceof File) && view === start.current) return onClose();
    if (strip) {
      onPlace?.(placeOf(picture.whole, view, cut));
      return onClose();
    }
    const out = document.createElement("canvas");
    out.width = cut.width;
    out.height = cut.height;
    const image = paint(out, picture.whole, view, cut) ? out.toDataURL("image/webp", 0.9) : "";
    if (!image.startsWith("data:image/webp")) {
      showToast({ text: "这张图片没有处理成功，请换一张。", tone: "error" });
      return;
    }
    onDone(image);
    onClose();
  };

  return (
    <Sheet
      open={!!picture}
      onClose={onClose}
      title={shape === "round" ? "调整头像" : "卡片背景"}
      kind="card"
      width={shape === "round" ? 360 : 520}
      initialFocus={canvasRef}
      returnFocus={returnFocus}
      start={
        <button type="button" className="btn btn--sm" onClick={onClose}>
          取消
        </button>
      }
      end={
        <button type="button" className="btn btn--main btn--sm" aria-busy={loading || undefined} onClick={finish}>
          使用
        </button>
      }
    >
      <div className="sheet__body scrolls crop">
        <div className={`crop__stage crop__stage--${shape}`}>
          <canvas
            ref={attach}
            className="crop__view"
            width={PREVIEW_PX[shape]}
            height={(PREVIEW_PX[shape] * cut.height) / cut.width}
            tabIndex={0}
            role="img"
            aria-label={`${shape === "round" ? "头像" : "背景"}预览。拖动或用方向键移动${strip ? "" : "，滚轮或加减键缩放"}。`}
            onPointerDown={(e) => {
              if (e.button !== 0) return;
              e.currentTarget.setPointerCapture?.(e.pointerId);
              drag.current = { id: e.pointerId, x: e.clientX, y: e.clientY };
            }}
            onPointerMove={(e) => {
              const from = drag.current;
              if (!from || from.id !== e.pointerId) return;
              const width = e.currentTarget.getBoundingClientRect().width || 1;
              pan((e.clientX - from.x) / width, (e.clientY - from.y) / width);
              drag.current = { id: from.id, x: e.clientX, y: e.clientY };
            }}
            onPointerUp={() => (drag.current = null)}
            onPointerCancel={() => (drag.current = null)}
            onWheel={(e) => zoom(Math.exp(-e.deltaY * 0.0015))}
            onKeyDown={(e) => {
              const step = 0.04;
              if (e.key === "ArrowLeft") pan(step, 0);
              else if (e.key === "ArrowRight") pan(-step, 0);
              else if (e.key === "ArrowUp") pan(0, step);
              else if (e.key === "ArrowDown") pan(0, -step);
              else if (e.key === "+" || e.key === "=") zoom(1.1);
              else if (e.key === "-") zoom(1 / 1.1);
              else return;
              e.preventDefault();
            }}
          />
          {over}
        </div>
        {!strip && (
          <div className="crop__zoom">
            <label htmlFor={zoomId}>缩放</label>
            <input
              id={zoomId}
              type="range"
              className="range"
              min={0}
              max={1}
              step={0.01}
              value={Math.log(view.zoom) / Math.log(ZOOM_MAX)}
              onChange={(e) => {
                const zoomed = ZOOM_MAX ** Number(e.target.value);
                change((v) => zoomView(v, zoomed));
              }}
            />
          </div>
        )}
        <p className="hint">{strip ? "左右拖动，选卡片上要显示的部分。图片本身不变。" : "拖动图片调整位置。图片只保存在本机。"}</p>
        {more && <div className="crop__more">{more}</div>}
      </div>
    </Sheet>
  );
}

/** Choosing a file. The input stays out of sight and out of the Tab order. */
export function FileInput({ inputRef, testId, onFile, onNone }: { inputRef: RefObject<HTMLInputElement | null>; testId: string; onFile: (f: File) => void; onNone?: () => void }) {
  const none = useRef(onNone);
  none.current = onNone;
  useEffect(() => {
    const el = inputRef.current;
    const cancelled = () => none.current?.();
    el?.addEventListener("cancel", cancelled);
    return () => el?.removeEventListener("cancel", cancelled);
  }, [inputRef]);
  return (
    <input
      ref={inputRef}
      type="file"
      hidden
      aria-hidden="true"
      tabIndex={-1}
      data-testid={testId}
      accept={PICTURE_TYPES}
      onChange={(e) => {
        const file = e.target.files?.[0];
        // The same file can be chosen again.
        e.target.value = "";
        if (file) onFile(file);
      }}
    />
  );
}

export interface BackgroundAsk {
  /** What the card has now. */
  card: Card | null;
  /** The rest of the card, to see how both go together. */
  over: ReactNode;
  done: (card: Card | null) => void;
  returnFocus?: RefObject<HTMLElement | null>;
}

/** 「更换背景」: choose a picture, move it, or take it away. Without one it starts with the file
 *  dialog. */
export function BackgroundEditor({ ask, onClose }: { ask: BackgroundAsk | null; onClose: () => void }) {
  const [file, setFile] = useState<File | null>(null);
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => {
    setFile(null);
    if (ask && !ask.card) input.current?.click();
  }, [ask]);
  return (
    <>
      <FileInput inputRef={input} testId="card-file" onFile={setFile} onNone={() => ask && !ask.card && !file && onClose()} />
      <PictureCropper
        source={ask ? (file ?? ask.card) : null}
        shape="card"
        over={ask?.over}
        more={
          ask?.card && (
            <>
              <button type="button" className="btn btn--sm" onClick={() => input.current?.click()}>
                <Icon name="picture" size={16} strokeWidth={1.7} />
                更换图片
              </button>
              <button
                type="button"
                className="link link--red"
                onClick={() => {
                  ask.done(null);
                  onClose();
                }}
              >
                移除背景
              </button>
            </>
          )
        }
        returnFocus={ask?.returnFocus}
        onClose={onClose}
        onDone={(image) => ask?.done({ image, position: 50 })}
        onPlace={(position) => ask?.card && ask.done({ image: ask.card.image, position })}
      />
    </>
  );
}
