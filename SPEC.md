# Vigil: a fast, custom-styled task manager for Windows

Rust + egui (eframe, glow backend). Replaces Task Manager for Hayden's own use:
it opens instantly and looks like a Palantir Foundry / Blueprint dark operator app.

## v1 features

1. **Overview**: four KPI cards (CPU, Memory, Processes, Uptime) and two live
   history graphs (CPU %, Memory %) covering the last 60 seconds.
2. **Processes**: a table you can sort by Name, PID, CPU, Memory; a search box
   that filters by name or PID; select a row and End task (button or Delete key).
3. **Startup apps**: everything Windows starts at login, with its enabled state,
   and a toggle to enable/disable it.
4. **Instant open**: Vigil lives in the tray. Ctrl+Shift+Esc (through the
   Task Manager redirect) or a tray click shows the already-running window.

Out of scope for v1: GPU, per-process disk and network, services, process tree,
per-core CPU, running elevated.

## Process model and command line

- `vigil` (or `vigil <anything>`, which is how Windows calls it when it
  replaces taskmgr.exe: `vigil.exe "C:\Windows\system32\taskmgr.exe" /4`):
  if another Vigil is running, signal it to show its window and exit at once.
  Otherwise start, show the window, and stay in the tray.
- `vigil --background`: start hidden in the tray (used at login).
- `vigil --autostart on|off`: add/remove `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`
  value `Vigil` = `"<exe>" --background`.
- `vigil --install-hook` / `--uninstall-hook`: set/remove
  `HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\taskmgr.exe`
  value `Debugger` = `"<exe>"`. Needs admin; if not elevated, print a clear
  message and exit non-zero. Never touch HKLM in any other path.
- `vigil --shot <out.png> [--page overview|processes|startup]`: test mode.
  Opens a normal (not tray) window placed off-screen at (-4000,-4000), size
  1280x800, waits ~2 s for data, saves a screenshot with
  `ViewportCommand::Screenshot` to the PNG, and exits. Does not touch the
  single-instance lock.
- Single instance: named mutex `Local\Vigil.Instance`, named auto-reset event
  `Local\Vigil.Show`. The second instance calls `AllowSetForegroundWindow(ASFW_ANY)`
  then `SetEvent` and exits.
- The running instance has a thread waiting on the event. On signal it shows
  the window straight through Win32 (`ShowWindow(SW_SHOW)`, restore if
  minimized, `SetForegroundWindow`) using the HWND from raw-window-handle,
  then requests a repaint. Do not rely on egui viewport commands to show a
  hidden window: eframe does not run `update` while the window is hidden.
- Closing the window (X or Esc) hides it; it does not quit. The tray menu has
  "Open Vigil" and "Quit". Left-click on the tray icon shows the window.
- Tray icon: draw a small RGBA icon in code (teal ring on dark), no asset files.

## Sampling

- A background sampler thread owns `sysinfo::System` and publishes an
  `Arc<Mutex<Snapshot>>`.
- Always (1 Hz): global CPU %, memory used/total, uptime, process count. Push
  into 60-entry ring buffers for the graphs.
- Only while the window is visible: full process refresh (name, pid, cpu %,
  memory working set). When the window is shown, refresh immediately and again
  ~300 ms later so CPU % has two samples, then every 1 s.
- Per-process CPU % is normalized to the whole machine (divide sysinfo's value
  by the logical core count) so it matches Task Manager.

## Startup apps

Sources, each shown with its source label:
- `HKCU\...\CurrentVersion\Run` (label "Registry · User")
- `HKLM\...\CurrentVersion\Run` and `HKLM\SOFTWARE\WOW6432Node\...\Run` (label "Registry · Machine")
- `%APPDATA%\Microsoft\Windows\Start Menu\Programs\Startup` (label "Startup folder · User")
- `%ProgramData%\Microsoft\Windows\Start Menu\Programs\StartUp` (label "Startup folder · All users")

Enabled state comes from the matching `...\Explorer\StartupApproved\Run`,
`Run32` or `StartupFolder` key (same hive as the entry). The value is 12 bytes;
first byte with bit 0 clear (0x02, 0x06) = enabled, bit 0 set (0x03, 0x07) =
disabled; no value = enabled. Toggling writes `0x02` + 11 zero bytes (enable)
or `0x03` + 3 zero bytes + the current FILETIME (8 bytes, little-endian)
(disable), the same as Task Manager. Machine-level entries need admin: if the
write fails, show the error inline on that card; never crash. Parsing and
encoding of these bytes is pure code with unit tests.

## Style: Foundry dark

References: `docs/reference/*.png` (an internal Foundry app shown at AIPCon)
and Blueprint's dark theme (github.com/palantir/blueprint). Calm, dense,
utilitarian: flat dark grays, hairline borders, small muted uppercase labels,
a single teal accent, colored "intent" tags. No gradients, no shadows beyond
a 1 px border, corner radius 3-4 px.

All values live in `src/theme.rs` as one `Theme` struct so Hayden can restyle
everything from one file.

