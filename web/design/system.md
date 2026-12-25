# phoebe design system

phoebe is a time machine for the fleet. One moment is on screen at a time, and every screen
shows the fleet at that moment: now, or any earlier one. Three rules follow from it.

- **One time axis.** The timeline, the charts, the strips of checks and the alerts lie on the
  same columns, so a line dropped through the page is one moment in all of them.
- **Violet means not now.** The accent marks the moment, and colors whatever is read from an
  earlier one. In the present nothing but the playhead, the mark and what the reader chose is
  violet.
- **Nothing moves by itself.** A value changes in place, in tabular figures. Lines that arrive
  wait while the reader reads. What is not known yet keeps its room, so its arrival shifts
  nothing.

`scripts/design-gate.ts` fails the build on any value this file does not list. It reads the
fenced `tokens`, `tokens-dark` and `scale` blocks: edit them here first, then in
`src/lib/ui/tokens.css`.

## Color

```tokens
--bg: #f6f6f3
--bg2: #ededea
--panel: #fbfbf9
--ink: #141413
--ink2: #4b4b47
--mute: #6a6a64
--faint: #b9b9b2
--raise: #ffffff
--rule: rgba(20, 20, 19, 0.1)
--rule2: rgba(20, 20, 19, 0.2)
--press: rgba(20, 20, 19, 0.06)
--acc: oklch(0.54 0.2 295)
--acc-ink: #ffffff
--acc-w: color-mix(in oklab, var(--acc) 11%, transparent)
--ok: oklch(0.6 0.13 155)
--warn: oklch(0.7 0.14 68)
--bad: oklch(0.57 0.2 27)
--warn-ink: oklch(0.52 0.12 60)
--veil: rgba(246, 246, 243, 0.74)
--scrim: rgba(20, 20, 19, 0.28)
```

```tokens-dark
--bg: #0b0b0c
--bg2: #1b1b1d
--panel: #0f0f11
--ink: #ececea
--ink2: #b1b1ab
--mute: #8e8e87
--faint: #434347
--raise: #434347
--rule: rgba(255, 255, 255, 0.085)
--rule2: rgba(255, 255, 255, 0.17)
--press: rgba(255, 255, 255, 0.05)
--acc: oklch(0.74 0.15 295)
--acc-ink: #120a22
--acc-w: color-mix(in oklab, var(--acc) 16%, transparent)
--ok: oklch(0.75 0.14 155)
--warn: oklch(0.8 0.13 75)
--bad: oklch(0.69 0.19 25)
--warn-ink: var(--warn)
--veil: rgba(11, 11, 12, 0.66)
--scrim: rgba(0, 0, 0, 0.55)
```

| token | role |
| --- | --- |
| bg, panel | the page; what is docked on it or framed in it |
| bg2 | the chosen option, chips, fields on the phone |
| raise | the chosen option where the options share a tray, on the phone |
| ink, ink2, mute | text by rank: what matters, what supports it, labels |
| faint | what is off or disabled, and quiet marks; never text one has to read |
| rule, rule2 | hairlines; the stronger one bounds a control and draws a dial's track |
| press | what the pointer or the finger is on |
| acc, acc-ink, acc-w | the accent, text on it, and its wash under what is selected |
| ok, warn, bad | how a thing is |
| warn-ink | warn as text; raw warn is too light to read on paper |
| veil | lies over the part of a chart that comes after the moment on screen |
| scrim | dims the page under a sheet |

Outside the token blocks the app writes color only as `var(--token)`, `transparent`,
`currentColor` or `none`. A component may define a local custom property only from a token.

Color never says anything alone. `Glyph` draws each state with a shape of its own: a dot is up, a
triangle is worth a look, a cross is not working, a crescent is resting, a bar is not known, a
diamond is a note.

The mark is a crescent in `acc`. `scripts/icons.ts` renders every icon file from it.

## Type

```scale
family: var(--f) var(--m)
font-size: 11px 12px 13px 14px 15px 16px 17px 20px 24px 28px
space: 0 1px 2px 4px 6px 8px 10px 12px 16px 20px 24px 28px 32px 48px 72px
radius: 0 2px 4px 8px 12px 16px 999px
rule: 1px 1.5px 2px 6px
```

