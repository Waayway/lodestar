# Lodestar style guide

How the dashboard looks and why, and the components it is built from. The code is the
source of truth for values: tokens in `web/src/styles/tokens.css`, their Tailwind mapping in
`web/src/styles/base.css`, components in `web/src/components/`. This guide explains them; keep
the two in step. The approved mockup is `docs/plans/2026-12-08-control-room-mockup.html`.

## Character

The "Control Room": the dashboard reads like a console you watch a fleet from, dense and
unlit, so the only bright things on it are the ones that mean something. Near-black panels on
a near-black page, one blue accent for the action, and saturated state colours borrowed from
the tools people already read all day. Every row says one thing; the rest is a grid rule.
State colours are the only saturated colours on the page, and they always come with an icon
and words, never colour alone.

Control Room ships **one palette**. The old system had a light "chart" and a dark "night
watch"; this one is dark only, so the three blocks in `tokens.css` carry the same values. The
theme mechanism (`<html data-theme>` over `prefers-color-scheme`, `lib/theme.ts`) and the
theme toggle are kept as they were, so a light Control Room palette can be dropped in later
without touching components.

## Colour tokens

Defined as CSS custom properties on `:root`, mapped into Tailwind `@theme` so components
use utilities (`bg-panel`, `text-muted`, `border-line`, `bg-ok-soft`, `text-unstable`, ...),
never raw hex.

| Token | Value | Role |
| --- | --- | --- |
| `--bg` | `#0a0b0d` | Page |
| `--panel` | `#121317` | Cards, table box, dialogs, sheet, the channel strip |
| `--panel-2` | `#17181d` | A hair raised: table header, row hover |
| `--chip` | `#17181d` | Hash chips, role chips, service tiles, audit icons, hover fill |
| `--fg` | `#e6e7ea` | Text |
| `--muted` | `#9a9ca6` | Secondary text, section headings, the off state |
| `--faint` | `#5c5e68` | The dimmest tier: table headers, field labels, sub-notes (see contrast) |
| `--line` | `#24262c` | Borders and the grid rules between rows |
| `--line-soft` | `#1b1c21` | The faintest separators (audit rows, the updates list) |
| `--accent` | `#2f81f7` | The one accent: buttons, the logo mark, the tab underline, focus ring |
| `--accent-soft` | `rgba(47,129,247,.14)` | Accent wash |
| `--accent-line` | `#2f81f7` | Accent border |
| `--mark-bg` / `--mark-fg` | `#2f81f7` / `#ffffff` | Logo square and its star |
| `--ok` / `--ok-soft` | `#3fb950` / `rgba(63,185,80,.14)` | Applied, online, up to date |
| `--warn` / `--warn-soft` | `#d29922` / `rgba(210,153,34,.15)` | Skipped, behind, dirty, agent not answering |
| `--bad` / `--bad-soft` | `#f85149` / `rgba(248,81,73,.15)` | Failed, needs attention, disconnected |
| `--info` / `--info-soft` | `#58a6ff` / `rgba(88,166,255,.14)` | Building, connecting, queued |
| `--hetzner` | `#e8a33d` | The `hetzner` location tag |
| `--nix` | `#58a6ff` | The NixOS mark, and a NixOS machine's role chip |
| `--stable` / `--stable-line` | `#e6e7ea` / `#5c5e68` | Promote target channel pill |
| `--unstable` / `--unstable-line` | `#d29922` / `rgba(210,153,34,.6)` | Promote source channel pill |
| `--btn-bg` / `--btn-fg` / `--btn-line` | `#2f81f7` / `#ffffff` / `#2f81f7` | Solid button |
| `--log-bg` / `--log-fg` / `--log-cmd` | `#0a0b0d` / `#e6e7ea` / `#d29922` | Apply log |
| `--grid` | `rgba(230,231,234,.04)` | The instrument grid on `<html>` |
| `--overlay` | `rgba(5,6,8,.6)` | Behind dialogs and the sheet |

