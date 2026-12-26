# phoebe

a lamp for a nix fleet, so i can see what's on fire.

phoebe is the observability app for my nix fleet. underneath it are nix
modules that collect every machine's metrics and logs, store them on several
machines at once, and turn them into alerts, all generated from one registry
of the fleet's machines and services. on top, the `phoebe` binary serves a
web app over those stores, from every machine that keeps them, and pushes an
alert that pages to my phone.

named after phoebe, the titaness of the bright moon, who married coeus. coeus
deploys the fleet, so it seemed only fair that his wife keep an eye on it.

## why

one monitoring box is one more machine that can be down, and it's always down
on the night something else is too. phoebe has no such box. a handful of
machines, the nodes, each keep a full copy of everything, and any one of them
can be off while the others go on storing, answering and alerting.

it runs stock prometheus, loki and alertmanager underneath, headless, with no
grafana. the fleet describes itself once, and every scrape target, probe,
alert rule and log route follows from that description, so nobody hand-edits
a `prometheus.yml`.

## the registry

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
  web.enable = true; # on the nodes: the app, see below
};

# on lab, where the backup job writes its gauge
services.phoebe.textfileDirectories = [ "/var/lib/backup/metrics" ];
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
  machine is cut out of the alert's rule itself, so the alert is absent
  from pushes and from the app, its timeline included. a name phoebe has no
  alert for fails evaluation.
- **`services`** is every service worth watching. a service is its `machine`
  and its `name` together, so norn can run on both oracles under one name,
  each its own service with its own alerts. one machine running two services
  of one name fails evaluation, naming the pair. `unit` is the full systemd
  unit name, or the launchd label on darwin. `probes` take `http` (a URL that
  answers 2xx), `tcp`, `smtp` and `imap` (a `host:port`, with `tls = true` for
  the ports that start with TLS), and `dns` (a server, plus the `query` it
  should answer).
- **`heartbeat`** is for a service that serves nothing and whose unit never
  fails, a timer's oneshot that exits 0 whatever happened, say. it names a
  gauge on the service's machine holding the unix time the service last knew
  itself healthy, and `within`, how many seconds it may fall behind. the job
  keeps the gauge, and it stops moving both when runs go wrong and when they
  stop happening, which is the point: either way `ServiceStale` pages. a
  service can have a heartbeat beside a unit and probes, or nothing else.

every machine's node exporter serves the `*.prom` files of
`services.phoebe.textfileDirectories` (globs allowed, empty by default), so
a job writes its gauge into a file there and every node scrapes it. the
directory has to be readable by the node exporter's user.

every machine writes the registry to `/etc/phoebe/fleet.json`, with its own
name as `machine`, for the app to draw from.

## what runs where

every machine runs the agent:

- **node exporter**, with the systemd collector on nixos. on darwin, a
  launchd job writes the state of every `org.nixos.*` job, and of every job
  the registry names, into its textfile directory every 30 seconds, so a
  launchd daemon that dies alerts just like a failed unit.
- **vector**, reading the journal on nixos and `services.phoebe.logs.files`
  (`/var/log/*.log`) on darwin, where a file it hasn't seen before is read
  from its end and a file untouched for a day is skipped, so a mac sends what
  its daemons write from the day it joins. it sends every line to every node's loki, one
  sink per node, and each sink has a disk buffer of its own
  (`logs.bufferSize`, 512 MiB). a node that's down holds up nothing but its
  own backlog, and gets all of it once it's back. a buffer that fills drops
  the newest lines for that node only. when a nixos machine shuts down,
  vector stops before loki and the network do, so it still sends what it
  holds. a node it can't reach by then costs a minute, and gets the rest
  after the next start. on nixos each line is labelled with
  its machine, its level and its unit, where instances of one unit share a
  label: every `session-<n>.scope` is `session.scope`, every
  `coeus-job-<n>.service` is `coeus-job.service`, every `user@<uid>.service`
  is `user@.service`.

every node also runs:

- **prometheus**, which scrapes every machine's node exporter and vector,
  every service's metrics, and every node's prometheus, loki, alertmanager
  and blackbox exporter. it also asks every node's blackbox exporter to run
  every probe, so each prometheus holds every node's view of every service.
  that makes a target see the square of the node count in probes, so probes
  run once a minute (16 a minute per target with four nodes) while every
  other scrape runs every 15 seconds. it keeps metrics for
  `node.retention.metrics` (90 days).
- **loki**, keeping logs for `node.retention.logs` (30 days). every machine
  pushes as one tenant, so its limits (16 MB/s, bursts of 32, 20,000 active
  streams) are the whole fleet's. it refuses logs while its disk is more
  than `node.logsDiskLimit` full (0.9), and the machines' buffers hold them
  until there is room again.
