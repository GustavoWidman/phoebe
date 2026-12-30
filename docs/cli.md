# the commands

`phoebe status`, `alerts`, `digest`, `logs` and `units` read the fleet from a
terminal, on any machine of it. they're built for coding agents, so an answer is
plain text on few lines, says what it leaves out, and ends with the command that
reads on. people can use them too.

```bash
# what is wrong now, then every machine and how many services are fine
phoebe status

# all of one machine, or of one service
phoebe status lab
phoebe status lavalink

# what fires and what resolved in the last 24 h, then how one of them went
phoebe alerts
phoebe alerts --since 7d
phoebe alerts 0dc6658a43bd5ed1

# what a stretch of log says, by pattern
phoebe digest lab --since 6h -l warn

# the lines themselves
phoebe logs lab/sshd -n 50
phoebe logs oracle-1 --around 14:57
phoebe logs -g '"timed out" -probe' -f --for 10m

# which units write, and how many of their lines are errors
phoebe units lab
```

they need no session and no sign-in. a command asks a node's stores itself, over
the tailnet, so whoever reaches [their ports](stores.md#ports) can use it. it
works while the app is down, and it never writes.

## which node answers

every node holds the whole fleet, so any of them will do. a command reads the
nodes from the registry in `/etc/phoebe/fleet.json` (`--fleet` names another
file) and asks all of them at once whether the stores it needs answer. if this
machine is a node and its stores answer, it reads those. otherwise it reads the
first in the registry's order that does. `--node` picks one, and then no other
is tried. the first line of every answer says which one it was.

## what to ask about

`status`, `digest`, `logs` and `units` take one name, or none for the whole
fleet:

| name | is |
| --- | --- |
| `lab` | a machine |
| `lavalink` | a service of the registry, on every machine it runs on |
| `lab/lavalink` | that service on that machine |
| `sshd`, `lab/sshd.service` | a unit, with or without `.service` |
| `altar//var/log/wifi.log` | a log file, which is a path after the machine |

`status` only knows machines and services. for the others, a unit with no lines in the time asked
about, and none in the last 24 hours either, is refused with the names closest to
it, so a typo never reads as silence. a service the registry gives probes but no
`unit` is refused as well, since nothing says which log is its own.

## times and searches

`--since`, `--until` and `--around` take a length back from now (`90s`, `15m`,
`2h13m`, `3d`, `1w`), a time (`14:30`, the last time it was that), a day
(`2026-12-29`), or both (`"2026-12-29 14:30"`, `2026-12-29T14:30:05-03:00`).
times without a zone are in this machine's, and so are the ones printed.

`-g` searches as the app does: words, `"a phrase"` and `/a regular expression/`,
all of which a line has to hold, in any case. a `-` before one leaves out the
lines that hold it. `-l warn` keeps warnings and errors.

## the digest

a digest reads every line of a stretch, the last hour unless told otherwise. it
puts lines that carry on another, such as a stack trace, back with it, and then
counts the records that differ in nothing but their values as one pattern:

```text
$ phoebe digest oracle-1/lavalink --since 14:50 --until 15:10
oracle-1/lavalink from 2026-11-25 14:50:00 to 15:10:00 (-03:00): 35 lines, seen from lab
10 records, 5 E 1 W 4 I 0 D, in 3 patterns
count  before     first     last      pattern
    5     new  E  14:57:03  14:58:25  java.lang.OutOfMemoryError: Java heap space
    1     new  W  14:56:12  14:56:12  Java heap 1.96 GiB of 2.00 GiB in use, GC overhead 41%
    4       2  I  14:50:34  14:53:28  player update: <*> players, 0 frames lost
```

what varies is a word with a digit in it, a hash, what is in quotes, and what comes
after an `=`. up to three short values are spelled out, as in `connIndex={0|1|2}`, and
more are a `<*>`. `before` is how often the pattern came in the stretch of the
same length just before, and `new` is never. the most severe come first, among
those the new ones, then the most frequent. `-n` says how many to show, 30 unless
given.

it reads 50,000 lines of each of the two stretches at the most, for 20 seconds at
the most, from the end back. when that wasn't all, it says how far it got and
prints the command for the rest. it calls nothing new then, as a pattern it
didn't find may be in what it didn't read.

## json

`--json` prints the whole answer on one line, with its times in epoch
milliseconds. the text is written from the same answer, so it says nothing that
the json doesn't. with `logs -f` it's one line of log per line.

the exit code is 0 when a command got its answer, however bad the news. it's 1
when no node could give one or there is no such name, and 2 when the command
itself can't be read. warnings go to stderr.

## the skill

the package carries a skill that teaches a coding agent when and how to use all
this, in `share/phoebe/skills/phoebe`. link it where your agent looks for skills,
with home-manager for example:

```nix
{ osConfig, ... }:
{
  home.file.".claude/skills/phoebe".source =
    "${osConfig.services.phoebe.package}/share/phoebe/skills/phoebe";
}
```

## one verdict

`phoebe status` and the app call the same things wrong, in the same words.
`src/cli/verdict.rs` decides it for one and `web/src/lib/derive/status.ts` for the
other, and `contract/problems.json` holds what both have to say of a list of
made-up fleets. a test on each side fails when they part. after changing the rust
side, `PHOEBE_BLESS=1 cargo test cli::` rewrites the file.