`--mark-fg`, `--grid` and `--overlay` are named versions of values the mockup wrote inline.

**Contrast** (WCAG, text on its background):

| Pair | Ratio |
| --- | --- |
| `fg` on `panel` / `bg` | 15.0 / 15.9 |
| `muted` on `panel` / `bg` / `chip` | 6.8 / 7.2 / 6.5 |
| `ok` / `warn` / `bad` / `info` on `panel` | 7.3 / 7.4 / 5.5 / 7.3 |
| `ok` / `warn` / `bad` / `info` on their `-soft` (over `panel`) | 5.9 / 5.8 / 4.7 / 5.9 |
| `accent` on `panel` / `accent-soft` | 5.0 / 4.3 |
| `hetzner` on `panel` | 8.6 |
| `nix` on `chip` | 7.0 |
| `log-fg` / `log-cmd` on `log-bg` | 15.9 / 7.8 |
| **`faint` on `panel` / `bg`** | **2.9 / 3.1** |
| **`btn-fg` on `btn-bg`** | **3.7** |

Every tier down to `muted` clears 4.5:1. Two pairs in the approved palette do not, and they
are the two to be deliberate about:

- **`--faint` (2.9:1)** is below 4.5:1, so it may only carry text that repeats something the
  reader can get elsewhere, or that labels a column whose content already speaks: table
  headers, card field labels, the "N behind" sub-note (also in the status tooltip and, in the
  card layout, as a `warn` Behind field), the last-apply age (also in the tooltip). Do not put
  a machine's only statement of a fact in `--faint`.
- **`--btn-fg` on `--btn-bg` (3.7:1)** is white on the accent blue, straight from the mockup.
  It clears the 3:1 bar for user-interface components but not the 4.5:1 bar for the button's
  own label.

Both come from the approved mockup rather than from this port; raising them is a palette
decision, not a code one.

## Typography

Bundled with `@fontsource` (no font CDN): Manrope 400/500/600/700/800 and JetBrains Mono
400/500/700. Tailwind: `font-sans`, `font-mono`. There is **no third face**: what the old
system set in a serif "display" face is Manrope at 700 or 800 now, and the `--display*`
tokens and the `font-display` utility are gone.

| Use | Face | Size / weight | Notes |
| --- | --- | --- | --- |
| Wordmark `lodestar` | Sans | 24 px / 800 | `tracking-tight`; the page's only `h1` |
| Section heading | Sans | 11.5 px / 700 | Uppercase, `tracking-label` (.14em), `text-muted`, rule after |
| Table header | Sans | 10 px / 700 | Uppercase, `tracking-label`, `text-faint`, on `panel-2` |
| Card field label | Sans | 10.5 px / 700 | Uppercase, `tracking-label`, `text-faint` |
| Stat number | Mono | 21 px / 700 | Tabular figures: the numbers line up like a ledger |
| Stat label | Sans | 10.5 px | Uppercase, `tracking-label`, `text-muted` |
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
- Radii: `--r` 3 px (`rounded-md`: cards, tiles, table box, dialogs, role chips, the logo
  mark), `--r-sm` 2 px (`rounded-sm`: buttons, badges, hash chips), full round for pills, the
  toggle and status dots.
- Rows are separated by solid 1 px `--line` rules and lift to `--panel-2` under the pointer.
  Nothing is dotted; the grid is the structure.
- The instrument grid: 1 px `--grid` lines every 32 px, on `<html>` so it covers the whole
  canvas. Panels sit on it opaque, so it never runs under text.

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
| Never applied / idle | `muted` on `chip` | `Idle` (circle-dashed) | "Never applied", "Idle" |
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
| 6 | nothing is wrong | `ok` badge, "Up to date" at 0 behind, else "Applied" |

Only case 6 carries the quiet `--faint` mono sub-note "11 behind"; anything wrong says the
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
  `panel-2` hover), **Toaster** (follows the resolved theme).

### `brand/`

