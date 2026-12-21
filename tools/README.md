# tools/

Stand-alone QA tools. Each tool is its own Cargo project with its own `[workspace]`
table; the root workspace excludes `tools/`, so nothing here is linked into the app
or shipped in the installer.

## window-sentinel

Evidence recorder for the hard requirement "夜函 never shows a console window"
(see `docs/qa/windows.md` for the full procedure and results tables).

### Build

```powershell
$rustBin = Join-Path $env:LOCALAPPDATA 'Programs\Rust\1.100.1-x86_64-pc-windows-msvc\bin'
$env:Path = "$rustBin;$env:Path"
cd tools\window-sentinel
cargo build --release
# binaries: target\release\window-sentinel.exe, target\release\sentinel-selftest.exe
cargo test --release -- --nocapture      # unit tests + end-to-end self-test (needs a desktop session)
```

### Commands

```text
window-sentinel record --watch <glob> [--watch <glob>...] [--third-party <glob>...]
                       [--seconds N] [--out report.jsonl] [--stop-file path]
                       [--ready-file path] [--strict] [--poll-ms 5]
window-sentinel subsystem <exe>          # prints GUI / CUI / OTHER(n) from the PE header
window-sentinel summarize <report.jsonl> # human summary + verdict
```

Exit codes: `0` no violation (for `subsystem`: the image is GUI), `2` violation
(for `subsystem`: not GUI), `1` tool error.

* `--watch` is a case-insensitive glob on the process image name (`yehan.exe`,
  `夜函*-setup.exe`, `uninstall.exe`, `Au_.exe`). Matching processes plus all their
  descendants form the **watched tree**. Processes already running when recording starts
  are included (reported as `baseline_tree_process`).
* `--third-party` marks a subtree inside the watched tree as third-party
  (e.g. `FeverGamesLauncher.exe`, `dwrg.exe`). Console activity there is recorded as
  `third_party_console`, not as our violation — but the path cannot be marked
  end-to-end passed while it happens.
* `--stop-file` ends recording as soon as the file appears (the file must not exist at
  start). `--ready-file` is written once hooks and the baseline are in place; scripts
  should wait for it before driving the scenario.
* `--strict` turns every *new* console window anywhere on the desktop (outside the
  watched tree, outside the sentinel's own launchers) into a violation. Use it on the
  clean QA desktop; it covers attribution gaps (e.g. Windows Terminal as default
  terminal hosting a console in its own process).

### What is recorded (JSON lines)

| type | meaning |
|---|---|
| `start` / `end` | options, ignored pids, counters, poll-interval statistics |
| `window` | `create`/`show`/`foreground`/`destroy` of a top-level window: QPC time (`t_ms`), UTC, event tick, hwnd, class, pid, tid, image path, visible, rect, category (`tree`/`third_party`/`ignored`/`foreign`). Titles only for `tree`/`third_party` windows. |
| `window_gone` | an event for a window already destroyed when processed (nothing readable) |
| `process_start` / `process_exit` | every process appearing/disappearing during the recording: pid, ppid, image name, path, creation FILETIME, category |
| `violation` | `console_window`, `cui_window`, `console_process`, `cui_process`, `foreign_console_window` (strict only) |
| `foreign_console_window` | non-strict: a new console window outside the tree, for manual review |
| `third_party_console` | console activity inside a `--third-party` subtree |
| `warning` | e.g. `subsystem_unknown` (a tree process exited before its image could be read) |

Violations:

1. a window of class `ConsoleWindowClass`, `CASCADIA_HOSTING_WINDOW_CLASS` or
   `PseudoConsoleWindow` owned by the watched tree (conhost/OpenConsole windows are
   attributed through their parent);
2. any window of the watched tree whose owning image is a console-subsystem PE
   (`Subsystem == 3`);
3. any process in the watched tree whose image is `cmd.exe`, `conhost.exe`,
   `powershell.exe`, `powershell_ise.exe`, `pwsh.exe`, `OpenConsole.exe`,
   `WindowsTerminal.exe`, `wt.exe`, `wscript.exe`, `cscript.exe`, `mshta.exe` —
   **even if it never draws** (e.g. started with `CREATE_NO_WINDOW`);
4. any other process in the watched tree whose image is a console-subsystem PE
   (ARCHITECTURE: no child process may be a console program).

### The sentinel is itself a console program

`window-sentinel.exe` is a CUI program and is normally started from PowerShell or
Windows Terminal. That is fine and does not pollute the evidence:

* window hooks are installed with `WINEVENT_SKIPOWNPROCESS`, so the sentinel's own
  windows are never reported;
* at start it walks its own parent chain (sentinel → shell → terminal → …, validated by
  creation time) and records those pids as `ignored_pids`; they can never become roots
  of the watched tree, even if a `--watch` glob matches them (e.g. `--watch pwsh.exe`);
* only the watched tree is judged. A console window the tester already had open
  produces at most `foreground` events with category `ignored`/`foreign`, never a
  violation (and not a `foreign_console_window`, which needs a create/show event).

Start the sentinel **before** the scenario, from a terminal that is already open, and
leave that terminal alone while the scenario runs. Do not start the app from that
terminal (it would become a child of the ignored shell's console); start it via
Explorer / the shortcut as described in `docs/qa/windows.md`.

### Method limits

* Out-of-context WinEvents are queued and processed asynchronously. A window that is
  created and destroyed before the sentinel handles the event can no longer be queried
  (`window_gone`, class unknown). The 5 ms process poller compensates: a console window
  cannot exist without a console process (`cmd.exe`, `conhost.exe`, …) and those
  normally live far longer than 5 ms, so they are recorded as `console_process`.
  When a window event arrives for a pid the poller has not yet seen, the sentinel takes
  an extra snapshot immediately.
* The poller runs on a high-resolution waitable timer with a fixed 5 ms cadence, but one
  Toolhelp snapshot itself costs ~2 ms (more under load). Measured on the dev machine:
  average gap 5.3–5.5 ms, worst gap 6.6–39 ms; with a coarse `thread::sleep` (earlier
  build, machine busy compiling) it was 9–25 ms average / up to 77 ms worst. Every
  report states its real numbers in `end.poll_gap_avg_ms` / `poll_gap_max_ms` /
  `snapshot_max_ms` — read them before trusting a clean result.
* `conhost.exe` is itself a GUI-subsystem image; it is caught by name, not by the PE check.
* A process that starts and exits entirely between two polls (see the gap numbers above) can be missed
  by the poller. If its parent was missed too, descendants cannot be attributed to the
  tree. That is why the procedure combines both channels and a screen recording.
* PID reuse is handled by creation-time ordering; a PID recycled within one poll
  interval is detected by a changed image name or parent PID only.
* Toolhelp gives the image name only; paths come from `QueryFullProcessImageNameW`,
  which fails for protected or already-exited processes (`path: null`).
* With Windows Terminal set as the default terminal, a console window may be hosted by
  `WindowsTerminal.exe` outside our tree; the `console_process` record for the client
  still fires, and `--strict` flags the new terminal window itself.