Palette:
| token | hex | use |
|---|---|---|
| bg | #16181B | main content background |
| chrome | #1B1D20 | top bar and sidebar |
| surface | #212428 | cards, table header, panels |
| raised | #2A2E33 | hover, selected nav row, inputs |
| border | #2F343A | hairlines, card borders |
| text | #E5E8EB | primary text |
| text_muted | #8A9099 | labels, captions |
| text_faint | #5C636C | disabled, placeholder |
| accent | #2D9C88 | teal: active tab underline, primary buttons, graph lines, selection border |
| accent_text | #5CC2AE | teal text on dark |
| accent_tint | #1E3A36 | selected row / tag background |
| success | #32A467 | "Enabled" / running tags (text), tint #1D3A2A |
| warning | #EC9A3C | high usage, tint #3D2C17 |
| danger | #E76A6E | errors, End task text; button fill #A63A3B |

Type: Segoe UI loaded at runtime from `C:\Windows\Fonts` (segoeui.ttf body,
seguisb.ttf semibold); keep egui's default fonts as fallback. Icons: glyphs
from `Segoe Fluent Icons` (`SegoeIcons.ttf`, fall back to
`segmdl2.ttf`) loaded as a third font family; if neither loads, draw no icon.
Sizes: body 13, small/caption 11, uppercase section labels 11 with letter
spacing, page title 18 semibold, KPI value 22 semibold.

Layout (see app_210.png):
- **Top bar** (44 px, chrome): app glyph + "VIGIL" muted small caps, then the
  page title in semibold, then muted "Updated just now" with a refresh icon.
  Right side: search box (only on Processes) with a magnifier icon,
  raised fill, border, 220 px wide.
- **Sidebar** (190 px, chrome, right hairline): uppercase section label
  "SYSTEM", then nav rows Overview / Processes / Startup apps, each with an
  icon. Selected row: raised fill and text color; others muted. Footer pinned
  to the bottom in faint text: host name and "Up 3 d 4 h".
- **Overview**: a row of 4 equal KPI cards (surface, border, radius 4, 12 px
  padding): icon + muted label on top, big value, faint caption under
  ("8 logical cores", "11.2 of 23.7 GB", "312 running", "since Mon 9:14").
  Below, two graph panels side by side with a header line (label + current
  value), faint horizontal grid lines at 25/50/75 %, teal line with a 15 %
  alpha teal fill under it, 60 s window. CPU card value turns warning color
  above 85 %.
- **Processes**: a toolbar row: "312 processes" muted, the selected process
  name when there is one, then on the right an End task button (danger fill,
  disabled look when nothing is selected). Table: header row on surface with
  uppercase muted 11 px column labels and a sort arrow on the active column;
  rows 28 px with hairline separators; hover = raised; selected = accent_tint
  fill with a 2 px accent bar on the left. CPU and Memory cells show the value
  right-aligned plus a thin (3 px) progress bar under or beside it in accent
  (warning when CPU > 50 % of the machine). Use egui's virtualized row
  rendering (`ScrollArea::show_rows`) so 400 rows stay cheap. Default sort:
  CPU descending. Refuse to end critical processes (System, Idle, smss, csrss,
  wininit, winlogon, services, lsass, and Vigil itself) with an inline message.
  End-task failures (access denied) show inline in danger color for ~4 s.
- **Startup apps**: a summary tile row like the "TOTAL / EXPIRED / EXPIRING"
  tiles in app_226.png: "TOTAL n", "ENABLED n", "DISABLED n" (the TOTAL tile
  uses accent_tint fill). Then a list of cards like the warranty list: name in
  semibold + an intent tag (Enabled = success, Disabled = muted gray), and a
  second line of label/value pairs: uppercase faint labels SOURCE and COMMAND
  with values under them (command elided to one line, full text on hover).
  Right side of each card: an outlined Enable/Disable button.
- Tags: small rounded rect (radius 3), tinted fill, colored 11 px text, 6 px
  horizontal padding.

## Code layout

- `src/main.rs`: args, single instance, eframe launch (glow, no persistence).
- `src/theme.rs`: Theme struct, fonts, egui Style/Visuals.
- `src/sampler.rs`: sampler thread + Snapshot + ring buffer.
- `src/startup_apps.rs`: discovery + StartupApproved parse/encode + toggle.
- `src/win.rs`: all `unsafe` Win32 (mutex/event, show window, elevation check,
  IFEO, Run key). Nothing unsafe outside this file.
- `src/tray.rs`: tray icon + menu.
- `src/format.rs`: bytes / percent / duration formatting.
- `src/ui/{mod,shell,overview,processes,startup,widgets}.rs`.

Pure logic (format, ring buffer, sorting/filtering, StartupApproved bytes,
arg parsing, critical-process check) has unit tests. `cargo test` and
`cargo clippy --all-targets -- -D warnings` pass.

Performance targets: release exe cold start to first frame < 300 ms; show
from tray < 50 ms; idle while hidden < 0.5 % of one core.
