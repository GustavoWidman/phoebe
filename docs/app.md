# the app's server

`phoebe web` is the app the fleet is read through: a server next to every
node's stores, and [a web app](web.md) that installs on a phone. each node
runs its own, and each reads its own node's prometheus, loki and alertmanager,
so any one node up is enough to see the fleet. the readme has [what to
declare](../readme.md#the-app).

on nixos that's a `phoebe-web` systemd service, as a user of its own, in a
tight sandbox that cloudflared and the tailscale cli it runs share. it gets
the session key and the tunnel's credentials as systemd credentials, so they
can stay root's, linked from `/run/credstore`, where systemd leaves out one
whose file is missing instead of failing the start: the app then names the
file in the journal and tries again a minute later, so a secret that isn't
there yet never fails the switch. the push key and the list it reads as they
are, as its user (agenix's `owner`). on darwin it's a launchd daemon running
as `_phoebe`, which must be able to read every file it's given, logging to
`/var/log/phoebe-web.log`. either way it runs:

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

the app is served on a unix socket only its own user can open, for cloudflared
(`/var/lib/phoebe-web` on darwin, where `/var/run` empties at boot). the hook
listens apart from it, on loopback, whatever else changes.

## signing in

anyone gets the app and `/api/hello` (where to sign in, the build, the
schema); everything else under `/api` is an empty 401 without a session.

signing in is a site of its own, served over tls with the node's own
`*.ts.net` certificate on its tailnet addresses alone, so nothing that comes
through cloudflare can reach it, whatever it carries. the app, loaded from the
public origin, makes a p-256 key pair the browser won't export and posts its
public half to `/auth/session`, signed. wireguard vouches for the caller's
tailnet address, `tailscale whois` names the login and the node behind it (any
local user may ask), and the node gets a session when the tailnet policy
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

a session is a token every node checks on its own: an hmac, under the fleet's
session key, over the login, the node, the browser's public key and when it
ends, a week after signing in. the key file holds one or more keys, 64 hex
digits a line; the first signs and all of them check, so rotating means
putting a new key first and dropping the old one a week later, or right away
to end every session. every request also carries `Phoebe-Proof:
<ms>.<signature>`, the private key's signature over the method, path and
query, that moment and the token's hash. a copied token is useless without the
browser that holds the key, and a captured proof replays only within two
minutes, on the same request. a stream ends when its session does, with an
`expired` event. the app then opens `/signin`, which asks every node's sign-in
address every few seconds and signs itself in through the first that answers,
then takes you back to the screen you were on. a session past a day old renews
the same way, unseen, whenever the device is on the tailnet.

## the tunnel

a node connects to the cloudflare tunnel only while it can serve. every 2 s it
checks that tailscale runs, holds its long poll to the coordination server and
warns about neither that server nor its relays, and that its own prometheus,
loki and alertmanager say they're ready (`/-/ready`, `/ready`). three passes
in a row bring the tunnel up and five fails in a row take it down, so a store
restarting into a new version never bounces it. no other node is asked, so the
last node standing keeps serving.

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

with no node in the tunnel cloudflare answers 530. `lib.offlineWorker { nodes
}` is a Worker for the app's route that answers with phoebe's own offline page
instead, listing the nodes and reloading as soon as one is back, and passes
everything else through untouched, streams included. it's one es module built
from plain strings, so every system evaluates the same store path, which is
what a fleet declaring it on every machine needs. `nix build .#offline-worker`
writes it out.

## where the answers come from

every 15 seconds a task asks the node's prometheus for what moves at every
scrape, the alertmanager for what the cluster fires, and every node's
prometheus, over the tailnet with two seconds to answer, which of those alerts
it fires itself. every open stream gets the numbers as one small `pulse`, and
a `change` with only the machines and services that differ from the tick
before, if any do. a browser gets the whole `fleet` when it connects, and
again if it falls too far behind to be sent every change.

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
- **units** come from the systemd collector on nixos and the launchd reporter
  on darwin, read as the same states. a failed unit fails from when its
  `UnitFailed` went pending. a unit with a systemd timer of its own name is a
  job: inactive is how it waits for its next run, since the timer last started
  it, and it only counts as stopped once the timer is.
- **probes** are one view per node, from `probe_success` and
  `probe_duration_seconds` labelled with the node that ran them.
- **heartbeats** are fresh, late (behind by more than `within`), missing (the
  machine answers without the gauge) or unknown (the machine doesn't answer).
  late or missing fails the service, as a failed unit does.
- **alerts** are the cluster's firing ones, then those that resolved in the
  last day, which come from every node's `ALERTS` series. an alert's id is
  alertmanager's fingerprint, which phoebe works out from an `ALERTS` series'
  labels the same way, and the second that firing began, `<fingerprint>-<epoch
  seconds>`. the fingerprint alone names the latest firing, which is what a
  push links to.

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
| timers | `node_systemd_unit_state{state="active"}` and `node_systemd_timer_last_trigger_seconds` of each unit's `.timer` |
| stores | `up{job=~"prometheus\|loki\|alertmanager\|blackbox"}` |
| probes | `probe_success`, `probe_duration_seconds`, `probe_ssl_earliest_cert_expiry` |
| heartbeats | each heartbeat's gauge on its machine, labelled with its service |
| latency | the slowest probe of a service from each node, in ms, each probe's the median of the step, unless one failed for half of it |
| trends | the measures above over each step, and `avg_over_time` of `up`, of `probe_success` over every node and of each unit's active state, or for a job on a timer the share it had not failed while its timer was active |
| alerts | `ALERTS`, `ALERTS{alertstate="firing"}` and its `max_over_time` |

a service's series are the ones labelled with both its name and its machine,
so two services of one name never read each other's probes, certificates or
heartbeats.

a trend is every machine's measures and every service's checks over one
window, one range query per series, of 240 points for each named range and
about as many for any other. a point covers the whole step before it, and
points fall on whole steps since 1970, so the last one is never a dip that
isn't there and two browsers that ask within a step get the same answer. what
was measured doesn't change, so phoebe keeps the points it got, by step, and
asks prometheus only for the ones a window adds. the five named ranges are
brought up to date every minute whether anyone looks or not, so opening the
app never waits for prometheus.

## the logs

a page of logs is loki's `query_range` over the labels the data plane sets
(`machine`, `unit` and `level` from the journal, `machine` and `file` from a
darwin log file), and the tail bridges loki's tail websocket. a search that
finds little looks back in ever longer stretches and answers after a second
and a half with what it has and how far it got, and the app carries on from
there as you scroll. a time loki is too slow for is asked again in shorter
stretches.

the tail is for what's new. when loki closes it or it falls behind, phoebe
opens it again and reads what came after its newest line, so none of those go
missing. the hours of old lines a machine sends at once when it's back from an
outage can be more than a tail carries. those are on the next page you load.

most programs write a time and a level of their own before the message, or the
whole line as json or logfmt, and the journal files nearly all of it at info.
phoebe takes such a line apart before it sends it: the level the line names
itself (`level=warn`, `WARN`, `[error]`, klog's `E1225`), the message alone,
and the fields beside it by name. empty lines are dropped, and one that
carries on the line before it, like a stack trace, is marked so the app folds
it under that one.

how many lines there are over time comes in at most 120 buckets on round
times, by level. those are kept like the trends are, and a bucket is counted
again until 5 minutes after it ends, as lines come in a little late. a machine
that was cut off sends its backlog when it is back, however late, so
everything kept is counted again in the background too: such lines are in the
chart within about a quarter of an hour, or an hour in one longer than a day.
up to a day at a time, a line counts at the level it names itself, as long as
it names it with a word: pino's `50` and klog's `E` count as the journal filed
them, and searching for the level still finds them. for longer than a day
every line counts at the one the journal gave it, because reading a month of
text to find out is more than loki has patience for.

## pushes

alertmanager posts every notice to `POST /hook` on the hook's listener. for
each alert of a notice phoebe logs one line, `notice {"alert":...}` with the
alert's id, whether it resolved, its summary, and how many devices took the
push. vector ships that line to every node's loki like any other, which is how
every node's timeline shows who pushed what without asking its peers.

only `severity = page` alerts push. phoebe reads the VAPID key and the
subscription list at every send, so editing them needs no restart, and sends a
declarative web push through gjallar: the summary as the title,
`<origin>/alerts/<id>` as the place a tap opens, and the alert's id as the
tag, so the resolution replaces the firing notice on the phone. the cluster
sends each notice from one node, so one phoebe pushes it. one that can't read
its key or its list answers 500, alertmanager tries again, and another node
sends it instead.

the device screen is where a device subscribes. `/api/push` answers the public
half of the key pushes go out with, worked out from the private one so the two
can't disagree, and for each subscription in the list the first 16 hex digits
of its endpoint's sha-256, plus the `edit` command. the app hashes its own
endpoint the same way, which is how it tells "subscribed, not in the list yet"
from "on" while the server learns nothing it didn't have. a tap subscribes,
and the app shows the entry to add to the list, name and all, with a copy
button and the `edit` command:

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

## the routes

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

in the log routes `machine` and `unit` are lists, `lab,altar`, and a `!`
before a name leaves it out. `level` is the least severe one wanted. `q` is a
search: a line has to hold every word of it, every `"phrase"` and every
`/regular expression/`, in any case, and a `-` before one leaves out the lines
that hold it. it's looked for in the line as the program wrote it, before
phoebe takes it apart. a search phoebe can't read is a 400 that says why in
plain words, which the app shows as is.
