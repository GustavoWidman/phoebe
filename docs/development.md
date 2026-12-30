# development

```bash
nix develop        # the toolchain
nix flake check    # everything ci runs on this system
nix develop -c lock-web   # regenerate web/.bun.nix after changing web/bun.lock
```

## the simulated fleet

`phoebe web --fixture` serves the same routes over a simulated fleet, for
working on the web app with no fleet at all:

```bash
# the server, the simulated fleet and the built web app on http://127.0.0.1:7980
nix run .#demo

# the same from the tree as it is
nix build .#phoebe-web -o result-web
nix develop -c cargo run --release -- web --fixture --web-dir result-web

# or the web app from source, with hot reload on http://127.0.0.1:5173, against
# a fixture running on 7980
cd web && bun install && bun run dev
```

to work on the web app over the real fleet instead, on a node or anywhere that
reaches one:

```bash
nix develop -c cargo run --release -- web --local 127.0.0.1:7980 --web-dir result-web
```

`--local` reads the stores of the node that `--fleet`
(`/etc/phoebe/fleet.json` unless given) names as its `machine`, and serves
them to anyone on this machine, with no session, sign-in, hook, push or
tunnel. that's also why it refuses an address that isn't loopback, and a
request that calls it by any other name.

the simulated fleet is the real one, with the same six machines, its services
and their probes. derp runs on both oracles, and so do logrotate, which a
timer starts every hour, and norn, the dns sync job, whose heartbeats stay
fresh. its clock starts at 15:42 on 2026-11-25 with lavalink failed on
oracle-1 (a page), derp's certificate about to expire (info), a full disk on
oracle-2 resolved two hours earlier, lab unable to reach r3dlust.com while
every other node can, and both desktops resting. over the next 18 minutes
lab's route comes back, lavalink is restarted, derp renews its certificate and
the laptop wakes. from 16:00 on it's all clear.

every answer is a function of the moment alone, so a moment looks the same
however the clock got there. `--speed` sets how fast the clock runs (`0` holds
it), and `POST /fixture/seek?t=<seconds>[&speed=<x>]` moves it, which is what
tests do. `--web-dir` serves a built web app beside the api. anyone who
reaches the listening address gets in: it's a made-up fleet, it has nothing to
hide. `--signin` asks its readers to sign in, as a node does, and signs in
whoever asks on the same address, as `gustavo@github` on `iphone`, under a
session key made up per run.

## the web app's tests

```bash
# unit tests: the parser over every message of contract/web.json, what the
# screens derive from the fleet, and the design gate's own tests
cd web && bun run test

# types and formatting
bun run check && bun run lint

# the design gate and the budgets, over a fresh build
bun run build && bun scripts/design-gate.ts && bun scripts/budget.ts

# the end-to-end tests: builds phoebe and the app, then drives every screen on
# a webkit phone (390x844) and a chromium desktop (1440x900)
nix develop -c e2e

# every screen and state, light and dark, on both, in web/shots
nix develop -c shots

# the readme's pictures, into docs, once either of the two above has built both
nix develop -c bash -c "cd web && bun scripts/pictures.ts"
```

the end-to-end tests run one browser at a time, each against a `phoebe web
--fixture` of its own, and move its clock to the state they test: the fleet
firing and all clear, a moment in the past on every screen, an alert opened as
a notification opens it, an alert resolving while it's open, and the logs
searched, narrowed, followed and scrolled. one file does nothing but watch: it
opens every screen, goes around the app and lets the fleet live for a while,
and fails if a screen comes up twice, empties, or if anything on it moves. a
fixture with `--signin` drives signing in, coming back to the alert a
notification opened, a session the server refuses or a stream says expired, a
device the tailnet policy keeps out, and every notification state of the
device screen against a stubbed `PushManager`. an app the server no longer
speaks to becomes the new one, and a release that has reached only some of the
nodes waits until it has reached them all. in chromium the app opens offline,
and a push reaches the real service worker, shows as the hook sent it, and a
tap opens the alert in the open window.

## the vm test

