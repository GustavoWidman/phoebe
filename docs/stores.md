# the stores

what every machine and every node of a fleet runs, the ports in between, and
how an alert gets from a rule to somebody.

## every machine

- **node exporter**, with the systemd collector on nixos. on darwin, a launchd
  job writes the state of every `org.nixos.*` job, and of every job the
  registry names, into its textfile directory every 30 seconds, so a launchd
  daemon that dies alerts just like a failed unit.
- **vector**, reading the journal on nixos and `services.phoebe.logs.files`
  (`/var/log/*.log`) on darwin, where a file it hasn't seen before is read
  from its end and a file untouched for a day is skipped, so a mac sends what
  its daemons write from the day it joins. it sends every line to every node's
  loki, one sink per node, and each sink has a disk buffer of its own
  (`logs.bufferSize`, 512 MiB). a node that's down holds up nothing but its
  own backlog, and gets all of it once it's back. a buffer that fills drops
  the newest lines for that node only. when a nixos machine shuts down, vector
  stops before loki and the network do, so it still sends what it holds. a
  node it can't reach by then costs a minute, and gets the rest after the next
  start. what loki logs for a canceled query and the blackbox exporter for a
  failed probe stays on the machine, and so do the lines `logs.ignore` names,
  by the unit or file that writes them. on nixos each line is labelled with its
  machine, its level and its unit, where instances of one unit share a label:
  every `session-<n>.scope` is `session.scope`, every `coeus-job-<n>.service`
  is `coeus-job.service`, every `user@<uid>.service` is `user@.service`.

every machine's node exporter serves the `*.prom` files of
`services.phoebe.textfileDirectories` (globs allowed, empty by default), so a
job writes its gauge into a file there and every node scrapes it. the
directory has to be readable by the node exporter's user.

every machine writes the registry to `/etc/phoebe/fleet.json`, with its own
name as `machine`, for the app to draw from.

## every node

a node is a machine the registry's `nodes` names. on top of the above it runs:

- **prometheus**, which scrapes every machine's node exporter and vector,
  every service's metrics, and every node's prometheus, loki, alertmanager and
  blackbox exporter. it also asks every node's blackbox exporter to run every
  probe, so each prometheus holds every node's view of every service. that
  makes a target see the square of the node count in probes, so probes run
  once a minute (16 a minute per target with four nodes) while every other
  scrape runs every 15 seconds. it keeps metrics for `node.retention.metrics`
  (90 days).
- **loki**, keeping logs for `node.retention.logs` (30 days). every machine
  pushes as one tenant, so its limits (16 MB/s, bursts of 32, 20,000 active
  streams) are the whole fleet's. it refuses logs while its disk is more than
  `node.logsDiskLimit` full (0.9), and the machines' buffers hold them until
  there is room again.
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

## ports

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

## what an alert says

the readme has [every alert](../readme.md#alerts) and when it fires.

a machine's `mute` turns any of these off for that machine alone: the rule
skips it, so the alert never fires there.

an alert about a service labels it with the service's `name` as `service`
beside its `machine`, and its summary names both: "norn on oracle-2 is missing
norn_healthy_timestamp_seconds". a service's own metrics are scraped as the
job `service-<machine>-<name>`.

on a mac, `DiskAlmostFull` counts the data volume alone, since macos's helper
volumes (Preboot, Update, VM and the like) share their container's space with
it.

## how an alert travels

alertmanager groups notifications by alert, machine and service, and posts
them to `alerting.webhook` in its webhook format. on a node running the app,
that's the app's hook unless set otherwise. while `MachineDown` fires for a
machine, it holds back that machine's `ServiceUnreachable`, `ServiceStale`,
`UnitFailed`, `NodeUnhealthy` and `CertExpiring`, so a machine going down is
one notification. that only works because `MachineDown` fires first: its
scrapes fail within 15 seconds, probes within a minute, and a heartbeat goes
missing with the scrape that lost it, and all three rules wait 5 minutes.
`MachineDown` also keeps firing for 5 minutes after the machine answers again.
services come up after the node exporter does, and their alerts, still firing,
would otherwise go out as the machine returns.

## receivers

`alerting.receivers` adds webhooks beside `alerting.webhook`.

a webhook's URL is often its only password, so it comes from a file and stays
out of the nix store. alertmanager opens the file each time it posts. on nixos
what it opens is systemd's copy, made when `alertmanager.service` starts, so a
new URL takes a restart of it. while the file is missing, alertmanager logs an
error for that receiver alone and the others get theirs.
