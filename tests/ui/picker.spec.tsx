import { afterEach, describe, expect, it, vi } from "vitest";
import { useRef, useState } from "react";
import { cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { Profile } from "../../src/bridge/types";
import { mockProviders } from "../../src/dev/mockBackend";
import { ProfilePicker } from "../../src/ui/ProfilePicker";

const providers = mockProviders();
const base = { avatar_image: null, note: null, sort_order: 0, created_at: 0, updated_at: 0, last_selected_at: null, last_confirmed_at: null, deleted_at: null };
const profiles: Profile[] = [
  { ...base, id: "a", remark: "晚枫", mode: "official", channel: null, role_platform: "android", avatar: "moon" },
  { ...base, id: "b", remark: "雾岛", mode: "official", channel: null, role_platform: "ios", avatar: "swallow" },
  { ...base, id: "c", remark: "来信", mode: "channel", channel: "bilibili", role_platform: null, avatar: "envelope" },
];

function Harness({ onSelect }: { onSelect: (p: Profile) => void }) {
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLButtonElement>(null);
  return (
    <>
      <button ref={ref} onClick={() => setOpen(true)}>
        打开选择器
      </button>
      <ProfilePicker
        open={open}
        onClose={() => setOpen(false)}
        anchor={ref}
        profiles={profiles}
        providers={providers}
        games={[{ pid: 7, since: 0, stage: "lobby", request_id: 1, provider: { kind: "official" }, profile_id: "b" }]}
        currentId="a"
        channelMode={false}
        readOnly={false}
        onSelect={onSelect}
        onAdd={() => {}}
        onManage={() => {}}
        onPickChannel={() => {}}
      />
    </>
  );
}

afterEach(cleanup);

describe("profile picker keyboard", () => {
  it("arrows move, Enter selects, the panel closes and focus returns to the trigger", async () => {
    const user = userEvent.setup();
    const onSelect = vi.fn();
    render(<Harness onSelect={onSelect} />);
    const trigger = screen.getByRole("button", { name: "打开选择器" });
    await user.click(trigger);
    const search = await screen.findByRole("searchbox", { name: "搜索账号" });
    await waitFor(() => expect(document.activeElement).toBe(search));

    await user.keyboard("{ArrowDown}");
    expect(document.activeElement?.textContent).toContain("晚枫");
    await user.keyboard("{ArrowDown}");
    expect(document.activeElement?.textContent).toContain("雾岛");
    await user.keyboard("{ArrowDown}");
    expect(document.activeElement?.textContent).toContain("来信");
    await user.keyboard("{ArrowUp}");
    expect(document.activeElement?.textContent).toContain("雾岛");
    await user.keyboard("{Enter}");

    expect(onSelect).toHaveBeenCalledTimes(1);
    expect(onSelect.mock.calls[0][0].id).toBe("b");
    expect(document.activeElement).toBe(trigger);
  });

  it("Esc closes without selecting and returns focus to the trigger", async () => {
    const user = userEvent.setup();
    const onSelect = vi.fn();
    render(<Harness onSelect={onSelect} />);
    const trigger = screen.getByRole("button", { name: "打开选择器" });
    await user.click(trigger);
    await screen.findByRole("dialog", { name: "切换账号" });
    await user.keyboard("{ArrowDown}");
    await user.keyboard("{Escape}");
    expect(onSelect).not.toHaveBeenCalled();
    expect(document.activeElement).toBe(trigger);
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });

  it("search covers remark, note and provider name", async () => {
    const user = userEvent.setup();
    render(<Harness onSelect={() => {}} />);
    await user.click(screen.getByRole("button", { name: "打开选择器" }));
    await user.type(await screen.findByRole("searchbox", { name: "搜索账号" }), "哔哩");
    expect(screen.getByText("来信")).toBeTruthy();
    expect(screen.queryByText("晚枫")).toBeNull();
  });

  it("marks accounts whose game is open", async () => {
    const user = userEvent.setup();
    render(<Harness onSelect={() => {}} />);
    await user.click(screen.getByRole("button", { name: "打开选择器" }));
    await screen.findByRole("dialog", { name: "切换账号" });
    expect(screen.getByRole("button", { name: /雾岛/ }).textContent).toContain("游戏中");
    expect(screen.getByRole("button", { name: /晚枫/ }).textContent).not.toContain("游戏中");
  });
});