the vm test boots two nodes and an agent on one network standing in for the
tailnet, with the app on both nodes and a push service on each node's
loopback. a tailscale cli of its own says each machine is in the tailnet and
grants phoebe's capability to every address but the agent's, and a cloudflared
of its own does nothing but run. it checks that each node signs a browser in
on its tailnet address and the agent is refused, and reads every route as that
browser over the socket. it checks that both prometheus scrape all three
machines, that each app streams every machine up and every probe from both
nodes, that a job on a timer waits between two runs with nothing lost in its
history, that a line logged on the agent reaches both lokis, that `phoebe status`, `logs`,
`digest` and `alerts` tell of all this on the agent, which is no node, that lines logged
while one loki is stopped reach it once it starts again, that a failed unit
fires in both apps seen by both nodes and pushes exactly once, signed and
encrypted, that both apps' timelines show who pushed it, that stopping a
node's loki takes it out of the tunnel within its five failed probes, and that
switching a node off makes the other one fire `MachineDown` for it and push
that.

everything the stores wait for takes a fifth of its time in there, so a rule
that holds an alert back for 5 minutes holds it for one. `nix/rules-check.nix`
runs the rules with their real waits through promtool, on made-up series and
in no time.

the source's unit tests parse answers recorded from a real node's stores, in
`src/web/live/test/recorded`. to record them again from a node:

```bash
PHOEBE_RECORD=/etc/phoebe/fleet.json nix develop -c cargo test record -- --ignored
```

## ci

`.github/workflows/check.yml` runs the flake's checks on every pull request,
as five jobs side by side:

| job | runs |
| --- | --- |
| `nix x86_64-linux` | the package, its tests and clippy, the rules, the offline Worker, and what reads sources alone: the web app's unit tests, design gate and budgets, the formatting, and the workflows' linters |
| `nix aarch64-linux`, `nix aarch64-darwin` | the package, its tests and clippy, the rules and the offline Worker, and on macos the nix-darwin module's daemons |
| `nix vm` | the vm test |
| `nix browsers` | the end-to-end tests, on the phone and the desktop at once |

`legacyPackages.<system>.ci` in `flake.nix` holds the groups. one of them is
whatever the others don't name, so a new check runs without being listed.

what only a lockfile changes, the vendored crates, their builds and the web
app's packages, comes from the github actions cache. a pull request that
changes a dependency builds them once and keeps its own.

a job that passed isn't run again on the same sources. it leaves an artifact
named after a digest of every tracked file but the readme, `docs/` and the
license, which no check reads, and a later run that finds it is done in
seconds (`.github/scripts/passed`). that covers a pull request about the
readme, and the release, whose sources are the ones its pull request was
checked on.

every action is pinned to a commit, and dependabot moves the pins once a
month. `actionlint`, `shellcheck` and `zizmor` read the workflows as part of
the checks.

## releases

commits follow conventional commits, and a pull request raises the version in
`Cargo.toml` and `Cargo.lock` unless it's labeled `no-release`.

a push to `main` that brings a version with no release yet builds phoebe for
x86_64-linux, aarch64-linux and aarch64-darwin, pushes it and the web app to
`https://cache.r3dlust.com`, pinned as `phoebe-<system>` and
`phoebe-web-<system>`, then tags it `v<version>`, releases it and moves the
`stable` branch to it. a push that releases nothing builds nothing.

the modules put phoebe in every machine's system packages, so a fleet should
follow `stable` and keep the input's own `nixpkgs`: then every machine gets a
build that is in the cache, and none of them compiles rust or builds the web
app.

## file structure