- **alertmanager**, in one gossip cluster with the other nodes. every
  prometheus sends its alerts to every alertmanager, and the cluster makes
  sure each notification goes out from one of them only.
- **the blackbox exporter**, which runs the probes.

on nixos these are nixpkgs' own services, fed phoebe's generated
configuration. they listen on every interface, and the firewall opens their
ports on `services.phoebe.interface` (`tailscale0`) alone. nix-darwin has no
modules for the stores, so on darwin phoebe runs them as launchd daemons of
its own, as a hidden `_phoebe` user, and every program binds to the tailnet
address and nothing else. a mac on a home lan has no business sharing its
metrics with the smart fridge.

| port | what | where |
| --- | --- | --- |
| 9100 | node exporter | every machine |
| 9598 | vector's own metrics | every machine |
| 9090 | prometheus | nodes |
| 3100 | loki | nodes |
| 9093 | alertmanager | nodes |
| 9094 | alertmanager gossip, TCP and UDP | nodes |
| 9115 | blackbox exporter | nodes |
| 45731 | the app's sign-in, over tls | nodes, from every device that signs in |

## alerts

every rule carries a `severity`: `page` is meant to reach a phone, `info`
only shows up in the app.

| alert | severity | fires when |
| --- | --- | --- |
| `MachineDown` | page | an `alwaysOn` machine's node exporter is unreachable for 5 minutes |
| `UnitFailed` | page | a registry service's unit or launchd job has failed for a minute |
| `UnitFailed` | info | any other systemd unit, or `org.nixos.*` job, has failed for a minute |
| `ServiceUnreachable` | page | at least two nodes see the same probe fail for 5 minutes (one, in a fleet of one node) |
| `ServiceStale` | page | a registry service's heartbeat is more than `within` seconds behind, or missing from its machine, for 5 minutes |
| `CertExpiring` | info | a probed certificate expires within 14 days |
| `DiskAlmostFull` | page | a writable filesystem is under 10% free, or under the machine's own `minDiskFree`, for 15 minutes. macos's helper volumes (Preboot, Update, VM and the like) share their container's space with the data volume, so only the data volume counts |
| `DiskFillingFast` | info | a filesystem under 25% free will be full within a day, at the last 6 hours' rate |
| `NodeUnhealthy` | page | a node's prometheus, loki, alertmanager or blackbox exporter is down for 5 minutes while its machine is up |
| `LogsBacklog` | info | a machine's buffer for one node is over half full for 15 minutes |

a machine's `mute` turns any of these off for that machine alone: the rule
skips it, so the alert never fires there.

an alert about a service labels it with the service's `name` as `service`
beside its `machine`, and its summary names both: "norn on oracle-2 is
missing norn_healthy_timestamp_seconds". a service's own metrics are
scraped as the job `service-<machine>-<name>`.

alertmanager groups notifications by alert, machine and service, and posts
them to `alerting.webhook` in its webhook format. on a node running the app,
that's the app's hook unless set otherwise. while `MachineDown` fires
for a machine, it holds back that machine's `ServiceUnreachable`,
`ServiceStale`, `UnitFailed`, `NodeUnhealthy` and `CertExpiring`, so a
machine going down is one notification. that only works because
`MachineDown` fires first: its scrapes fail within 15 seconds, probes within
a minute, and a heartbeat goes missing with the scrape that lost it, and all
three rules wait 5 minutes.

`alerting.receivers` adds webhooks beside that one, for a program that acts on
an alert instead of showing it. every node needs the same ones, since any node
may be the one that posts.

```nix
services.phoebe.alerting.receivers.responder = {
  urlFile = "/run/agenix/responder-url"; # the URL alone, nothing else
  severities = [ "page" ];               # both when left out
};
```

a webhook's URL is often its only password, so it comes from a file and stays
out of the nix store. alertmanager opens the file each time it posts. on nixos
what it opens is systemd's copy, made when `alertmanager.service` starts, so a
new URL takes a restart of it. while the file is missing, alertmanager logs an
error for that receiver alone and the others get theirs.

## the app

`phoebe web` is the app the fleet is read through: a server next to every
node's stores, and a web app that installs on a phone. each node runs its
own, and each reads its own node's prometheus, loki and alertmanager, so any
one node up is enough to see the fleet. the app is public, through a
cloudflare tunnel every node connects to, and signing in happens on the
tailnet alone.

```nix
# on every node
services.phoebe.web = {
  enable = true;
  publicOrigin = "https://phoebe.example.com";
  # 64 hex digits a line (`openssl rand -hex 32`), the same file on every node
  sessionKeyFile = config.age.secrets.phoebe-session-key.path;
  # every node signs in at https://<node>.<domain>:45731
  signin.domain = "tail0000.ts.net";
  tunnel = {
    id = "6f1c2a9e-3b7d-4e58-9a0c-d2e4f6a8b1c3"; # `cloudflared tunnel create`
    credentialsFile = config.age.secrets.phoebe-tunnel.path;
  };
  push = {
    vapidKeyFile = config.age.secrets.phoebe-vapid.path;
    subscriptionsFile = config.age.secrets.phoebe-push-subscriptions.path;
    edit = "agenix -e secrets/phoebe-push-subscriptions.age"; # shown beside a new entry
  };
};
```

