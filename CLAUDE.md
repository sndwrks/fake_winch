# fake_winch

A PosiStageNet (PSN) client and server test tool. Desktop app built with Tauri 2 (Rust backend) + React 19 + Vite + TypeScript.

## Commands

```bash
npm run tauri dev     # run the app in dev mode
npm run tauri build   # production build + installers
npm run typecheck     # tsc --noEmit
npm test              # cargo test in src-tauri
```

## Architecture

**Rust backend (`src-tauri/src/`)**
- `psn/` — PSN wire protocol: `encode.rs`, `decode.rs`, constants in `mod.rs` (multicast `236.10.10.10:56565`, little-endian, 1500-byte max packet)
- `server_engine.rs` — multicasts `PSN_DATA` @ 60 Hz, `PSN_INFO` @ 1 Hz
- `client_engine.rs` — listens to PSN sources on the network
- `motion.rs` — motion pattern math (sine, circle, lissajous, wander, waypoint, pendulum, linear)
- `models.rs` — `TrackerConfig`, `MotionPattern`, `OriMode`, `Dropout`; serde camelCase-tagged enums shared with the frontend
- `commands/` — Tauri commands (client, server, settings, window)

**React frontend (`src/`)**
- `components/` — `ServerView`, `ClientView`, `TrackerTable`, `TrackerEditor`, `PositionPlot` (three.js 3D plot), `PacketInspector`, `InspectorWindow`
- `hooks/` — `useServer`, `useClient`, `useSettings`, `usePoll`
- `lib/liveStore.ts` — store for high-rate tracker data (see performance rule below)
- `ui/` — vendored design-system kit (CSS modules + design tokens + unified `radix-ui` package). Extend this kit; don't add component libraries. All theming flows from `ui/styles/tokens.css`.

## Hard constraints

- **DMX output and OSC output are permanently out of scope. Never add them.**
- License is MIT; bundled Roboto Mono is OFL.
- The lime accent family and app-wide Roboto Mono are deliberate design choices — don't "normalize" them.

## Performance rule (important)

High-rate data (30–60 Hz tracker positions) must flow through `src/lib/liveStore.ts` and imperative subscriptions — **never through React state into widgets**. Re-rendering Radix components (e.g. sliders) at frame rate leaks WebKit Malloc in WKWebView and will balloon memory into the gigabytes.

## Testing

- Rust unit tests live in `#[cfg(test)]` modules: `psn/decode.rs`, `psn/mod.rs`, `motion.rs`. Run with `cargo test` in `src-tauri/`.
- Frontend has no test runner; `npm run typecheck` is the TS verification.