```text
.
├── .github/
│   ├── workflows/        # the checks of a pull request, and the release
│   ├── actions/nix/      # installs nix, with the dependencies kept from the last run
│   └── scripts/          # what the workflows run
├── docs/                 # these documents, and the readme's pictures
├── flake.nix             # the package, the modules, the checks, the demo and a dev shell
├── nix/
│   ├── package.nix       # the crane build, with the tests and clippy as checks
│   ├── web.nix           # the web app's build, with its tests, gate and budgets as checks
│   ├── checks.nix        # every check that isn't the package's own
│   ├── rules-check.nix   # generated config through promtool, amtool and vector's own tests
│   ├── test.nix          # two nodes and an agent, booted in vms
│   ├── fake-push.py      # the push service the vm test pushes to
│   ├── browser.py        # a browser's side of signing in, for the vm test
│   ├── offline-worker.nix         # lib.offlineWorker, the offline page's Worker
│   ├── offline-worker-checks.nix  # its tests, and that its store path is the same everywhere
│   ├── darwin-check.nix  # the nix-darwin module's daemons, evaluated on macos
│   └── modules/
│       ├── common.nix    # services.phoebe and the registry, for both platforms
│       ├── alerts.nix    # the name of every alert, which mute takes
│       ├── config.nix    # every program's configuration, generated from the registry
│       ├── nixos.nix     # nixpkgs' services and the firewall
│       ├── darwin.nix    # the launchd daemons
│       └── web/          # services.phoebe.web, its service on each platform, and the certificate
├── contract/
│   ├── web.json          # an example of every message the app reads
│   ├── push.json         # a page alert's push as the hook sends it
│   └── problems.json     # what the app and `phoebe status` both have to call wrong
├── skills/phoebe/        # teaches a coding agent the commands
├── worker/               # the offline Worker, its page and its tests
├── web/
│   ├── design/system.md  # the design system, which the design gate holds the build to
│   ├── scripts/          # the design gate, budgets, compression, the service worker, icons, shots and pictures
│   ├── src/lib/
│   │   ├── wire/         # the typescript types, generated, and the parser
│   │   ├── data/         # the stream, the window's history, and what the device remembers
│   │   ├── derive/       # what the screens say, worked out from both
│   │   ├── time/         # the moment, the timeline and the steps between events
│   │   ├── charts/       # the axis' rows: lanes and strips of checks
│   │   ├── dials/        # a reading on a dial
│   │   ├── fleet/        # the machines as dials, tracks or a table, and the services
│   │   ├── logs/         # the log: its feed, filters, folding, histogram and list
│   │   ├── alerts/       # when an alert fired, as a bar
│   │   ├── ui/           # the tokens, the stylesheet and the components
│   │   ├── shell/        # the frame: the header and the time, or the dock, and "go to"
│   │   ├── auth/         # the device's key and session, and the sign-in screen
│   │   ├── push/         # the device's notifications
│   │   └── screens/      # one file each
│   ├── src/service-worker/  # keeps the app opening offline, and shows pushes
│   ├── static/           # the manifest and the icons
│   └── tests/e2e/        # the end-to-end tests
└── src/
    ├── main.rs           # the binary
    ├── cli/              # the commands, one file each, and what they share:
    │   ├── node.rs       # which node answers
    │   ├── what.rs       # the name asked about
    │   ├── when.rs       # times, as they are typed and printed
    │   ├── lines.rs      # searches, and the records lines make
    │   ├── template.rs   # what lines of one pattern have in common
    │   ├── verdict.rs    # what is wrong, as the app says it
    │   └── suggest.rs    # the commands an answer ends with
    └── web/
        ├── wire.rs       # every shape the app reads
        ├── query.rs      # what it asks, parsed at the edge
        ├── site.rs       # the routes, each behind a session but hello
        ├── source.rs     # where their answers come from
        ├── feed.rs       # the stream: the whole fleet, then changes and pulses
        ├── grid.rs       # the moments a trend has values at
        ├── session.rs    # the session's token and every request's proof
        ├── signin.rs     # signing in, on the tailnet listener
        ├── whois.rs      # who a tailnet peer is, and what the policy grants it
        ├── tailnet.rs    # this machine's tailscale, through its cli
        ├── tls.rs        # the ts.net certificate, read again when it changes
        ├── ready.rs      # whether the node can serve: the tunnel gate
        ├── connector.rs  # cloudflared, run while the node can
        ├── push.rs       # /api/push
        ├── live/         # the real fleet: the stores' clients, the series table, the
        │                 # snapshot, the trends, the logs, the alerts and the hook
        ├── fixture/      # the simulated fleet and its clock
        └── test/         # the contract, the generated types, the routes and the hosting
```