on nixos that's a `phoebe-web` systemd service, as a user of its own, in the
same tight sandbox as coeus web's, which cloudflared and the tailscale cli it
runs share. it gets the session key and the tunnel's credentials as systemd
credentials, so they can stay root's, linked from `/run/credstore`, where
systemd leaves out one whose file is missing instead of failing the start:
the app then names the file in the journal and tries again a minute later,
so a secret that isn't there yet never fails the switch. the push key and the
list it reads as they are, as its user (agenix's `owner`). on darwin it's a
launchd daemon running as `_phoebe`, which must be able to read every file
it's given, logging to `/var/log/phoebe-web.log`. either way it runs:

```bash
phoebe web --fleet /etc/phoebe/fleet.json \
  --socket /run/phoebe-web/origin.sock --hook 127.0.0.1:7981 --web-dir <phoebe-web> \
  --origin https://phoebe.example.com \
  --session-key-file /run/credentials/phoebe-web.service/phoebe-web.session-key \
  --signin-port 45731 --signin-cert /var/lib/phoebe-web/cert.pem --signin-key /var/lib/phoebe-web/key.pem \
  --capability r3dlust.com/cap/phoebe \
  --signin-url https://lab.tail0000.ts.net:45731 --signin-url https://altar.tail0000.ts.net:45731 \
  --tunnel-id 6f1c2a9e-... --tunnel-credentials-file /run/credentials/phoebe-web.service/phoebe-web.tunnel \
  --push-key-file /run/agenix/phoebe-vapid \
  --push-subscriptions-file /run/agenix/phoebe-push-subscriptions \
  --push-edit 'agenix -e secrets/phoebe-push-subscriptions.age'
```

the app is served on a unix socket only its own user can open, for
cloudflared (`/var/lib/phoebe-web` on darwin, where `/var/run` empties at
boot). the hook listens apart from it, on loopback, whatever else changes.

### signing in

anyone gets the app and `/api/hello` (where to sign in, the build, the
schema); everything else under `/api` is an empty 401 without a session.

signing in is a site of its own, served over tls with the node's own
`*.ts.net` certificate on its tailnet addresses alone, so nothing that comes
through cloudflare can reach it, whatever it carries. the app, loaded from
the public origin, makes a p-256 key pair the browser won't export and posts
its public half to `/auth/session`, signed. wireguard vouches for the caller's
tailnet address, `tailscale whois` names the login and the node behind it
(any local user may ask), and the node gets a session when the tailnet policy
grants it phoebe's app capability, `r3dlust.com/cap/phoebe` unless
`signin.capability` says otherwise, toward the node it asks. `/auth/ping`
answers 204, which is how the app knows it's on the tailnet. both let in the
public origin alone, private network access preflights included.

the sign-in port is 45731. coeus web signs in on 45730 on the same nodes, so
phoebe's sits right beside it, where nothing else listens, and opens on the
tailnet interface alone. `phoebe-web-cert` asks tailscaled for the node's
certificate when the app starts and every hour after, which needs https
certificates enabled for the tailnet, and the app picks up a renewed one
without restarting. `signin.certFile` and `signin.keyFile` point it at one you
already have instead.

a session is a token every node checks on its own: an hmac, under the
fleet's session key, over the login, the node, the browser's public key and
when it ends, a week after signing in. the key file holds one or more keys,
64 hex digits a line; the first signs and all of them check, so rotating
means putting a new key first and dropping the old one a week later, or right
away to end every session. every request also carries `Phoebe-Proof:
<ms>.<signature>`, the private key's signature over the method, path and
query, that moment and the token's hash. a copied token is useless without
the browser that holds the key, and a captured proof replays only within two
minutes, on the same request. a stream ends when its session does, with an
`expired` event. the app then opens `/signin`, which asks every node's
sign-in address every few seconds and signs itself in through the first that
answers, then takes you back to the screen you were on. a session past a day
old renews the same way, unseen, whenever the device is on the tailnet.

### the tunnel

a node connects to the cloudflare tunnel only while it can serve. every 2 s
it checks that tailscale runs, holds its long poll to the coordination server
and warns about neither that server nor its relays, and that its own
prometheus, loki and alertmanager say they're ready (`/-/ready`, `/ready`).
three passes in a row bring the tunnel up and five fails in a row take it
down, so a store restarting into a new version never bounces it. no other node
is asked, so the last node standing keeps serving.

cloudflared runs as the app's child, `cloudflared tunnel --config
cloudflared.json --protocol quic run` with a 10 s grace period, the config
written beside the socket: the tunnel, its credentials, and the socket as its
only ingress. leaving the tunnel sends it SIGTERM, then SIGKILL 15 s later;
one that dies while the node is ready comes back after 1, 2, 5, then 10 s. it
stays in the app's process group, so systemd's control group and launchd's
process group take it down with the app however that dies.

what cloudflared logs goes to the app's own log, minus what it calls an error
and isn't: a request whose browser went away, which is how every live stream
ends, and its connections closing once it's told to leave. a connection lost
for any other reason stays in.

with no node in the tunnel cloudflare answers 530. `lib.offlineWorker {
nodes }` is a Worker for the app's route that answers with phoebe's own
offline page instead, listing the nodes and reloading as soon as one is back,
and passes everything else through untouched, streams included. it's one es
module built from plain strings, so every system evaluates the same store
path, which is what a fleet declaring it on every machine needs. `nix build
.#offline-worker` writes it out.

### where the answers come from

every 15 seconds a task asks the node's prometheus for what moves at every
scrape, the alertmanager for what the cluster fires, and every node's
prometheus, over the tailnet with two seconds to answer, which of those
alerts it fires itself. every open stream gets the numbers as one small
`pulse`, and a `change` with only the machines and services that differ from
the tick before, if any do. a browser gets the whole `fleet` when it
connects, and again if it falls too far behind to be sent every change.

an answer that doesn't come leaves the last one standing for a minute. after
that its numbers are gone rather than zero, and a machine keeps the state it
was last seen in.

since when a state holds takes prometheus a walk over everything it keeps, so
that's asked in the background, one query at a time: at the start, and again
when a tick meets a state it can't tell the start of. a change the ticks see
begins when they see it. until it's known a since is absent, and once it's
known it stays put for as long as the state does.

- **machines** are up while their node exporter answers. one that doesn't is
  down if it's `alwaysOn`, and resting if it isn't. vitals and hardware are
  the last scrape, however long ago for the hardware, so a resting desktop
  keeps its specs.
- **volumes** are the filesystems that are really there: no memory, network,
  boot or recovery ones and no disk images. those that share a disk's space
  are one entry, which on a mac makes every apfs volume of a container `/`.
- **units** come from the systemd collector on nixos and the launchd
  reporter on darwin, read as the same states. a failed unit fails from when
  its `UnitFailed` went pending.
- **probes** are one view per node, from `probe_success` and
  `probe_duration_seconds` labelled with the node that ran them.
- **heartbeats** are fresh, late (behind by more than `within`), missing
  (the machine answers without the gauge) or unknown (the machine doesn't
  answer). late or missing fails the service, as a failed unit does.
- **alerts** are the cluster's firing ones, then those that resolved in the
  last day, which come from every node's `ALERTS` series. an alert's id is
  alertmanager's fingerprint, which phoebe works out from an `ALERTS`
  series' labels the same way, and the second that firing began,
  `<fingerprint>-<epoch seconds>`. the fingerprint alone names the latest
  firing, which is what a push links to.

every PromQL phoebe sends lives in one table, `src/web/live/promql.rs`:

| series | PromQL, roughly |
| --- | --- |
| up | `up{job="node"}` |
| last up, last down, and the same of probes and units | `max_over_time(timestamp(up == 1 or 0)[7d:1m])`, then `[90d:15m]` for what is older |
| boot, arch, cores, memory, disk size | `node_boot_time_seconds`, `node_uname_info`, `node_cpu_seconds_total`, `node_memory_*`, `node_filesystem_size_bytes{mountpoint="/"}` |
| cpu | one minus the idle modes' rate over every mode's, by machine |
| mem | `MemAvailable` over `MemTotal` on linux, app, wired and compressed memory over the total on darwin |
| swap | used over total, under each system's own names, unset without any |
| disk, load | `/`'s free over its size, `node_load1` |
| volumes | the same of every filesystem on a disk |
| read, write | `node_disk_*_bytes_total` of the machine's own disks, no mappings, arrays or images |
| temperature | the hottest sensor that reads between 0 and 125 °C |
| rx, tx | `node_network_*_bytes_total` of the machine's own interfaces, no tunnels or bridges |
| units | `node_systemd_unit_state` and `phoebe_launchd_job_failed`, `ALERTS_FOR_STATE{alertname="UnitFailed"}` |
| stores | `up{job=~"prometheus\|loki\|alertmanager\|blackbox"}` |
| probes | `probe_success`, `probe_duration_seconds`, `probe_ssl_earliest_cert_expiry` |
| heartbeats | each heartbeat's gauge on its machine, labelled with its service |
| latency | the slowest probe of a service from each node, in ms, each probe's the median of the step, unless one failed for half of it |
| trends | the measures above over each step, and `avg_over_time` of `up`, of `probe_success` over every node and of each unit's active state |
| alerts | `ALERTS`, `ALERTS{alertstate="firing"}` and its `max_over_time` |

a service's series are the ones labelled with both its name and its
machine, so two services of one name never read each other's probes,
certificates or heartbeats.

a trend is every machine's measures and every service's checks over one window,
one range query per series, of 240 points for each named range and about as
many for any other. a point covers the whole step before it, and points fall
on whole steps since 1970, so the last one is never a dip that isn't there
and two browsers that ask within a step get the same answer. what was measured
doesn't change, so phoebe keeps the points it got, by step, and asks prometheus
only for the ones a window adds. the five named ranges are brought up to date
every minute whether anyone looks or not, so opening the app never waits for
prometheus.

### the logs

a page of logs is loki's `query_range` over the labels the data plane sets
(`machine`, `unit` and `level` from the journal, `machine` and `file` from a
darwin log file), and the tail bridges loki's tail websocket. a search that
finds little looks back in ever longer stretches and answers after a second
and a half with what it has and how far it got, and the app carries on from
there as you scroll. a time loki is too slow for is asked again in shorter
stretches.

the tail is for what's new. when loki closes it or it falls behind, phoebe opens
it again and reads what came after its newest line, so none of those go missing.
the hours of old lines a machine sends at once when it's back from an outage can
be more than a tail carries. those are on the next page you load.

most programs write a time and a level of their own before the message, or the
whole line as json or logfmt, and the journal files nearly all of it at info.
phoebe takes such a line apart before it sends it: the level the line names
itself (`level=warn`, `WARN`, `[error]`, klog's `E1225`), the message alone,
and the fields beside it by name. empty lines are dropped, and one that carries
on the line before it, like a stack trace, is marked so the app folds it under
that one.

how many lines there are over time comes in at most 120 buckets on round times,
by level. those are kept like the trends are, and a bucket is counted again
until 5 minutes after it ends, as lines come in a little late. a machine that
was cut off sends its backlog when it is back, however late, so everything kept
is counted again in the background too: such lines are in the chart within
about a quarter of an hour, or an hour in one longer than a day. up to a day at
a time, a line counts at the level it names itself, as long as it names it with
a word: pino's `50` and klog's `E` count as the journal filed them, and
searching for the level still finds them. for longer than a day every line
counts at the one the journal gave it, because reading a month of text to find
out is more than loki has patience for.

### pushes

alertmanager posts every notice to `POST /hook` on the hook's listener. for
each alert of a notice phoebe logs one line, `notice {"alert":...}` with the
alert's id, whether it resolved, its summary, and how many devices took the
push. vector ships that line to every node's loki like any other, which is
how every node's timeline shows who pushed what without asking its peers.

only `severity = page` alerts push. phoebe reads the VAPID key and the
subscription list at every send, so editing them needs no restart, and
sends a declarative web push through gjallar: the summary as the title,
`<origin>/alerts/<id>` as the place a tap opens, and the alert's id as the
tag, so the resolution replaces the firing notice on the phone. the cluster
sends each notice from one node, so one phoebe pushes it. one that can't read
its key or its list answers 500, alertmanager tries again, and another node
sends it instead.

the device screen is where a device subscribes. `/api/push` answers the
public half of the key pushes go out with, worked out from the private one so
the two can't disagree, and for each subscription in the list the first 16
hex digits of its endpoint's sha-256, plus the `edit` command. the app hashes
its own endpoint the same way, which is how it tells "subscribed, not in the
list yet" from "on" while the server learns nothing it didn't have. a tap
subscribes, and the app shows the entry to add to the list, name and all,
with a copy button and the `edit` command:

```json
[{ "name": "iphone", "endpoint": "https://web.push.apple.com/…", "keys": { "p256dh": "B…", "auth": "…" } }]
```

a subscription the browser replaced, or one made under a key the node no
longer serves (which the app makes again on its own), shows as changed, with
the new entry to put in place of the old one; turning it off shows the name to
take out. on an iphone only the home screen app gets notifications, so a
safari tab says to add it there. without `push`, `/api/push` is a 404 and the
app offers nothing.

safari shows a declarative push by itself and opens its link on a tap.
elsewhere the service worker shows it, anything it can't read as a plain
"phoebe" (a site whose push shows nothing loses the permission), and a tap
opens the alert in the window already open, or in a new one.

### the simulated fleet

`phoebe web --fixture` serves the same routes over a simulated fleet, for
working on the web app with no fleet at all:

```bash
# the server, the simulated fleet and the built web app on http://127.0.0.1:7980
nix build .#phoebe-web -o result-web
nix develop -c cargo run --release -- web --fixture --web-dir result-web

# or the web app from source, with hot reload on http://127.0.0.1:5173, against
# a fixture running on 7980
cd web && bun install && bun run dev
```

to work on the web app over the real fleet instead, on a node or anywhere
that reaches one:

```bash
nix develop -c cargo run --release -- web --local 127.0.0.1:7980 --web-dir result-web
```

`--local` reads the stores of the node that `--fleet` (`/etc/phoebe/fleet.json`
unless given) names as its `machine`, and serves them to anyone on this machine,
with no session, sign-in, hook, push or tunnel. that's also why it refuses an
address that isn't loopback, and a request that calls it by any other name.

the simulated fleet is the real one, with the same six machines, its
services and their probes. derp runs on both oracles, and so does norn, the
dns sync job, whose heartbeats stay fresh. its clock starts at 15:42 on 2026-11-25 with
lavalink failed on oracle-1 (a page), derp's certificate about to expire
(info), a full disk on oracle-2 resolved two hours earlier, lab unable to
reach r3dlust.com while every other node can, and both desktops resting.
over the next 18 minutes lab's route comes back, lavalink is restarted, derp
renews its certificate and the laptop wakes. from 16:00 on it's all clear.

every answer is a function of the moment alone, so a moment looks the same
however the clock got there. `--speed` sets how fast the clock runs (`0`
holds it), and `POST /fixture/seek?t=<seconds>[&speed=<x>]` moves it, which
is what tests do. `--web-dir` serves a built web app beside the api. anyone
who reaches the listening address gets in: it's a made-up fleet, it has
nothing to hide. `--signin` asks its readers to sign in, as a node does, and
signs in whoever asks on the same address, as `gustavo@github` on `iphone`,
under a session key made up per run.

the routes, from either:

| route | answers |
| --- | --- |
| `GET /api/hello` | the build, the schema version and the sign-in addresses |
| `GET /api/stream` | server-sent events: the whole `fleet` on connect, then a `change` with what differs whenever something does, and a `pulse` of numbers at every scrape |
| `GET /api/trends?range=<r>` | every measure of every machine and the checks of every service, on one grid, over `1h`, `6h`, `24h`, `7d` or `30d`. `from=<ms>&to=<ms>` in place of the range takes any 5 minutes to 90 days |
| `GET /api/latency?service=<machine>/<name>&range=<r>` | how long each node's probes of it took, and when they failed, on the same grid. takes `from` and `to` too |
| `GET /api/logs?machine=&unit=&level=&q=&from=&to=&before=&order=&limit=` | a page of 200 lines, newest first, 1000 at most, and the `before` of the next one. `order=oldest` gives the first lines from `from` on |
| `GET /api/logs/tail?machine=&unit=&level=&q=&after=<id>` | server-sent events: the lines that arrive, beginning with what came after the line `after` names |
| `GET /api/logs/around?machine=&unit=&id=&n=` | a line and the `n` its unit wrote before and after it, 40 unless given |
| `GET /api/logs/volume?machine=&unit=&level=&q=&range=<r>` | how many lines there are over time: errors, warnings and the rest. takes `from` and `to` too, up to 30 days |
| `GET /api/logs/sources` | every unit that wrote in the last 24 hours, with its machine, its service, its lines and its errors |
| `GET /api/alerts?range=<r>` | the alerts that fired within the range (24h unless given), newest first |
| `GET /api/alerts/<id>` | an alert, each node's pending, firing and resolved, and who pushed it |
| `GET /api/push` | the key a device subscribes with, the hashes of the subscriptions pushes go to, and the `edit` command |
| `GET /auth/ping` | 204, on the sign-in listener, so the app knows it's on the tailnet |
| `POST /auth/session` | a session for the key the body names, on the sign-in listener |
| `POST /hook` | alertmanager's notices, on the hook's own loopback listener; not served by the fixture |

in the log routes `machine` and `unit` are lists, `lab,altar`, and a `!` before
a name leaves it out. `level` is the least severe one wanted. `q` is a search:
a line has to hold every word of it, every `"phrase"` and every `/regular
expression/`, in any case, and a `-` before one leaves out the lines that hold
it. it's looked for in the line as the program wrote it, before phoebe takes it
apart. a search phoebe can't read is a 400 that says why in plain words, which
the app shows as is.

### the web app

`web/` is a svelte 5 app built by vite, with bun as the package manager and
`bun2nix` turning its lockfile into the `phoebe-web` package. it opens one
`/api/stream` for what is true now, and asks `/api/trends` for the window on
screen. every answer is checked against the generated types where it arrives,
so nothing past the parser second-guesses its data.

one moment is on screen at a time, and it's the same one on every screen. a
timeline runs over the app on a desktop, and over the tabs on a phone: how busy
the fleet was, what happened as colored marks, and a playhead. usually it sits
at now and everything follows the stream. drag it back and the dials, the
states and the charts go to that moment in the same frame, because the window's
trends are already in the browser, and the logs follow when you let go. what is
read from the past is violet, so 3 am never passes for now.

the range next to the timeline (1h, 6h, 24h, 7d or 30d) is the axis of every
chart in the app. on a desktop, dragging across a chart zooms to that span. two
arrows step from one thing that happened to the next: an alert, a machine that
restarted or didn't answer, a service that missed checks, a burst in the logs.
the moment, the range and a log search are all in the address, so a link opens
on what you were looking at.

the screens:

- **the fleet**, `/`: how things are in one line ("2 things are wrong"), then
  what is wrong, the gravest first. every machine as dials, as tracks of one
  measure under each other, or as a table, whichever you left it on. a
  desktop that's off shows as resting, not down. every service with its checks
  over the window, and what happened in it.
- **a machine**, `/machines/<name>`: everything measured on it on one axis, its
  log, its volumes, units, services and hardware.
- **a service**, `/machines/<machine>/services/<name>`: its checks, how long
  each node takes to reach it, washed in red where one couldn't, the cpu and
  memory of the machine it runs on, its certificates and its log.
- **the logs**, `/logs`: every line of the fleet, live, or around the moment on
  screen. it narrows by machine, unit, level and search, and each machine or
  unit can be picked or hidden. lines that repeat fold into one with a count.
  while you read further down, new lines wait behind a button instead of
  pushing the text away. a line opens into its fields and what its unit wrote
  around it.
- **alerts**, `/alerts`: what fires, then the last 30 days by day. alerts that
  one failure set off are one row, led by the one that explains the rest.
- **an alert**, `/alerts/<id>`: where a notification opens. it zooms to the time
  the alert was firing and shows how the checks and the machine went meanwhile,
  which node saw it when, which one sent the notification, and the log from
  then.
- **this device**, `/device`: its session, its notifications, its theme (system,
  light or dark), how each node's stores are, and the keyboard shortcuts.

"go to" (`⌘K` on a desktop, the last tab on a phone) finds a screen, a machine,
a service, a unit's log, something that happened, or a time: `3:12`, `yesterday
9:00`, `40m`.

checks count as missed once they add up to a minute within half an hour, or to
3% of a longer stretch where the window is a week or more. one probe lost on a
busy path says nothing about the service behind it. the strip of checks, what
happened and how a service stood in the past all read that from one place,
`web/src/lib/derive/checks.ts`, so they can't tell three different stories.

the app installs on a home screen as a violet crescent, and fills the screen
there. it opens on the fleet as this device last saw it and corrects that once
the stream answers. a service worker keeps a copy of the build and answers
every navigation from it, so the app opens without the network and waits for a
node to answer. a new build installs in the background and takes over at the
next launch, or as soon as the app leaves the screen. when the server speaks
a newer contract than the app does (`schema` in `/api/hello`), waiting would
leave the app unable to read anything, so the new build takes over at once and
reloads the page. `phoebe web` sends the `.br` or `.gz` the build writes beside
every text file to a browser that takes it.

several nodes answer for one site, and a release reaches them one by one. for
those minutes a browser can get the app's page from one node and ask another,
which has a different build, for its scripts. the build names those files by
their content and keeps them under `/assets`, and a node without the file
answers 404, marked so that nothing between it and the browser keeps the answer.
the service worker keeps a build only when all of it came from nodes that have
it, and otherwise stays with the one it has and tries again later. a build that
was kept incomplete anyway is replaced by the next one at once.

### the design system

`web/design/system.md` is the design system: the colors of both themes, two
type families in ten sizes and three weights, a spacing scale, the radii and
the rule weights, then every component and how it moves. three rules shape the
rest of it. everything on a screen lies on one time axis. violet means not now.
and nothing moves by itself: a value changes in place, lines that arrive wait
while you read, and what isn't known yet keeps its room, so its arrival shifts
nothing.

`web/scripts/design-gate.ts` holds the build to it. it reads the built css,
as the minifier wrote it, and the markup of every component, and fails on any
color, font size, family, weight, radius, spacing or rule weight the system
doesn't list. the token blocks must match the system's word for word, give or
take how the minifier spells a color. a value off the scale fails ci, so the
app can't drift one hex code at a time.

### checks and budgets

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
```

the end-to-end tests run one browser at a time, each against a `phoebe web
--fixture` of its own, and move its clock to the state they test: the fleet
firing and all clear, a moment in the past on every screen, an alert opened as a
notification opens it, an alert resolving while it's open, and the logs searched,
narrowed, followed and scrolled. one file does nothing but watch: it opens every
screen, goes around the app and lets the fleet live for a while, and fails if a
screen comes up twice, empties, or if anything on it moves. a fixture with
`--signin` drives signing in, coming back to the alert a notification opened, a
session the server refuses or a stream says expired, a device the tailnet policy
keeps out, and every notification state of the device screen against a stubbed
`PushManager`. an app the server no longer speaks to becomes the new one, and a
release that has reached only some of the nodes waits until it has reached them
all. in chromium the app opens offline, and a push reaches the real service
worker, shows as the hook sent it, and a tap opens the alert in the open window.

`web/perf-budget.json` caps what a cold start on each route loads before its
screen draws, gzipped: the entry, which brings the fleet along, the screen's own
chunk and everything they import.

| route | js | css |
| --- | --- | --- |
| `/` | 58 KiB | 8 KiB |
| every other | 68 KiB | 12 KiB |

a route that outgrows its line fails the check, so a heavier screen has to say
so in the budget file.

`nix flake check` builds the app and runs all of these but the end-to-end
tests and the shots, which want a browser.

### the contract

every shape the app reads is a rust type in `src/web/wire.rs`.
`web/src/lib/wire/types.ts` declares them for the browser, and
`contract/web.json` holds an example of every message, both generated from
those types. a test fails while either file differs from what the types
generate, and `PHOEBE_BLESS=1 cargo test web::` rewrites both, along with
`contract/push.json`, a page alert's push exactly as the hook sends it, which
the service worker's tests read. another test
fails while a kind the types declare shows up in no example, so the contract
can't quietly fall behind the types.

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
- **the tailnet has to allow the ports.** the table above, from every machine
  to every node, and from every node to every machine, and the sign-in port,
  45731, from every device that signs in to every node, granted
  `r3dlust.com/cap/phoebe`.

## file structure

```text
.
├── .github/              # checks for every pull request, and the release
├── flake.nix             # the package, the modules, the checks and a dev shell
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
│   └── push.json         # a page alert's push as the hook sends it
├── worker/               # the offline Worker, its page and its tests
├── web/
│   ├── design/system.md  # the design system, which the design gate holds the build to
│   ├── scripts/          # the design gate, budgets, compression, the service worker, icons and shots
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

## hacking on it

```bash
nix develop        # the toolchain
nix flake check    # the package, its tests and clippy, the web app and its checks,
                   # the rule tests and the nix-darwin module, plus the vm test on linux
nix develop -c lock-web   # regenerate web/.bun.nix after changing web/bun.lock
```

the vm test boots two nodes and an agent on one network standing in for the
tailnet, with the app on both nodes and a push service on each node's
loopback. a tailscale cli of its own says each machine is in the tailnet and
grants phoebe's capability to every address but the agent's, and a
cloudflared of its own does nothing but run. it checks that each node signs
a browser in on its tailnet address and the agent is refused, and reads
every route as that browser over the socket. it checks that both prometheus
scrape all three machines, that each app streams every machine up and every
probe from both nodes, that a line logged on the agent reaches both lokis,
that lines logged while one loki is stopped reach it once it starts again,
that a failed unit fires in both apps seen by both nodes and pushes exactly
once, signed and encrypted, that both apps' timelines show who pushed it,
that stopping a node's loki takes it out of the tunnel within its five
failed probes, and that switching a node off makes the other one fire
`MachineDown` for it and push that. it waits out the real rule durations, so
bring a coffee.

the source's unit tests parse answers recorded from a real node's stores, in
`src/web/live/test/recorded`. to record them again from a node:

```bash
PHOEBE_RECORD=/etc/phoebe/fleet.json nix develop -c cargo test record -- --ignored
```

every pull request runs `nix flake check` on x86_64-linux, kvm and vm test
included, and builds every other check on aarch64-linux and aarch64-darwin.
commits follow conventional commits, and a pull request raises the version in
`Cargo.toml` unless it's labeled `no-release`.

a push to `main` that brings a version with no release yet builds phoebe for
x86_64-linux, aarch64-linux and aarch64-darwin, pushes it and the web app to
`https://cache.r3dlust.com` (key
`cache.r3dlust.com-1:Wdkf9mes2ued0P7C7CL3Jax1b4KPuJwQpM3h4G/Z+yI=`) pinned as
`phoebe-<system>` and `phoebe-web-<system>`, then tags it `v<version>` and releases it. when a pull
request already passed its check on the same tree, the release reuses that
check rather than sitting through the vm test again. a push that releases
nothing builds nothing. the modules put phoebe in every machine's system
packages, so a fleet should take a release tag as its input and keep the
input's own `nixpkgs` (no `follows`): then every machine gets that exact build
from the cache and none of them compiles rust or builds the web app.

---

the lamp is lit and pointed at the room. the first thing it found was a
laptop failing a job nobody had noticed.
