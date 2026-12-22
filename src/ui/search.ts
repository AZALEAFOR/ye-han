import type { Profile, ProviderInfo } from "../bridge/types";
import { ownershipLine } from "./text";

export function normalize(s: string): string {
  return s
    .normalize("NFKC") // full-width letters → ASCII
    .toLowerCase()
    .replace(/[\s·・\-_]+/g, "");
}

/**
 * Case-insensitive channel search over display name and ProviderInfo.aliases
 * (pinyin, initials, English names, nicknames). Empty query keeps catalog order.
 */
export function searchChannels(providers: ProviderInfo[], query: string): ProviderInfo[] {
  const channels = providers.filter((p) => p.provider.kind === "channel");
  const q = normalize(query);
  if (!q) return channels;
  const scored: { p: ProviderInfo; score: number; i: number }[] = [];
  channels.forEach((p, i) => {
    const names = [p.display_name, p.monogram, ...p.aliases].map(normalize);
    let score = -1;
    for (const n of names) {
      if (n === q) score = Math.max(score, 3);
      else if (n.startsWith(q)) score = Math.max(score, 2);
      else if (n.includes(q)) score = Math.max(score, 1);
    }
    if (score >= 0) scored.push({ p, score, i });
  });
  scored.sort((a, b) => b.score - a.score || a.i - b.i);
  return scored.map((s) => s.p);
}

/** Profile search over remark, note and the provider (ownership) name. */
export function searchProfiles(profiles: Profile[], providers: ProviderInfo[], query: string): Profile[] {
  const q = normalize(query);
  if (!q) return profiles;
  return profiles.filter((p) => {
    const hay = [p.remark, p.note ?? "", ownershipLine(p, providers)];
    if (p.channel) {
      const info = providers.find((x) => x.provider.kind === "channel" && x.provider.channel === p.channel);
      if (info) hay.push(...info.aliases);
    }
    return hay.some((h) => normalize(h).includes(q));
  });
}
