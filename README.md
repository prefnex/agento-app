# Agento for the desktop

The desktop app of [Agento](https://github.com/prefnex/agento), a personal AI agent you can host
yourself. It has the same screens as the website and is built for one Agento server, yours or any other. Built with
[Tauri](https://tauri.app) and React.

## Run it

You need Node 24, pnpm, and the [Tauri prerequisites](https://tauri.app/start/prerequisites/).

```sh
pnpm install
cp .env.example .env   # then set VITE_SERVER_URL
pnpm tauri dev     # the app
pnpm dev           # the screens only, in a browser at http://localhost:1420
pnpm tauri build   # the installers of this system
```

`VITE_SERVER_URL` is the server the app talks to, fixed when it starts or is built. To build for another
server than the one you develop on, put that one in `.env.production`: `pnpm tauri build` reads it over
`.env`. While developing, Vite passes the API calls on to that server, because a published server accepts
only the built app.

## Check it

```sh
pnpm typecheck
pnpm check
pnpm test
cargo test --manifest-path src-tauri/Cargo.toml
```

## How it works

| Folder | What it does |
| --- | --- |
| `src/site/` | The website's screens, texts and API contract, copied from the core. Never edit it here. |
| `src/gateway/` | Answers each screen's visits from the API, in place of the website's server. |
| `src/live/` | The one live connection, what a screen reads again when something changes, pages that open at once, and the system's notifications (sent by `src-tauri/src/notifications.rs`). |
| `src/window/` | The window's own bar and right-click menu. |
| `src/tray/` | The panel of the icon beside the clock, and the window's side of it. Its Rust side is `src-tauri/src/tray.rs`. |
| `src/screens/` | The outline shown while a page is read for the first time. |
| `src/platform/` | Sign-in through the browser, downloads, the theme and the password store. |
| `src/overrides/` | Stands in for the modules of the site that need a browser session, or that find its pages. |
| `src/connect/` | The server's address, and the screen for a server that doesn't answer or is too old. |
| `src-tauri/` | The native shell. The sign-in token lives in the system's password store. |

### Taking the website's changes

```sh
pnpm run sync --core ../core
pnpm run types
pnpm test
```

`src/site/VERSION.json` names the commit the copy was made from. A test fails when the website gains
a page or an action the app does not handle yet: add it to `src/gateway/pages.ts` or
`src/gateway/actions.ts`.
