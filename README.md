# fake_winch

A fake winch. Also a fake tracker, a fake flying rig, and a fake anything else
that speaks [PosiStageNet](https://posistage.net/). It sends and receives PSN
so you can test your show integration without pointing a real motor at anything
you care about.

Real winches are expensive and lift heavy things over people's heads. This one
is free and lifts nothing. Use it to develop against.

## What it does

fake_winch is a desktop app (Tauri 2, Rust + React) with two halves:

**Server** — pretends to be a PSN tracking system:

- Multicasts `PSN_DATA` at 60 Hz and `PSN_INFO` at 1 Hz on
  `236.10.10.10:56565` (configurable)
- Any number of trackers, each with position, orientation, and validity
- Motion patterns so your trackers actually move: sine bounce, circle,
  lissajous, organic wander, waypoint patrol, pendulum swing, or manual
  control
- Orientation modes: fixed, spin, or face-along-path
- Dropout simulation — make a tracker go quiet on a schedule, the way real
  hardware does at the worst possible moment

**Client** — pretends to be your media server:

- Listens to any PSN source on the network and shows what it hears
- Live tracker table plus a 3D plot of everything moving around
- Packet inspector for staring at raw chunks when something is wrong and
  nobody will admit whose fault it is

## What it will never do

DMX output and OSC output. Never. It's a PSN tool. If you need those, you
need a different tool, and that's okay.

## Requirements

- [Rust](https://rustup.rs/) (stable)
- [Node.js](https://nodejs.org/) 22+
- Platform dependencies for Tauri 2 — on Linux that's the webkit2gtk stack,
  see the [Tauri prerequisites](https://tauri.app/start/prerequisites/)

## Run it

```bash
npm install
npm run tauri dev
```

## Build it

```bash
npm run tauri build
```

Installers land in `src-tauri/target/release/bundle/`.

## Test it

```bash
npm test              # Rust unit tests (protocol encode/decode, motion math)
npm run typecheck     # TypeScript, no emit
```

## License

MIT. See [LICENSE](LICENSE).

The bundled Roboto Mono typeface is licensed under the SIL Open Font License —
see `src/assets/fonts/OFL.txt`.
