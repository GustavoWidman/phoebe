<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="web/static/favicon-dark.svg">
  <img src="web/static/favicon.svg" width="96" alt="a violet crescent moon">
</picture>

# phoebe

a lamp for a nix fleet, so i can see what's on fire.

[![release](https://img.shields.io/github/v/release/GustavoWidman/phoebe?label=release&color=7a4fd6)](https://github.com/GustavoWidman/phoebe/releases/latest)
[![nixos and nix-darwin](https://img.shields.io/badge/nix-nixos%20%7C%20nix--darwin-7a4fd6)](#putting-it-on-a-fleet)
[![license: mit](https://img.shields.io/badge/license-mit-7a4fd6)](LICENSE)

</div>

<p>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/fleet-dark.webp">
  <img src="docs/fleet-light.webp" alt="phoebe on a desktop, over a simulated fleet. a day of the fleet runs along the top as one timeline, with what went wrong marked in amber and red under it. below, 3 things are wrong: lavalink.service failed on oracle-1, lab cannot reach portfolio, and a certificate is about to expire. then four machines with dials for cpu, memory and disk, two desktops that are resting, and every service with its checks over the day">
</picture>
</p>

phoebe is the observability app for my nix fleet. underneath it are nix
modules that collect every machine's metrics and logs, store them on several
machines at once, and turn them into alerts, all generated from one registry
of the fleet's machines and services. on top, the `phoebe` binary serves a
web app over those stores, from every machine that keeps them, and pushes an
alert that pages to my phone.

named after phoebe, the titaness of the bright moon, who married coeus.
[coeus](https://github.com/GustavoWidman/coeus) deploys the fleet, so it seemed
only fair that his wife keep an eye on it.

## why

one monitoring box is one more machine that can be down, and it's always down
on the night something else is too. phoebe has no such box. a handful of
machines, the nodes, each keep a full copy of everything, and any one of them
can be off while the others go on storing, answering and alerting.

it runs stock prometheus, loki and alertmanager underneath, headless, with no
grafana. the fleet describes itself once, and every scrape target, probe,
alert rule and log route follows from that description, so nobody hand-edits
a `prometheus.yml`.

## try it

no fleet needed, only nix with flakes, on linux or an apple silicon mac:

```bash
nix run github:GustavoWidman/phoebe#demo
```

that serves the app on <http://127.0.0.1:7980> over a simulated fleet, the one
in the pictures. it starts with a service down, a certificate running out and a
route that broke, and sorts itself out over the next 18 minutes. the first run
compiles phoebe, which takes a few minutes unless [my cache](#releases) is one
of yours.

## what it shows

one moment is on screen at a time, and it's the same one on every screen. the
timeline has how busy the fleet was, what happened as colored marks, and a
playhead. usually it sits at now and everything follows the fleet live. drag it
back, and the dials, the states, the charts and the logs all go to that moment.
what is read from the past is violet, so 3 am never passes for now.

<p>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/phone-dark.webp">
  <img src="docs/phone-light.webp" alt="phoebe on a phone, three screens side by side: the fleet, with what is wrong and the machines' dials; an alert, with when lavalink failed, its checks turning red, and the cpu and memory of its machine meanwhile; and the logs at 06:02 this morning, with the moment on screen in violet">
</picture>
</p>

- **the fleet** says how things are in one line, then what is wrong, the gravest
  first. every machine is there as dials, as tracks or as a table, and every
  service with its checks. a desktop that's off is resting, not down.
- **a machine** has everything measured on it on one axis, with its log, its
  volumes, units, services and hardware.
- **a service** has its checks and how long each node takes to reach it, washed
  in red where one couldn't.
- **the logs** are every line of every machine, live or around the moment on
  screen. they search by words, `"phrases"`, `/regular expressions/` and
  `-exclusions`, and lines that repeat fold into one with a count.
- **an alert** is where a notification opens. it shows how the checks and the
  machine went while it fired, which node saw it when, and the log from then.

`⌘K` finds a screen, a machine, a unit's log, or a time: `3:12`, `yesterday
9:00`, `40m`. the moment, the range and the search are all in the address, so a
link opens on what you were looking at. on a phone it installs on the home
screen and opens without a network, on the fleet as that phone last saw it.

## from a terminal

the same fleet reads as text on every machine, for whoever is already in a shell.
mostly that's a coding agent, so the answers are short, and they say so when they
aren't the whole truth:

```bash
# what is wrong now, then every machine
phoebe status

# what lab complained of since this morning, by pattern
phoebe digest lab --since 8:00 -l warn

# the lines on both sides of a moment
phoebe logs oracle-1 --around 14:57
```

`digest` is the one to start with. it reads up to 50,000 lines, folds those that
only differ in their values into one, and marks what wasn't there in the stretch
just before:

```text
$ phoebe digest oracle-1/lavalink --since 14:50 --until 15:10
oracle-1/lavalink from 2026-11-25 14:50:00 to 15:10:00 (-03:00): 35 lines, seen from lab
10 records, 5 E 1 W 4 I 0 D, in 3 patterns
count  before     first     last      pattern
    5     new  E  14:57:03  14:58:25  java.lang.OutOfMemoryError: Java heap space
    1     new  W  14:56:12  14:56:12  Java heap 1.96 GiB of 2.00 GiB in use, GC overhead 41%
    4       2  I  14:50:34  14:53:28  player update: <*> players, 0 frames lost
```

the commands ask any node that answers, so they work while the app is down, and
they only read. the package also carries a skill that teaches an agent to use
them instead of ssh and `journalctl`. [docs/cli.md](docs/cli.md) has all of it.

## what runs where

**every machine** runs a node exporter and vector, which sends its log to every
node. each node has a disk buffer of its own on every machine, so one that's
down holds up nothing but its own backlog, and gets all of it once it's back.

**every node** also runs prometheus, loki, alertmanager and a blackbox exporter,
and the app. each prometheus scrapes the whole fleet by itself, and asks every
node's blackbox exporter to run every probe, so each of them holds every node's
view of every service. the alertmanagers are one cluster, which makes sure each
notification goes out once.

on nixos these are nixpkgs' own services, fed phoebe's generated configuration.
on a mac they are launchd daemons, as nix-darwin has no modules for them.
[docs/stores.md](docs/stores.md) has the rest: ports, retention, and what a
machine does with its logs while nobody answers.

## putting it on a fleet

follow the `stable` branch, which moves to every release once its builds are in
[the cache](#releases), and leave its `nixpkgs` alone (no `follows`), so that
every machine gets the build that was tested:

```nix
# flake.nix
inputs.phoebe.url = "github:GustavoWidman/phoebe/stable";
```

### the registry

the flake exports `nixosModules.default` and `darwinModules.default`. every
machine imports one and gets the same registry:

```nix
# a module every machine imports
services.phoebe = {
  enable = true;
  fleet = {
    nodes = [ "oracle-1" "oracle-2" "lab" "altar" ];
    machines = {
      oracle-1 = { os = "nixos"; alwaysOn = true; address = "100.64.0.1"; };
      altar = { os = "darwin"; alwaysOn = true; address = "100.64.0.2"; };
      desktop = { os = "nixos"; alwaysOn = false; address = "100.64.0.3"; };
      lab = {
        os = "nixos"; alwaysOn = true; address = "100.64.0.4";
        mute = [ "DiskAlmostFull" "DiskFillingFast" ];
      };
      # ...
    };
    services = [
      {
        name = "heimdall";
        machine = "oracle-1";
        unit = "heimdall.service"; # a launchd label on darwin
        probes = [ { kind = "http"; target = "https://heimdall.example.com"; } ];
        metrics = { port = 9200; path = "/metrics"; }; # or null
      }
      # one job on two machines, under one name
      { name = "norn"; machine = "oracle-1"; unit = "norn.service"; }
      { name = "norn"; machine = "oracle-2"; unit = "norn.service"; }
      {
        name = "backup";
        machine = "lab";
        heartbeat = { metric = "backup_healthy_timestamp_seconds"; within = 86400; };
      }
    ];
  };
};
```

- **`nodes`** are the machines that store and serve. a machine finds out it's
  a node by finding its own name (`services.phoebe.machine`, the host name by
  default) in the list.
- **`machines`** is every machine, nodes included. `address` is its tailnet
  IPv4 address, which every other machine uses to reach it. `alwaysOn = false`
  is for desktops: they show up as off, and never page for it.
- **`minDiskFree`** is the share of a disk that has to stay free, `0.1` unless
  set. a machine that lives at 95% full takes a lower one, `0.03` say, and
  still pages before it runs out.
- **`mute`** lists alerts, by name, that never fire for that machine. the
  machine is cut out of the alert's rule itself. a name phoebe has no alert for
  fails evaluation.
- **`services`** is every service worth watching. a service is its `machine`
  and its `name` together, so norn can run on both oracles under one name,
  each its own service with its own alerts. `probes` take `http` (a URL that
  answers 2xx), `tcp`, `smtp` and `imap` (a `host:port`, with `tls = true` for
  the ports that start with TLS), and `dns` (a server, plus the `query` it
  should answer). a systemd `unit` with a timer of the same name is a job: it
  can sit there inactive until its next run and nobody worries, unless the run
  failed or the timer stopped.
- **`heartbeat`** is for a job that serves nothing and whose unit never fails, a
  timer's oneshot that exits 0 whatever happened, say. it names a gauge that
  holds the unix time the job last knew itself healthy, and `within`, how many
  seconds it may fall behind. the job writes it to a `*.prom` file in one of
  `services.phoebe.textfileDirectories`. it stops moving both when runs go wrong
  and when they stop happening, which is the point: either way it pages.

that alone stores everything and fires alerts. the rest is for seeing them.

### the app

the app is public, through a cloudflare tunnel every node connects to, and
signing in happens on the tailnet alone. so any one node up is enough to see the
fleet from anywhere, and nobody gets in through the front door.

```nix
# on every node
services.phoebe.web = {
  enable = true;
  publicOrigin = "https://phoebe.example.com";
  sessionKeyFile = config.age.secrets.phoebe-session-key.path;
  # every node signs in at https://<node>.<domain>:45731
  signin.domain = "tail0000.ts.net";
  tunnel = {
    id = "6f1c2a9e-3b7d-4e58-9a0c-d2e4f6a8b1c3";
    credentialsFile = config.age.secrets.phoebe-tunnel.path;
  };
  # leave push out and the app offers no notifications
  push = {
    vapidKeyFile = config.age.secrets.phoebe-vapid.path;
    subscriptionsFile = config.age.secrets.phoebe-push-subscriptions.path;
    edit = "agenix -e secrets/phoebe-push-subscriptions.age"; # shown beside a new entry
  };
};
```

the files are the same on every node. agenix, sops-nix or whatever you like can
put them there:

```bash
# the session key
openssl rand -hex 32

# the tunnel, after `cloudflared tunnel login`. it prints the id and says where
# it left the credentials
cloudflared tunnel create phoebe

# the vapid key, which signs the pushes
openssl ecparam -name prime256v1 -genkey -noout -outform DER |
  tail -c +8 | head -c 32 | base64 | tr '+/' '-_' | tr -d '='

# the list of devices, empty until you add one from the app's device screen
echo '[]'
```

on nixos the last two have to be readable by the `phoebe-web` user, on a mac all
four by `_phoebe`.

three things live outside nix:

- **dns.** a proxied `CNAME` from the app's name to `<id>.cfargotunnel.com`.
- **certificates.** https turned on for the tailnet. each node asks tailscale for
  its own.
- **the tailnet's policy.** every machine reaches the nodes and the nodes reach
  every machine on [these ports](docs/stores.md#ports), and whoever may look at
  the fleet reaches the nodes on 45731 with phoebe's capability:

```json
{
  "src": ["you@example.com"],
  "dst": ["tag:node"],
  "ip": ["tcp:45731"],
  "app": { "r3dlust.com/cap/phoebe": [{}] }
}
```

a session lasts a week, renews itself whenever the device is on the tailnet, and
is worth nothing without the key the browser made for it and never gives out.
[docs/app.md](docs/app.md) has how all of that works, what a node does when its
stores are down, and every route.

with no node in the tunnel cloudflare answers with an error page.
`phoebe.lib.offlineWorker { nodes = [ ... ]; }` is a Worker that says so in
phoebe's own words instead, and reloads as soon as a node is back.

## alerts

`page` is meant to reach a phone, `info` only shows up in the app.

| alert | severity | fires when |
| --- | --- | --- |
| `MachineDown` | page | an `alwaysOn` machine's node exporter is unreachable for 5 minutes. it clears 5 minutes after the machine answers again |
| `UnitFailed` | page | a registry service's unit or launchd job has failed for a minute |
| `UnitFailed` | info | any other systemd unit, or `org.nixos.*` job, has failed for a minute |
| `ServiceUnreachable` | page | at least two nodes see the same probe fail for 5 minutes (one, in a fleet of one node). a target under 35 minutes old whose name never resolved waits, since a resolver that asked before the record existed says "no such name" for half an hour |
| `ServiceStale` | page | a registry service's heartbeat is more than `within` seconds behind, or missing from its machine, for 5 minutes |
| `CertExpiring` | info | a probed certificate expires within 14 days |
| `DiskAlmostFull` | page | a writable filesystem is under 10% free, or under the machine's own `minDiskFree`, for 15 minutes |
| `DiskFillingFast` | info | a filesystem under 25% free will be full within a day, at the last 6 hours' rate |
| `NodeUnhealthy` | page | a node's prometheus, loki, alertmanager or blackbox exporter is down for 5 minutes while its machine is up |
| `LogsBacklog` | info | a machine's buffer for one node is over half full for 15 minutes |

a machine that goes down is one notification, not one for each thing that was
running on it.

`alerting.receivers` adds webhooks beside the app's, for a program that acts on
an alert instead of showing it. every node needs the same ones, since any node
may be the one that posts:

```nix
services.phoebe.alerting.receivers.responder = {
  urlFile = "/run/agenix/responder-url"; # the URL alone, nothing else
  severities = [ "page" ];               # both when left out
};
```

## sharp edges

- **addresses are written down, not discovered.** every machine reaches the
  others by the `address` in the registry. a machine that rejoins the tailnet
  with a new address stays unreachable until the registry says so.
- **darwin's daemons start before the tailnet does.** a program bound to the
  tailnet address exits until tailscaled brings the address up, and launchd
  starts it again every 10 seconds until then. `/var/log/phoebe-<name>.log`
  says so, loudly.
- **a session outlives a revoked grant.** a grant taken back stops new
  sign-ins within the minute whois answers are kept, but a session already
  issued lasts its week, unless the session key it was signed with goes.
- **a resolved alert's summary can be lost.** `ALERTS` keeps labels, not
  annotations. phoebe remembers the summary of every alert it saw fire, and
  looks up the notice line of one it didn't. an alert alertmanager held
  back, so never sent, that resolved before phoebe restarted shows as its
  rule and its machine.
- **a chart starts where the node's prometheus does.** a node that lost its
  data, or joined last week, draws nothing before then.
- **the past is a share, not a culprit.** a moment on the timeline knows how
  many of a service's checks failed, not which node's. the service's own screen
  does, one line per node.
- **the firewall is the only fence on nixos.** the programs listen on every
  interface there, so a machine with `networking.firewall.enable = false`
  serves its metrics to whoever asks.
- **a crash-looping launchd job flickers.** the reporter counts a job as
  failed only while it isn't running, so one that launchd restarts every 10
  seconds can look healthy half the time.
- **the tailnet has to allow the ports.** phoebe opens
  [them](docs/stores.md#ports) in a nixos machine's firewall, but the tailnet's
  policy is yours. a machine the nodes may not reach looks exactly like one
  that's down.

## where to read on

- [docs/stores.md](docs/stores.md): what every machine and node runs, the ports,
  and how alerts travel.
- [docs/app.md](docs/app.md): the server. signing in, the tunnel, where each
  number comes from, the logs, the pushes and every route.
- [docs/cli.md](docs/cli.md): the commands, how a digest is made, and the skill for
  coding agents.
- [docs/web.md](docs/web.md): the web app. the screens, how it updates itself, the
  design system, the budgets and the contract with the server.
- [docs/development.md](docs/development.md): working on it. the simulated fleet,
  the tests, ci, releases and the file structure.

## hacking on it

```bash
nix develop        # the toolchain
nix flake check    # everything ci runs on this system
nix run .#demo     # the app over the simulated fleet

nix develop -c e2e      # the browser tests, over the tree as it is
nix develop -c shots    # every screen and state, light and dark, in web/shots
```

commits follow conventional commits, and a pull request raises the version in
`Cargo.toml` unless it's labeled `no-release`.

## releases

a push to `main` that brings a new version builds phoebe for x86_64-linux,
aarch64-linux and aarch64-darwin, pushes it and the web app to my cache, tags it
and releases it. with the cache, no machine compiles rust to look at a graph:

```nix
nix.settings = {
  extra-substituters = [ "https://cache.r3dlust.com" ];
  extra-trusted-public-keys = [
    "cache.r3dlust.com-1:Wdkf9mes2ued0P7C7CL3Jax1b4KPuJwQpM3h4G/Z+yI="
  ];
};
```

---

the lamp is lit and pointed at the room. the first thing it found was a
laptop failing a job nobody had noticed.
