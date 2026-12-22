// Dev-only contact sheet for reviewing the brass line-art (`?sheet`).
import type { IconName } from "../ui/icons/Icon";
import { Icon } from "../ui/icons/Icon";
import { AVATAR_KINDS, BrokenSealEnvelope, CompassMark, FeatherMark, LogoMark, Medallion, MonogramSeal, Ornament } from "../ui/icons/Brass";

const ICONS: IconName[] = ["gear", "minimize", "close", "chevron-down", "chevron-right", "check", "plus", "arrow", "search", "grip", "edit", "remove", "undo", "folder", "info", "refresh", "alert", "back"];
const SEALS = ["哔", "米", "华", "O", "v", "荣", "43", "Q", "微", "九", "奇", "百", "联", "果"];
const row = { display: "flex", gap: 16, alignItems: "center", flexWrap: "wrap" } as const;

export function IconSheet() {
  return (
    <div style={{ padding: 24, display: "grid", gap: 20, color: "#C9A46A", background: "#0D1E21", minHeight: "100vh", alignContent: "start" }}>
      <div style={row}>
        <LogoMark size={90} />
        <FeatherMark size={120} />
        <CompassMark size={130} />
        <CompassMark size={130} framed={false} />
        <BrokenSealEnvelope width={200} />
        <Ornament width={40} />
        <MonogramSeal text="网" size={84} />
        <MonogramSeal text="43" size={84} />
      </div>
      {/* sizes used in the app */}
      <div style={row}>
        <LogoMark size={25} />
        <LogoMark size={22} />
        <FeatherMark size={26} />
        <CompassMark size={42} />
        <CompassMark size={42} framed={false} />
        <BrokenSealEnvelope width={70} />
        <Ornament />
        {AVATAR_KINDS.map((k) => (
          <Medallion key={k} kind={k} size={42} />
        ))}
      </div>
      <div style={row}>
        {AVATAR_KINDS.map((k) => (
          <Medallion key={k} kind={k} size={30} />
        ))}
        {AVATAR_KINDS.map((k) => (
          <Medallion key={k} kind={k} size={50} />
        ))}
      </div>
      <div style={row}>
        {SEALS.map((m) => (
          <MonogramSeal key={m} text={m} size={30} />
        ))}
        <MonogramSeal text="网" size={42} />
        <MonogramSeal text="哔" size={24} />
      </div>
      <div style={row}>
        {AVATAR_KINDS.map((k) => (
          <Medallion key={k} kind={k} size={84} />
        ))}
      </div>
      <div style={{ display: "grid", gridTemplateColumns: "repeat(5, 12.5rem)", gap: 20 }}>
        {AVATAR_KINDS.map((k) => (
          <Medallion key={k} kind={k} size={200} />
        ))}
      </div>
      <div style={{ ...row, color: "#EAE5E0" }}>
        {ICONS.map((n) => (
          <Icon key={n} name={n} size={28} />
        ))}
      </div>
    </div>
  );
}
