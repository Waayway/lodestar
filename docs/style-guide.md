# Lodestar style guide

How the dashboard looks and why, and the components it is built from. The code is the
source of truth for values: tokens in `web/src/styles/tokens.css`, their Tailwind mapping in
`web/src/styles/base.css`, components in `web/src/components/`. This guide explains them; keep
the two in step. The approved design is "Rail":
`lodestar-ui-research/designs/2-rail/DIRECTION.md` and its addenda (`ICONS_ADDENDUM.md`,
`APPLY_ADDENDUM.md`, `APPLY_STATE_ADDENDUM.md`, `SERVICES_ADDENDUM.md`), ported from the
prototype's raw CSS into Tailwind utilities and `@theme` tokens — never copy its `style.css`
hex or class names directly. It replaced the "Control Room" console palette
(`docs/plans/2026-12-08-control-room-mockup.html`, now historical).

## Character

"Rail": the dashboard reads like `git log` for a fleet, not a console — a warm paper page,
quiet grey rows, and a single terracotta accent reserved for the one action and for
selection. Healthy rows are quiet text; a broken or moving one is the loud thing on the
screen. State colours are the only saturated colours on the page, and they always come with
an icon and words, never colour alone. No stat tiles, no monument numbers, no icon-per-row
decoration — counts fold into a plain sentence ("12 machines · 2 updating · 1 needs
attention") the way `docs/style-guide.md`'s own `view-sub` line always has.

Rail ships **one palette**: a light register, the mirror image of Control Room's dark-only
choice. The three blocks in `tokens.css` carry the same values, kept that way (as Control
Room did for a light palette) so a dark Rail palette can be dropped in later. The theme
mechanism (`<html data-theme>` over `prefers-color-scheme`, `lib/theme.ts`) is kept; the theme
toggle is not shown until there is a dark palette for it to switch to.

## Colour tokens

Defined as CSS custom properties on `:root`, mapped into Tailwind `@theme` so components
use utilities (`bg-panel`, `text-muted`, `border-line`, `bg-ok-soft`, `text-unstable`, ...),
never raw hex. Token *names* are kept from Control Room (so every existing utility class
still works); only their *values* — and a handful of new tokens Rail needs — changed.

| Token | Value | Role |
| --- | --- | --- |
| `--bg` | `#eef0f3` | Page |
| `--panel` | `#ffffff` | Cards, table box, dialogs, sheet, the channel strip |
| `--panel-2` / `--panel-alt` | `#f6f7f9` | Zebra/toolbar surface: table header, row hover |
| `--chip` | `#f6f7f9` | Hash chips, service tiles, audit icons, hover fill |
| `--fg` | `#15181c` | Text (Rail's "ink") |
| `--muted` | `#51575f` | Secondary text ("ink-2") |
| `--faint` | `#64686d` | The dimmest tier ("ink-3"): meta text, table headers, sub-notes |
| `--line` | `#dfe3e8` | Borders and the rules between rows ("border") |
| `--line-soft` | `#e8eaed` | A touch lighter than `--line` (audit rows, the updates list) |
| `--border-strong` | `#c7cdd5` | A touch *more* visible than `--line` (hairline-strong accents) |
| `--accent` | `#a8440f` | The one accent: buttons, the logo mark, the tab underline, focus ring |
| `--accent-soft` | `#fbece3` | Accent wash |
| `--mark-bg` / `--mark-fg` | `#a8440f` / `#ffffff` | Logo square and its star |
| `--ok` / `--ok-soft` | `#1a7a4c` / `#e9f5ee` | Applied, online, up to date |
| `--warn` / `--warn-soft` | `#8a5a00` / `#fbf1dc` | Skipped, behind, dirty, agent not answering |
| `--bad` / `--bad-soft` | `#b31c12` / `#fbeae8` | Failed, needs attention, disconnected |
| `--info` / `--info-soft` | `#1d5ea3` / `#e8f1fb` | Building, connecting, queued (Rail's "building") |
| `--off` / `--off-soft` | `#6b7077` / `#eef0f3` | Off, quiet-by-design |
| `--hetzner`, `--nix`, `--stable`, `--unstable` | `#64686d`-ish (neutral) | Rail keeps role/location/channel as plain text, never a tinted chip — these stay neutral ink tones, not a colour code |
| `--btn-bg` / `--btn-fg` / `--btn-line` | `#a8440f` / `#ffffff` / `#a8440f` | Solid button |
| `--log-bg` | `#14171b` | The one deliberately dark surface: the log pane |
| `--log-fg` / `--log-ink-dim` | `#cdd3da` / `#868d97` | Log text, dimmer line numbers |
| `--log-phase` / `--log-cmd` | `#e3b24f` | Phase marker lines in the log |
| `--log-error` / `--log-ok` | `#ff8f80` / `#7cd198` | Error / success lines in the log |
| `--log-border` | `#2a2f36` | Rules inside the log pane |
| `--overlay` | `rgba(10,10,10,.35)` | Behind dialogs and the sheet |

The live log panel's toolbar and "Jump to latest" sit on `--panel`, since the page's button
colours cannot be read on `--log-bg`; text drawn on the log uses the `--log-*` tokens only.

Rail is flat paper, not Control Room's instrument-grid console, so the `<html>` background
texture (the old `--grid` token drove it) was removed rather than recoloured.

**Type weights**: IBM Plex Sans ships 400/500/600 (no 800), so anywhere Control Room used an
extra-bold wordmark or tile number now uses 600 (`font-semibold`), not a browser-synthesised
fake bold.

## Typography

Self-hosted (no font CDN, vendored under `web/src/styles/fonts/`, wired with `@font-face` in
`base.css`): IBM Plex Sans 400/500/600 and IBM Plex Mono 400/500. Tailwind: `font-sans`,
`font-mono`. There is **no third face**.

| Use | Face | Size / weight | Notes |
| --- | --- | --- | --- |
| Wordmark `lodestar` | Sans | 24 px / 600 | `tracking-tight`; the page's only `h1` |
| Section heading | Sans | 12 px / 600 | Sentence case, no tracking, `text-muted`, rule after (not uppercase — Rail's `section.block h2`) |
| Table header | Sans | 10 px / 700 | Uppercase, `tracking-label`, `text-faint`, on `panel-2` |
| Card field label | Sans | 10.5 px / 700 | Uppercase, `tracking-label`, `text-faint` |
| Body | Sans | 13.5 px / 400, line-height 1.5 | |
| Machine name | Sans | 13.5 px / 700 | |
| Labels, pills, buttons (sm) | Sans | 11–12.5 px | Buttons 600 |
| Sub lines, location tag | Sans | 10–12 px | `text-faint` or `text-muted` |
| Hashes, channel names, counts, ages, paths | Mono | 10.5–12.5 px | Slashed zero |
| Apply log | Mono | 12 px, line-height ~1.6 | |

Anything that is a number, a hash or a channel name is mono, so columns of them line up.

## Spacing, radii and the grid

- Page: max width 1240 px, padding 28 px top, `clamp(16px, 4vw, 48px)` sides, 48 px bottom.
  Sections 22 px apart; tiles and cards 12 px apart.
- Cards and tiles: 16 px padding (tiles 14×16), children 10 px apart.
- Table cells 10×12 px, header cells 8×12 px: tighter than the old system, so more machines
  fit on a screen.
- Radii: Rail's two only — `--r` 9 px (`rounded-md`: cards, tables, dialogs, the log pane, the
  logo mark), `--r-sm` 4 px (`rounded-sm`: buttons, badges, hash chips), full round for pills,
  the toggle and status dots.
- Rows are separated by solid 1 px `--line` rules and lift to `--panel-2` under the pointer.
  Nothing is dotted; the grid is the structure.
- No background texture on `<html>`: Rail is flat paper, not Control Room's instrument grid.

## State system

Every state has a colour, an icon and words. The words come from `lib/format.ts`; the
colour and icon come from one table, `lib/tones.ts` (`applyStyle`, `onlineStyle`,
`hostStyle`, `hostStatusStyle`, `roleStyle`, `locationStyle`, `serviceStyle`, `feedStyle`,
`behindTone`, `auditIcon`, and the class maps `toneText`, `toneSoft`, `toneFill`,
`toneStripe`, `toneChip`). Components never keep their own state-to-colour maps. The tones
are `ok`, `info`, `warn`, `bad`, `accent` and `neutral` (muted text on a chip).

| State | Colour | Icon (Lodestar name) | Copy |
| --- | --- | --- | --- |
| Applied | `ok` on `ok-soft` | `Applied` (check) | "Applied" |
| Building | `info` on `info-soft` | `Building` (rotate-cw, spins) | "Applying" |
| Skipped | `warn` on `warn-soft` | `Skipped` (pen-line) | "Skipped: local changes in /path", ... |
| Failed | `bad` on `bad-soft` | `Failed` (circle-x) | "Build failed (exit 1)", "Failed" |
| Never applied / idle / unknown | `muted` on `chip` | `Idle` (circle-dashed) | "Never applied", "Idle", "Unknown" |
| Online | `ok` dot with an `ok-soft` ring | none | "Online" |
| Agent not answering | `warn` | `Unreachable` (wifi-off) | "Agent not answering" |
| Off | `muted` | `Off` (power) | "Off · last seen 2h ago", "Off" |
| Behind | `warn` (`ok` at zero, `muted` unknown) | none | "3 behind", "up to date", "unknown" |
| Dirty | `warn` on `warn-soft`, small pill | none | "dirty" |
| Queued | `info` | `Queued` (clock) | "Queued: sent when atlas comes online" |
| Service up | `ok` on `ok-soft` (`warn` at 1000 ms or slower) | `Up` (circle-check) | "Up · 84 ms" |
| Service down | `bad` on `bad-soft` | `Down` (circle-x) | "Down: HTTP 502", "Down: timed out" |
| Service down, machine off / agent not answering | `warn` on `warn-soft` (the machine is the cause) | `Off` / `Unreachable` | "Down · host off" |
| Service checking | `info` on `info-soft` | `Building` (spins) | "Checking…" |
| Service not checked | `neutral` | `Idle` | "Not checked" |

A machine as a whole has one state, `hostTone`: a running, failed or skipped last apply
wins (also on a machine that is off now), then an agent not answering (`warn`), then off,
then ok when 0 behind, else idle. It drives the summary tiles, the row stripe and the row's
one status cell, so a machine is never "fine" in one and "needs attention" in another:

- *updating*: `hostTone` is running;
- *need attention* (`needsAttention`): failed, skipped or agent not answering;
- *up to date*: the rest that are 0 behind, on or off (`fleetCounts`).

### One status per machine

`hostStatus(host, now)` turns `hostTone` into the single line the Status cell shows, in the
order the mockup sets — what is happening or broken beats where the machine stands:

| Order | When | Drawn as |
| --- | --- | --- |
| 1 | an apply is running | `info` badge, "Applying" (spins) |
| 2 | the last apply failed | `bad` badge, "Failed (exit 4)" |
| 3 | the last apply was skipped | `warn` badge, "Skipped: …" |
| 4 | the agent does not answer | `warn` badge, "Agent not answering" |
| 5 | the machine is off | muted text, not a badge: "Off · last seen 2h ago" |
| 6 | nothing is wrong | `ok` badge, "Up to date" at 0 behind, "Applied" when behind after an apply that worked |
| 7 | nothing good is known | `neutral` badge: "Never applied" (behind, no apply), "Unknown" (distance unknown) |

Only cases 6 and 7 carry the quiet `--faint` mono sub-note "11 behind"; anything wrong says the
wrong thing instead of how far behind it is. Off is deliberately the one case that is not a
badge: a machine someone turned off is not asking for attention.

The status cell's tooltip keeps what the dense row no longer prints: the full apply label,
the agent's message, how far behind, the last apply's commit, age and duration, and the last
activation.

The **row stripe** is a 3 px line on the left edge of each machine row in the `hostStyle`
tone: `ok` green, building `info`, skipped and agent not answering `warn`, failed `bad`, off
`neutral` (muted); an idle machine (behind, nothing wrong) has none.

### Role and location

Both are optional, additive fields on `HostView` (`HostRole` is `"server" | "workstation"`;
`location` is a free-form string, so a new site needs no schema change). They come from
`services.lodestar-agent.role` / `.location` through `lodestar.lib.hostsFrom` and `hosts.json`.
A host that sets neither still builds, deploys and renders exactly as before.

| Field | Unset | Drawn as |
| --- | --- | --- |
| `role` | the server glyph | a 22 px `chip` square: `Server` for `server` or unset, `Workstation` (laptop) for `workstation`. Tinted `--nix` on a NixOS machine, `muted` otherwise, so one mark carries both the role and the OS; the OS is in its `aria-label` and `title` ("NixOS server", "macOS workstation"), since the colour alone does not say it. |
| `location` | "home" | a tag under the name: `Home` (house) + the word in `faint` at home, `Cloud` + the word otherwise. `hetzner` gets `--hetzner`; any other site is `faint`, so one named location does not shout louder than the rest. |

Channel pills are not states: their `stable` / `unstable` colours live in `ChannelPill`.

## Icons

UI icons are Lucide (`lucide-react` through preact/compat), imported only from `@/icons`
under Lodestar names, 16 px by default, `aria-hidden` next to text:

`Apply` (play), `Promote` (chevrons-up), `Log` (scroll-text), `Applied` (check),
`Building` (rotate-cw, spins), `Skipped` (pen-line), `Failed` (circle-x), `Idle` (circle-dashed),
`Off` (power), `Unreachable` (wifi-off), `Attention` (triangle-alert), `Machines` (monitor),
`Server` (server), `Workstation` (laptop), `Home` (house), `Cloud` (cloud),
`Channel` (git-branch), `Builds` (hammer), `Activation` (terminal), `Audit` (history),
`Viewer` (user-round), `Queued` (clock), `Services` (layout-grid), `Up` (circle-check),
`Down` (circle-x), `External` (external-link), `LogIn` / `LogOut` (log-in / log-out),
`Close` (x), `ThemeSystem` / `ThemeLight` / `ThemeDark` (sun-moon / sun / moon),
`Forbidden` (shield-off), `Disconnected` (cloud-off), and the toast icons `ToastSuccess` /
`ToastInfo` / `ToastWarning` / `ToastError`. `Icon` is their type.

Brand marks come from Simple Icons through `<BrandIcon brand="nixos" | "apple">`
(`icons/BrandIcon.tsx`, named imports so only these paths are bundled): NixOS in `--nix`,
Apple in `currentColor`. They carry `role="img"` and an `aria-label` ("NixOS", "macOS")
unless `decorative`. Service marks are Simple Icons too, from the small map in
`ServiceIcon` (`jellyfin`, `nextcloud`, `proxmox`, `truenas`, `traefikproxy`, `immich`).
The logo's four-point star is `StarMark`. No emoji.

## Components

Components take typed props (types from `bindings/`); data and actions come only from
`connection/hooks`. `ui/` components accept `className` and are merged with `cn`.

### `ui/` (shadcn primitives in the tokens)

- **Button** `variant: "default" | "outline" | "ghost"`, `size: "default" | "sm" | "icon" |
  "icon-sm"`, `asChild`. Default is the solid accent button for the action; outline sits beside
  it (also used when the action is not needed, e.g. a machine that is up to date); ghost for
  quiet controls. Icon-only buttons need `aria-label`.
- **Badge** `tone: Tone` (`"ok" | "info" | "warn" | "bad" | "accent" | "neutral"`, from
  `lib/tones`). A state on its soft wash. Prefer `StatusBadge` for a bare apply, `HostStatus`
  for a machine.
- **Card**, **CardHeader**: a panel; the header row puts a title left and a note right.
- **Dialog** (+ `Content`, `Header`, `Title`, `Description`, `Footer`, `Close`, `Trigger`),
  **Sheet** (`side`), **Tooltip** (`TooltipProvider` in `App`), **Table** (`boxClassName`
  for the scrolling box; the header sits on `panel-2`, rows get solid `--line` rules and a
  `panel-2` hover), **Toaster** (always Sonner's `light` theme: its dark text cannot be read on the white panel).

### `brand/`

- **Logo** `{ children? }`: the star mark on an accent square and the wordmark in Plex Sans 600
  (`h1`); `children` is the small line under it. **StarMark** `{ className? }`.
- **ThemeToggle**: three icon buttons (system / light / dark) with `aria-pressed`. On no page
  until a dark palette exists.
- **ThemeProvider**: holds the choice, sets `<html data-theme>`, tracks the system.

### `rail/`

The fleet view itself (`DashboardPage`): the commit rail (left) and its inspector (right) for
one selected (repo, channel) at a time — "the commit is the unit" (`DIRECTION.md`). Data comes
from the existing `/api/builds/recent` (`useRecentBuilds`) and the snapshot; no new endpoint.
Selection lives in the URL hash (`lib/railRoute`), so a commit or machine is linkable and
back-able; below 900 px the panes stack (CSS only, same breakpoint `HostTable` already uses):
the rail with the machine list under it, and a selection's detail in place of both.

- **RailPane** `{ repo, channel, channels, channelView, builds, hosts, pair, candidate,
  selection, now, hidden }`: the channel switch (`ChannelSwitcher`), the head commit and its
  live build state (a pulsing row linking to the commit), a row per machine that needs a look
  (`hostProblem`: `bad` for a failed apply, even on a machine that is off, and for an off server;
  `warn` for a skipped apply or a silent agent; an off workstation has none),
  the scrollable commit history (`CommitRow` each), an orphans note for a host whose running
  commit is outside the visible window, and a promote foot (`PromoteDialog`) when the repo has
  a candidate. `hidden` CSS-hides it below 900 px once something is selected (mobile's detail
  view).
- **CommitRow** `{ build: BuildView, kind: BuildKind, pinned, selected, now, onSelect }`: one
  commit — glyph (building/ok/failed/cached), short hash, subject, its pinned machines (in
  the tone of `hostProblem`), age. Shared by the rail's own list and a machine's "newer builds"
  list (`MachineDetail`).
- **RepoAlert** `{ repo, named }`: for a repo whose state is not `ok`, a `warn` alert above the
  rail saying which machine list is shown, with the full error behind "Show the error"; the
  repo switch carries only the short state ("eval failed", "no host list").
- **ChannelSwitcher** `{ channels, active, repo }`: a toggle (`aria-pressed`) per channel in the
  repo; hidden with only one. The repo switch above the rail is the same kind of group.
- **ChannelApplyPrimary** `{ channel, repo?, hosts }`: the one filled primary on the fleet
  screen, "Apply newest · N machines" counting the channel's machines that are not 0 behind
  ("All up to date", disabled, when there are none). It opens a confirmation listing them and
  sends exactly those names (`applyChannel`). Rendered once in the inspector's header
  and a second, small copy in the rail head that only shows below 900 px, so the button stays
  reachable above the commit list when the inspector's header is hidden (below 900 px).
- **InspectorPane** `{ repo, channel, pair, hosts, builds, selection, now }`: nothing
  selected shows the channel's Machines section (`GroupToggle` + `HostTable`, repo-wide — every
  channel's hosts together, as the table always has); a commit selected shows `CommitDetail`; a
  machine selected shows `MachineDetail`; either carries a "← back to …" link (load-bearing below
  900 px, where the detail takes the rail's place). There the header (title, count, apply) is
  hidden, since the rail head carries it, and an opened detail is scrolled into view.
- **CommitDetail** `{ repo, channel, commit, build, hosts, now }`: a live build (`PhaseStepper`,
  `HostStateChips`, `StuckWarning`, `BuildLogPanel` behind "Show live log" — reused from
  `builds/`, not reimplemented) for the commit building now, else each host's recorded result
  (store path, or a failed host's log behind `<details>`), then the machines pinned at that
  commit.
- **MachineDetail** `{ repo, channel, host, builds, now }`: status (`RunningInfo`,
  `BehindCount`, `OnlineState`, `LastApplyInfo`, `ActivationLine`), the builds newer than what
  it runs (`CommitRow`; build results, not git history, so with the running commit outside them
  the heading gives both numbers), tracked versions (`VersionsCell`) and the one primary
  action (`HostActions`).

### `fleet/`

There is no stat-tile component: Rail bans the stat-tile row, so the Services and public Services
pages fold their counts into one plain `text-muted` sentence instead (`ServicesPage`'s `Summary`,
`PublicServicesPage`'s `Summary`); the Fleet page's own counts are the rail's quiet dots and the
inspector's machine table, not a sentence.

- **ChannelStrip** `{ channels, pair: PromoteChannels | null, candidate: string | null, repo? }`:
  all the channels as one strip sized to its content (never full width): each channel's pill,
  the commit at its head, a pulsing `info` dot while the builder works on that head (with
  `sr-only` words beside it, since a dot is colour alone), a quiet ghost "Apply newest" icon
  button (`applyChannel`), and between the promote pair `→ Promote <hash> →`. Without a
  candidate the arrows stay and the button is replaced by "nothing to promote"; a channel with
  no head says "no head". Channels outside the pair follow after a separator. Not on the Fleet
  page today (the rail's own `ChannelSwitcher` + `ChannelApplyPrimary` + `PromoteDialog` cover
  that ground); kept as a primitive other surfaces can still reach for.
- **PromoteDialog** `{ candidate, pair: PromoteChannels, channels, repo?, blocked? }`
  (`PromoteDialog.tsx`): the Promote button and the confirmation behind it, which pins the
  commit it showed when it opened. With `blocked` (`RepoView.promote_blocked`) the button is
  disabled and the reason is written under it.
- **HostTable** `{ hosts, now, promote, mode: GroupMode }`: every machine in sections
  (`groupHosts(hosts, mode)`), each section by channel then name, empty sections left out.
  `"status"` sections are "needs attention", "updating", "off", "ok"; `"type"` sections are
  "servers" and "workstations", a machine that does not say what it is reading as a server, as
  its machine-kind cluster's role glyph does. A section's heading is a slim label in the
  section's own colour with the count beside it (`hostGroupTone`); the type sections stay
  muted, since what a machine is says nothing about its state. An empty state when there are
  no machines. Renders
  the table (from 900 px) and the card list (below 900 px) with the same sections in the same
  order; CSS shows the one that fits.
- **GroupToggle** `{ mode, setMode }`: what the machines table groups by, as two words
  ("Status" / "Type") in a pill like `ThemeToggle`, with `aria-pressed`; it sits in the
  Machines section's heading row (`Section`'s `actions`) and the pick is kept in
  `localStorage` (`lodestar.group`, `lib/groupMode.ts`), defaulting to "Status".
- **UpdatesCard** `{ updates: UpdatesView, now }`: under the channel strip, only when software
  is tracked: each software's latest release, the last run per flake input and an outline
  "Check now" in an `ActGate`.
- **VersionsCell** `{ versions, software }`: `name version` per tracked software; a version
  older than the latest (`lib/versions.ts`) is `warn`. Card layout only.
- **HostRow** `{ host: HostView, now, channelRole }`: one table row, **four columns**:
  **Machine** (`MachineIdentity`), **Status** (`HostStatus`), **Last apply** (`LastApplyInfo`:
  the age in faint mono, plus a queued note) and the actions (log, "Apply newest"). The state
  stripe is on its left edge (`data-tone` is the `hostTone`). The running commit, the checkout
  and the tracked software are **not** in the row: they are in the card layout and the status
  tooltip.
- **HostCard** `{ host: HostView, now, channelRole }`: the same machine as a card below
  900 px, and the place the dense row's detail lives: identity and `HostStatus` on top, then
  Online, Running, Behind, Software, Last apply and Last activation as label/value pairs, and
  the actions full width at the bottom; the same state stripe.
- **HostParts** (`fleet/HostParts.tsx`): the pieces both layouts are built from, so they
  can't drift apart: `MachineIdentity` (the `MachineKindIcons` cluster, then the name, never
  broken and a link to the machine, with its `ChannelPill` beside it), `MachineKindIcons` (role/location/darwin-apple
  per `ICONS_ADDENDUM.md`, always `text-faint`), `HostStatus`, `RunningInfo`, `LastApplyInfo`,
  `ActivationLine`, `HostActions` (`wide` for cards; holds the "Sending" state; its apply is a
  bordered muted `ghost` in rows and cards, and filled only with `primary`, on a machine's own
  view while it is not up to date) and `hostStripe`.
- **StatusBadge** `{ apply: ApplyRecord | null, flakePath? }`: one apply's state on its own
  (the log sheet). A machine's row uses `HostStatus`, which folds the apply, the online state
  and how far behind into one line.
- **OnlineState** `{ host, now }`: dot or icon and the online label. In the card layout and
  beside a service's host; the table row says it through `HostStatus`.
- **ChannelPill** `{ name, role: "stable" | "unstable" | "other" }`: mono pill; the promote
  target is drawn as `stable`, the source as `unstable` (`channelRole`).
- **CommitHash** `{ rev }`: 7 mono characters on a chip, full hash in `title`. The channel
  strip passes `bg-transparent` so its hashes read as plain mono text.
- **BehindCount** `{ behind }`: card layout only.
- **ApplyLogSheet** `{ now }`: the log opened from a row, in `--log-*` colours, following
  the end unless scrolled up; its header shows the apply and the machine's last activation.
- **AuditList** `{ events, now }`: newest audit events, one line and a quieter line each,
  separated by solid `--line-soft` rules.
- **LivePill** `{ feed: FeedStatus }`: Live / Connecting / Disconnected · retry in Ns / No access.

### `services/`

- **ServiceCard** `{ service: ServiceView, now }`: one `li` with the state stripe on its left
  edge (`data-tone`). Icon tile and the title as an external link over the URL in mono, the
  description, a `Badge` with the `serviceLabel`, "on <host>" with an `OnlineState` dot, and
  the sub line.
- **ServiceIcon** `{ icon, title }`: the 34 px chip. A known Simple Icons slug renders the
  brand mark in `currentColor`; otherwise a Lodestar icon of that name; otherwise the title's
  first letter in Plex Sans 600.
- **PublicServiceCard** `{ service: PublicService, now }`: the `ServiceCard` for anonymous
  visitors: the stripe, the icon tile, the title as plain text (no link, no URL, no host), the
  description, a `Badge` (`Up` / `Down` / `Unknown`) and the `stateSince` line.

### `layout/`

- **PageHeader** `{ feed, viewer, session, hostCount }`: logo left; live pill, viewer, an
  outline `Log out` button right. **DemoBanner** above everything in demo mode.
- **NavTabs** `{ route, downCount, fleet? = true }`: the Fleet, Builds and Services tabs under
  the header; Services carries a `bad` chip with the number of down services.
- **PageShell** `{ route, loading, children }`: the frame the pages share. With a snapshot but
  no live feed it says above the page that what is shown may be out of date.
- **Section** `{ title, icon?, label?, actions?, children }`: a small, quiet sentence-case
  heading with a rule to the right edge (Rail's `section.block h2`, not Control Room's
  uppercase instrument label); `actions` is a control at the right end of the heading row,
  after the rule (the Machines section's `GroupToggle`). **SectionHeading** for a heading
  inside a card.
- **EmptyState** `{ title, children? }`: dashed box, muted text.
- **ErrorState** `{ title, icon?, tone? = "bad", children? }`; `role="alert"`.
- **ErrorBoundary** `{ children }`: around the pages; a page that throws while rendering shows
  an `ErrorState` and a Reload button instead of nothing, and is tried again on navigation.

## Three states

`App` asks the connection which state it is in (`useViewMode`):

- **anonymous**: `PublicServicesPage` only; no Fleet tab, no links, hosts or buttons that act.
- **reader** (signed in, role `reader`): the full dashboard, read-only. The apply and promote
  buttons are not rendered (`ActGate`); the log button stays. The header shows `Log out`.
- **admin**: the full dashboard. Apply and promote buttons act when `can_act` is true; when
  it is false (off the tailnet) they show disabled with the title `Only over Tailscale`.

**ActGate** `{ className?, children(gate) }` (`components/fleet/`) wraps each action button
(`HostActions` apply, `PromoteDialog` trigger, `BuildsPage` retry, `UpdatesCard` check) and
hands it `{ disabled, title }` from `useActPermission()`.

## Layout

- Order on the Fleet page: header, a repo switch (only with more than one repo), the rail +
  inspector, the updates card (only when software is tracked), Audit. The apply log opens as a
  sheet from the right. A tab bar (Fleet, Builds, Services) sits under the header.
- Rail + inspector: side by side from 900 px (rail a fixed ~380 px, inspector flexes); below
  that, the rail with the machines under it, or the selected commit or machine with a back
  link.
- The inspector's own Machines table: a four-column table from 900 px with no minimum width, a
  list of stacked cards below. Under 1000 px a row's idle "Apply newest" is its icon alone
  (the words stay for screen readers and the tooltip), so the table fits. Neither the page nor the table scrolls sideways at any width.

## Motion and accessibility

- Motion is the building spinner (1.2 s per turn), the channel strip's build dot (1.4 s
  pulse) and the short fade/slide of dialogs, the log sheet and tooltips. Under
  `prefers-reduced-motion` all of it is off (a rule in `styles/base.css`).
- Real `<button>`s; icon-only buttons carry `aria-label` ("Show log for atlas"); the theme
  toggle uses `aria-pressed`; decorative icons are `aria-hidden`; role chips and brand marks
  are labelled.
- Focus: 2 px `--accent` outline, 2 px offset.
- State is never colour alone: every badge has an icon and words, and the build dot carries
  `sr-only` words.
- Text contrast is at least 4.5:1 except the two pairs named under "Contrast" above; `--faint`
  may not carry a fact the reader cannot get elsewhere.
- Theme: `prefers-color-scheme` unless the toggle set `data-theme`; the choice is kept in
  `localStorage` (`lodestar.theme`). A small inline script in `web/index.html` applies a stored
  choice before the CSS paints. Rail is one palette, so the toggle is hidden; the mechanism is
  kept for a dark palette later.

## Do and don't

- Do use the token utilities (`bg-panel`, `text-muted`, `text-faint`, `border-line`); don't
  write hex or Tailwind's palette colours (the palette is cleared, so `bg-zinc-100` does nothing).
- Do keep one solid button per card or row; the rest outline or ghost.
- Do pair every state colour with an icon or words from `lib/format.ts`.
- Do put numbers, hashes, channel names and ages in `font-mono`, so columns line up.
- Do keep each row to one fact; push the rest into the tooltip or the card layout.
- Do keep copy plain and specific ("Apply newest", "Agent not answering").
- Don't import from `lucide-react` in components; add the icon to `icons/index.ts` under a
  Lodestar name.
- Don't call `fetch` or open a WebSocket outside `connection/`.
- Don't write component CSS files: tokens, `@theme` and Tailwind utilities only.
- Don't add motion beyond the spinner, the build dot and the dialog/sheet/tooltip fade (all
  off under reduced motion), and no glows, gradients or emoji.
- Do say "machine" in copy the reader sees ("3 machines", "No machines yet."), not "host".