- `--f` Instrument Sans for words, `--m` Geist Mono for what a machine wrote: numbers, times,
  addresses, log lines. Mono always gets tabular figures. Weights are 400, 500 and 600.
- The desktop reads at 13, with 14 for headings and 24 for the one title of a screen. The phone
  reads at 15, with 17 and 28. A field one types in on the phone is 16, below which iOS zooms
  the page.
- 11 and 12 are for axes, units and mono beside words a size larger. Geist Mono's line is moved
  within its box (`fonts.css`) so that the two stand on one line when centered in a row.
- Labels are plain words in sentence case. There are no upper case labels and no kickers.

## Space, radius, rules

- The desktop has three columns, named in `base.css`: `--gutter` for labels, the axis, and
  `--aside`. A row that has something on the axis uses them through `Track`.
- Radius goes by size: 2 and 4 for marks and lines of a list, 8 for controls on the desktop, 12
  for controls on the phone and for panels, 16 for the top of a sheet, 999 for what is round.
- Rules are 1 for hairlines, 1.5 for a line of data, 2 for the playhead and the focus ring, and 6 for
  the arc of a dial. There are no shadows. A surface over another is bounded by `rule2`.

## Motion

Motion answers the reader and is never in the way. A press gives at once, a sheet rises in 0.36s
and leaves in 0.26s, an arc turns to its new reading in 0.5s, all on `--e`. Dragging the time
moves everything in the same frame, without a transition. `prefers-reduced-motion` turns all of
it off.

## Components

**Timeline** (`time/Timeline`). The window on screen: how busy the fleet was, what happened as
marks colored by gravity, and the playhead. It is dragged, stepped with the arrow keys, and read
under the pointer. On the desktop it stands in the band under the header, between the clock and the
ranges; on the phone it is the top of the dock.

**Clock** (`shell/Clock`). The moment on screen to the second. `ink` now, `acc` with how long ago
in the past.

**Pill** (`shell/Dock`). On the phone, in the past: the moment, what was going on at it, a step
to the event before and after, and the way back to now.

**Track** (`charts/Track`). A row of the axis: a name and its reading, what lies on the axis, and a
word on the right where there is room for one. It holds a lane, a strip of checks or a bar.

**Lane** (`charts/Lane`). One measure over the window as a 1.5 line over a faint area, or two of a
kind, the second one dashed. It names the top of its axis and nothing else; the pointer reads the
rest. Stretches where a check failed are washed in `bad`.

**Checks** (`charts/Checks`). A service's checks in about 48 blocks on round times: low and quiet
where they passed, taller and in color where some did not, a thread where nothing was measured. The
last one fills up as time goes on, and no block changes color because the window moved.

**Dial** (`dials/Dial`). A reading on three quarters of a turn. The thick arc is the reading, the
hairline inside it what it covered over the window, the notch where it becomes worth a look. In
the past the arc is violet, and a tick shows where it stands now.

**Title** (`ui/Title`). What heads a screen: the state as a glyph, the name, and one line on it.

**Choice** (`ui/Choice`). One of a few. On the desktop the chosen one has a box; on the phone all
of them share a tray and the chosen one is raised.

**Switch** (`ui/Switch`). On or off, at once.

**Sheet** (`ui/Sheet`). What comes up over a screen: from the bottom on the phone, where its grip
pulls it down, and as a window near the top on the desktop.

**Finder** (`shell/Finder`). Goes to a screen, a machine, a service or a moment by typing.

**Log line** (`logs/Line`). When, how grave, who wrote it, what it says, how often in a row. One line
on the desktop. On the phone, who wrote it over at most two lines of text. An empty level stays
empty: most lines are not worth a word.

## Words

- A state is said as a person would say it: `Everything is up`, `lab did not answer`,
  `Resting for 8d 23h`.
- What is not known is a dash. What does not apply is left out.
- No label repeats what the thing beside it says, and no screen explains itself.
- What the app knows only of the present says so with `now` while an earlier moment is on screen.