- **Logo** `{ children? }`: the star mark on an accent square and the wordmark in Manrope 800
  (`h1`); `children` is the small line under it. **StarMark** `{ className? }`.
- **ThemeToggle**: three icon buttons (system / light / dark) with `aria-pressed`.
- **ThemeProvider**: holds the choice, sets `<html data-theme>`, tracks the system.

### `fleet/`

- **StatTile** `{ icon, value, label, tone: Tone, spin? }`: one number of the fleet summary,
  the number in mono 700, the label uppercase.
- **ChannelStrip** `{ channels, pair: PromoteChannels | null, candidate: string | null }`: all
  the channels as one strip sized to its content (never full width): each channel's pill and
  the commit at its head, a pulsing `info` dot while the builder works on that head (with
  `sr-only` words beside it, since a dot is colour alone), and between the promote pair
  `→ Promote <hash> →`. Without a candidate the arrows stay and the button is replaced by
  "nothing to promote"; a channel with no head says "no head". Channels outside the pair
  follow after a separator.
- **PromoteDialog** `{ candidate, pair: PromoteChannels, channels }` (`PromoteDialog.tsx`):
  the strip's Promote button and the confirmation behind it, which pins the commit it showed
  when it opened.
- **HostTable** `{ hosts, now, promote, mode: GroupMode }`: every machine in sections
  (`groupHosts(hosts, mode)`), each section by channel then name, empty sections left out.
  `"status"` sections are "needs attention", "updating", "off", "ok"; `"type"` sections are
  "servers" and "workstations", a machine that does not say what it is reading as a server, as
  its role chip does. A section's heading is a slim uppercase label in the section's own colour
  with the count beside it (`hostGroupTone`); the type sections stay muted, since what a
  machine is says nothing about its state. An empty state when there are no machines. Renders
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
  can't drift apart: `MachineIdentity` (role chip; the name, never broken, with its
  `ChannelPill` beside it; the `LocationTag` under them), `LocationTag`, `HostStatus`,
  `RunningInfo`, `LastApplyInfo`, `ActivationLine`, `HostActions` (`wide` for cards; holds the
  "Sending" state) and `hostStripe`.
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
  first letter in Manrope 800.
- **PublicServiceCard** `{ service: PublicService, now }`: the `ServiceCard` for anonymous
  visitors: the stripe, the icon tile, the title as plain text (no link, no URL, no host), the
  description, a `Badge` (`Up` / `Down` / `Unknown`) and the `stateSince` line.

### `layout/`

- **PageHeader** `{ feed, viewer, session, hostCount }`: logo left; live pill, viewer, an
  outline `Log out` button and theme toggle right. **DemoBanner** above everything in demo mode.
- **NavTabs** `{ route, downCount, fleet? = true }`: the Fleet, Builds and Services tabs under
  the header; Services carries a `bad` chip with the number of down services.
- **PageShell** `{ route, loading, children }`: the frame the pages share.
- **Section** `{ title, icon?, label?, actions?, children }`: small uppercase heading with a
  rule to the right edge; `actions` is a control at the right end of the heading row, after the
  rule (the Machines section's `GroupToggle`). **SectionHeading** for a heading inside a card.
- **EmptyState** `{ title, children? }`: dashed box, muted text.
- **ErrorState** `{ title, icon?, tone? = "bad", children? }`; `role="alert"`.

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

- Order on the Fleet page: header, fleet summary, Channels, Machines, Audit. The apply log
  opens as a sheet from the right. A tab bar (Fleet, Builds, Services) sits under the header.
- Summary tiles: four columns, two below 900 px.
- Channels: one content-width strip, left aligned; the updates card, when there is one, sits
  under it at full width.
- Machines: a four-column table from 900 px with no minimum width, a list of stacked cards
  below. Neither the page nor the table scrolls sideways at any width.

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
  choice before the CSS paints. Control Room is one palette, so the toggle currently changes
  nothing visible; it is kept for a light palette later.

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
