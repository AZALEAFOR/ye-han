// 「调整头像」 and 「账号背景」: choose the part of a picture to show. Everything happens in this
// window: the picture is never uploaded, and only the finished cut-out is handed on (as a data:
// address).
import { useCallback, useEffect, useId, useRef, useState, type ReactNode, type RefObject } from "react";
import { showToast } from "../state/toasts";
import { Icon } from "./icons/Icon";
import { Overlay } from "./Overlay";
import { SERIF } from "./serif";
import { AVATAR_CUT, clampView, panView, sourceRect, ZOOM_MAX, zoomView, type CropView, type Size } from "./crop";

/** What the file dialog offers; the browser engine decodes all of them. */
export const PICTURE_TYPES = "image/png,image/jpeg,image/webp,image/gif,image/bmp,image/avif";
const FILE_MAX = 30 * 1024 * 1024;
/** Width of the preview, sharp enough on scaled screens. */
const PREVIEW_PX = { round: 512, card: 1130 };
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

/** A file just chosen, or a finished cut-out (a data: address) to look at again. */
export type PictureSource = File | string;

async function open(source: PictureSource): Promise<ImageBitmap> {
  if (typeof source !== "string") return createImageBitmap(source);
  const image = new Image();
  image.src = source;
  await image.decode();
  return createImageBitmap(image);
}

export function PictureCropper({
  source,
  title = SERIF.adjustAvatar,
  cut = AVATAR_CUT,
  over,
  tools,
  returnFocus,
  onClose,
  onDone,
}: {
  source: PictureSource | null;
  title?: string;
  /** Size of the finished picture. Square ones are shown round. */
  cut?: Size;
  /** What will be in front of the picture. */
  over?: ReactNode;
  /** More buttons, at the left of the foot. */
  tools?: ReactNode;
  returnFocus?: RefObject<HTMLElement | null>;
  onClose: () => void;
  onDone: (image: string) => void;
}) {
  const shape = cut.width === cut.height ? "round" : "card";
  const titleId = useId();
  const zoomId = useId();
  const [picture, setPicture] = useState<ImageBitmap | null>(null);
  /** What `picture` was made from: another one while the next is being opened. */
  const [shown, setShown] = useState<PictureSource | null>(null);
  const [view, setView] = useState(START);
  // The overlay puts the canvas on the page one step after the picture is there: painting
  // waits for both.
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const [canvas, setCanvas] = useState<HTMLCanvasElement | null>(null);
  const attach = useCallback((el: HTMLCanvasElement | null) => {
    canvasRef.current = el;
    setCanvas(el);
  }, []);
  const drag = useRef<{ id: number; x: number; y: number } | null>(null);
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
    if (typeof source !== "string" && source.size > FILE_MAX) {
      refuse("这张图片太大了，请换一张 30 MB 以内的。");
      return;
    }
    open(source).then(
      (bitmap) => {
        if (!current) return bitmap.close();
        setView(START);
        setPicture(bitmap);
        setShown(source);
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
  useEffect(() => () => picture?.close(), [picture]);

  useEffect(() => {
    if (picture && canvas) paint(canvas, picture, view, cut);
  }, [picture, view, canvas, cut]);

  const change = (f: (v: CropView, size: Size) => CropView) => {
    if (picture) setView((v) => clampView(f(v, picture), picture, cut));
  };
  /** Distances are parts of the preview's width. */
  const pan = (dx: number, dy: number) => change((v, size) => panView(v, size, cut, dx, dy));
  const zoom = (factor: number) => change((v) => zoomView(v, v.zoom * factor));

  const finish = () => {
    if (!picture || shown !== source) return;
    // Looked at and left as it was: packing it again would only cost quality.
    if (typeof source === "string" && view === START) return onClose();
    const out = document.createElement("canvas");
    out.width = cut.width;
    out.height = cut.height;
    const image = paint(out, picture, view, cut) ? out.toDataURL("image/webp", 0.9) : "";
    if (!image.startsWith("data:image/webp")) {
      showToast({ text: "这张图片没有处理成功，请换一张。", tone: "error" });
      return;
    }
    onDone(image);
    onClose();
  };

  return (
    <Overlay open={!!picture} onClose={onClose} variant="dialog" width={shape === "round" ? 340 : 492} labelledBy={titleId} initialFocus={canvasRef} returnFocus={returnFocus} className="panel cropper">
      <header className="panel__head panel__head--center">
        <h2 id={titleId} className="panel__title serif">
          {title}
        </h2>
        <button type="button" className="iconbtn panel__close" aria-label="关闭" data-tip="关闭" data-tip-align="end" onClick={onClose}>
          <Icon name="close" size={18} />
        </button>
      </header>
      <div className={`cropper__stage cropper__stage--${shape}`}>
        <canvas
          ref={attach}
          className="cropper__view"
          width={PREVIEW_PX[shape]}
          height={(PREVIEW_PX[shape] * cut.height) / cut.width}
          tabIndex={0}
          role="img"
          aria-label={`${shape === "round" ? "头像" : "背景"}预览。拖动或用方向键移动，滚轮或加减键缩放。`}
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
        {shape === "card" && <div className="cropper__band" aria-hidden="true" />}
      </div>
      <div className="cropper__zoom">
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
      <p className="cropper__hint">拖动图片调整位置。{shape === "card" && "主页只显示两条虚线之间的部分。"}图片只保存在本机。</p>
      <div className="form__foot">
        {tools && <div className="cropper__tools">{tools}</div>}
        <button type="button" className="quiet quiet--lg" onClick={onClose}>
          取消
        </button>
        <button type="button" className="goldbtn" aria-busy={(!!picture && shown !== source) || undefined} onClick={finish}>
          <span className="serif">使用</span>
        </button>
      </div>
    </Overlay>
  );
}
