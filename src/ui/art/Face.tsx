// Round pictures: an account's sign or own picture, and the letter of a channel.
import { memo } from "react";
import type { AvatarKind } from "../../bridge/types";
import { rem } from "../scale";
import { MOTIF } from "./motifs";

export const Face = memo(function Face({ kind, image, size = 38 }: { kind: AvatarKind; image?: string | null; size?: number }) {
  const box = { width: rem(size), height: rem(size) };
  if (image) return <img className="face" style={box} src={image} alt="" draggable={false} />;
  return (
    <span className={`face k-${kind}`} style={box} aria-hidden="true">
      <svg viewBox="0 0 100 100" fill="currentColor">
        {MOTIF[kind]}
      </svg>
    </span>
  );
});

/** Channels are named by a letter only: no third-party marks. */
export function Mono({ text, size = 38 }: { text: string; size?: number }) {
  return (
    <span className="face face--mono" style={{ width: rem(size), height: rem(size), fontSize: rem(size * 0.42) }} aria-hidden="true">
      {text}
    </span>
  );
}
