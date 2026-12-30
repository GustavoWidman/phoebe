# the web app

`web/` is a svelte 5 app built by vite, with bun as the package manager and
`bun2nix` turning its lockfile into the `phoebe-web` package. it opens one
`/api/stream` for what is true now, and asks `/api/trends` for the window on
screen. every answer is checked against the generated types where it arrives,
so nothing past the parser second-guesses its data.

## one moment

one moment is on screen at a time, and it's the same one on every screen. a
timeline runs over the app on a desktop, and over the tabs on a phone: how
busy the fleet was, what happened as colored marks, and a playhead. usually it
sits at now and everything follows the stream. drag it back and the dials, the
states and the charts go to that moment in the same frame, because the
window's trends are already in the browser, and the logs follow when you let
go. what is read from the past is violet, so 3 am never passes for now.

the range next to the timeline (1h, 6h, 24h, 7d or 30d) is the axis of every
chart in the app. on a desktop, dragging across a chart zooms to that span.
two arrows step from one thing that happened to the next: an alert, a machine
that restarted or didn't answer, a service that missed checks, a burst in the
logs. the moment, the range and a log search are all in the address, so a link
opens on what you were looking at.

## the screens

- **the fleet**, `/`: how things are in one line ("2 things are wrong"), then
  what is wrong, the gravest first. every machine as dials, as tracks of one
  measure under each other, or as a table, whichever you left it on. a desktop
  that's off shows as resting, not down. every service with its checks over
  the window, and what happened in it.
- **a machine**, `/machines/<name>`: everything measured on it on one axis,
  its log, its volumes, units, services and hardware.
- **a service**, `/machines/<machine>/services/<name>`: its checks, how long
  each node takes to reach it, washed in red where one couldn't, the cpu and
  memory of the machine it runs on, its certificates and its log.
- **the logs**, `/logs`: every line of the fleet, live, or around the moment
  on screen. it narrows by machine, unit, level and search, and each machine
  or unit can be picked or hidden. lines that repeat fold into one with a
  count. while you read further down, new lines wait behind a button instead
  of pushing the text away. a line opens into its fields and what its unit
  wrote around it.
- **alerts**, `/alerts`: what fires, then the last 30 days by day. alerts that
  one failure set off are one row, led by the one that explains the rest.
- **an alert**, `/alerts/<id>`: where a notification opens. it zooms to the
  time the alert was firing and shows how the checks and the machine went
  meanwhile, which node saw it when, which one sent the notification, and the
  log from then.
- **this device**, `/device`: its session, its notifications, its theme
  (system, light or dark), how each node's stores are, and the keyboard
  shortcuts.

"go to" (`⌘K` on a desktop, the last tab on a phone) finds a screen, a
machine, a service, a unit's log, something that happened, or a time: `3:12`,
`yesterday 9:00`, `40m`.

checks count as missed once they add up to a minute within half an hour, or to
3% of a longer stretch where the window is a week or more. one probe lost on a
busy path says nothing about the service behind it. the strip of checks, what
happened and how a service stood in the past all read that from one place,
`web/src/lib/derive/checks.ts`, so they can't tell three different stories.

## installed, and up to date

the app installs on a home screen as a violet crescent, and fills the screen
there. it opens on the fleet as this device last saw it and corrects that once
the stream answers. a service worker keeps a copy of the build and answers
every navigation from it, so the app opens without the network and waits for a
node to answer. a new build installs in the background and takes over at the
next launch, or as soon as the app leaves the screen. when the server speaks a
newer contract than the app does (`schema` in `/api/hello`), waiting would
leave the app unable to read anything, so the new build takes over at once and
reloads the page. `phoebe web` sends the `.br` or `.gz` the build writes
beside every text file to a browser that takes it.

several nodes answer for one site, and a release reaches them one by one. for
those minutes a browser can get the app's page from one node and ask another,
which has a different build, for its scripts. the build names those files by
their content and keeps them under `/assets`, and a node without the file
answers 404, marked so that nothing between it and the browser keeps the
answer. the service worker keeps a build only when all of it came from nodes
that have it, and otherwise stays with the one it has and tries again later. a
build that was kept incomplete anyway is replaced by the next one at once.

## the design system

`web/design/system.md` is the design system: the colors of both themes, two
type families in ten sizes and three weights, a spacing scale, the radii and
the rule weights, then every component and how it moves. three rules shape the
rest of it. everything on a screen lies on one time axis. violet means not
now. and nothing moves by itself: a value changes in place, lines that arrive
wait while you read, and what isn't known yet keeps its room, so its arrival
shifts nothing.

`web/scripts/design-gate.ts` holds the build to it. it reads the built css, as
the minifier wrote it, and the markup of every component, and fails on any
color, font size, family, weight, radius, spacing or rule weight the system
doesn't list. the token blocks must match the system's word for word, give or
take how the minifier spells a color. a value off the scale fails ci, so the
app can't drift one hex code at a time.

## budgets

`web/perf-budget.json` caps what a cold start on each route loads before its
screen draws, gzipped: the entry, which brings the fleet along, the screen's
own chunk and everything they import.

| route | js | css |
| --- | --- | --- |
| `/` | 58 KiB | 8 KiB |
| every other | 68 KiB | 12 KiB |

a route that outgrows its line fails the check, so a heavier screen has to say
so in the budget file.

## the contract

every shape the app reads is a rust type in `src/web/wire.rs`.
`web/src/lib/wire/types.ts` declares them for the browser, and
`contract/web.json` holds an example of every message, both generated from
those types. a test fails while either file differs from what the types
generate, and `PHOEBE_BLESS=1 cargo test web::` rewrites both, along with
`contract/push.json`, a page alert's push exactly as the hook sends it, which
the service worker's tests read. another test fails while a kind the types
declare shows up in no example, so the contract can't quietly fall behind the
types.

`contract/problems.json` holds made-up fleets and what is wrong with each. the
app's `derive/status.ts` and `phoebe status` are both tested against it, so they
never disagree. `PHOEBE_BLESS=1 cargo test cli::` rewrites it from the rust side.
