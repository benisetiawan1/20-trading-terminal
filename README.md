<p align="center">
  <a href="https://terminal.20centra.com/">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="web/public/logo-full-dark.svg">
      <img src="web/public/logo-full.svg" width="220" alt="20c Terminal">
    </picture>
  </a>
</p>

<p align="center">
  <b>A high-performance, open-source trading terminal in the browser.</b><br>
  Charts, market profile, footprints, an order book heatmap, a DOM, a screener, alerts, your own indicators, backtests and an order ticket, drawn by a Rust engine in WebAssembly, live from twenty-six exchanges.
</p>

<p align="center">
  <img alt="Rust and WebAssembly" src="https://img.shields.io/badge/Rust-WebAssembly-b7410e?style=flat-square&logo=rust">
  <img alt="WebGL2" src="https://img.shields.io/badge/WebGL2-OffscreenCanvas-990000?style=flat-square&logo=webgl&logoColor=white">
  <img alt="SolidJS" src="https://img.shields.io/badge/UI-SolidJS-2c4f7c?style=flat-square&logo=solid&logoColor=white">
  <img alt="PostgreSQL 18" src="https://img.shields.io/badge/PostgreSQL-18-336791?style=flat-square&logo=postgresql&logoColor=white">
  <img alt="License: AGPL-3.0" src="https://img.shields.io/badge/license-AGPL--3.0-3a3a3a?style=flat-square">
</p>

<p align="center">
  <a href="https://terminal.20centra.com/"><img alt="Open 20c Terminal" src="https://img.shields.io/badge/Open%20Terminal-terminal.20centra.com-aafd35?style=for-the-badge&labelColor=070907" height="36"></a>
</p>

---

## What it is

20c Terminal is a self-hostable trading terminal that runs entirely in the browser: a Rust chart engine compiled to WebAssembly draws on WebGL2, the exchanges' WebSockets stream straight to the tab, and a small Rust server (Axum + PostgreSQL 18) keeps metadata — layouts, drawings, alerts, journals, accounts. Candles never enter the database; history lives in columnar partition files served as `/data`.

## Highlights

- **Charts:** candles, Heikin-Ashi, Renko, line and area across 26 exchanges, with market profile, volume profile, footprints and an order book heatmap.
- **Drawings and layouts:** a full drawing toolset, saved layouts per account, kept in step across devices.
- **Alerts:** price and indicator alerts evaluated on the server 24/7, delivered as browser push notifications; rule and Frost Script alerts on one market or a watchlist.
- **Frost Script:** a scripting language for indicators and strategies — its own sandboxed WebAssembly module, with alerts, strategies and a strategy tester.
- **Screener:** three-drive pattern scans across 200 coins.
- **Journal and training:** a trade journal kept with the account, and a paper-trading trainer on Binance prices.
- **Order system:** an order ticket with Bitget and Gate, keys encrypted in the browser and never kept on the server.
- **Self-hosting:** one Docker image, `deploy/compose.yml` beside PostgreSQL, nginx serving the static web app.

## Stack

| Part | What it is |
|---|---|
| `crates/core` | candles, timeframes, indicators and studies |
| `crates/codec` | the partition format ([docs/format.md](docs/format.md)) |
| `crates/venues` | the exchanges |
| `crates/store` | the data directory and PostgreSQL metadata |
| `crates/ingest` | archive and REST sync |
| `crates/render` | the chart as a pure model |
| `crates/wasm` | the browser engine |
| `crates/frost-script` | Frost Script |
| `bins/server` | API, `/data` and the web app |
| `bins/backfill` | download history |
| `bins/recorder` | keep tracked markets current |
| `web/` | the SolidJS app (Vite, Deno) |
| `migrations/` | PostgreSQL schema |
| `deploy/` | compose, systemd and nginx |

More in [docs/architecture.md](docs/architecture.md).

## Run it

Needs Rust 1.95 with `wasm32-unknown-unknown`, `wasm-bindgen-cli` 0.2.128, Deno 2 and Docker (`wasm-opt` optional).

```sh
cp .env.example .env          # choose a database password
docker compose up -d          # PostgreSQL 18 on 127.0.0.1:5438
./scripts/build-wasm.sh       # chart engine and Frost Script module
cargo build --release

set -a; . ./.env; set +a
./target/release/centra-backfill binance-perp:BTCUSDT --from 2021-09-01 --track
./target/release/centra-recorder &
./target/release/centra-server

cd web && npm install && npm run dev   # http://127.0.0.1:5173
```

Markets are written `venue:SYMBOL`, for example `binance-perp:BTCUSDT`. One not backfilled still charts, from the exchange's REST API.

Tests: `cargo test`, then in `web/`: `npm run check`, `npm test`, and `npm run size` after `npm run build`.

Keys: `a–z` symbol · `← →` timeframe · `/` or `Ctrl K` commands · `?` help · `Esc` cancel · `Delete` remove a drawing.

## Local mode

Your own terminal, on a desktop, a home server or a VPS. The server keeps one account, yours, and every browser you open it in signs in to that account. The journal, training, saved layouts, favourites, Frost Scripts, alerts and flow then work, and every device shows the same data.

**With Docker:** nothing else to install.

```sh
cp .env.example .env     # set POSTGRES_PASSWORD and CENTRA_LOCAL_PASSWORD (12+ characters)
docker compose -f compose.local.yml up -d --build
```

Open http://127.0.0.1:8080 and enter the password once in each browser. The first build takes a while.

**Without Docker:** the tools from [Run it](#run-it), then:

```sh
cp .env.example .env && docker compose up -d   # PostgreSQL only
./scripts/build-wasm.sh && cargo build --release
(cd web && npm install && npm run build)

set -a; . ./.env; set +a
./target/release/centra-recorder &
CENTRA_LOCAL_MODE=true CENTRA_WEB_DIR=./web/dist ./target/release/centra-server
```

Open http://127.0.0.1:8080. A browser on the same machine signs in automatically, with no password.

**Updating.** Your data lives in PostgreSQL and the data folder, which an update leaves alone. Database changes apply themselves when the server starts, and browsers stay signed in. A backup first costs a minute:

```sh
docker compose -f compose.local.yml exec postgres pg_dump -U centra centra > centra-backup.sql
docker compose -f compose.local.yml up -d --build
```

Without Docker, pull, rebuild all three parts, then restart the server and the recorder. A newer version's database changes are not undone, so if the older server will not start, restore the backup into a fresh database.

**Who gets in.** Local mode has no guests. A request that names a browser without a session is refused, and that covers everything that belongs to someone: drawings, layouts, alerts, the journal, training. What belongs to no one stays open: the page, the `/data` history files, and the shared market data (catalogue, relay, heatmap).

| From | Without `CENTRA_LOCAL_PASSWORD` | With it |
|---|---|---|
| A browser on the server's machine | signs in automatically | enters the password once |
| Another device, through a proxy, or in Docker | refused | enters the password once |

"The server's machine" is checked strictly: the connection must come from loopback, carry no proxy header, and the page must be on `localhost` or `127.0.0.1`. Wrong passwords are limited to 8 per address and 64 in total per 15 minutes. Settings → Account → **Sign out everywhere** ends every browser's session.

**On a VPS or your network:** set the password, and put HTTPS in front (`deploy/nginx` works as it is, or Caddy). On a machine other people can log in to, set the password even for local use.

**Notifications.** Alerts reach the reader as the browser's own notifications (web push), which needs no keys of anyone's. The Telegram bot and Discord integration have been removed.

**Secret keys and wallet keys** for the order system never reach the server. Bitget and Gate requests pass through it with the API key and, for Bitget, its passphrase; it keeps neither. The keys are encrypted in the browser that added them, and the browser only allows that on HTTPS or on `localhost`/`127.0.0.1`.

## Self-hosting

<details>
<summary><b>On a server</b></summary>

<br>

One image holds the binaries and the web app; `deploy/compose.yml` runs it beside PostgreSQL, and the host's nginx serves the app and proxies `/api` and `/data`.

```sh
# On your machine
docker build -t centra:latest .
ssh user@server 'sudo mkdir -p /var/www/centra && sudo chown $USER /var/www/centra'
docker save centra:latest | gzip | ssh user@server 'gunzip | docker load'
scp deploy/compose.yml deploy/nginx/centra.conf deploy/nginx/security-headers.conf deploy/nginx/http.conf user@server:/var/www/centra/
scp deploy/env.example user@server:/var/www/centra/.env

# On the server
cd /var/www/centra
nano .env        # POSTGRES_PASSWORD: openssl rand -hex 24
docker compose up -d

sudo cp centra.conf /etc/nginx/sites-available/centra   # set server_name first
sudo ln -s /etc/nginx/sites-available/centra /etc/nginx/sites-enabled/
sudo cp http.conf /etc/nginx/conf.d/
sudo nginx -t && sudo systemctl reload nginx
sudo certbot --nginx -d terminal.example.com
```

The site is `https://<your-domain>/`; set `CENTRA_SITE_URL` to it so Open Graph tags, `robots.txt`, the sitemap and message links point there.

</details>

<details>
<summary><b>Environment</b></summary>

<br>

See [`deploy/env.example`](deploy/env.example). The frequently set ones:

- **`DATABASE_URL`** — PostgreSQL, `postgres://user:password@host:5432/db`.
- **`CENTRA_LOCAL_MODE`** — one account, yours; browsers on the machine sign in by themselves.
- **`CENTRA_LOCAL_PASSWORD`** — 12+ characters; other devices enter it once.
- **`CENTRA_BIND`** — the listen address (default `0.0.0.0:8080`).
- **`CENTRA_WEB_DIR`** — the built web app to serve (`web/dist`).
- **`CENTRA_DATA_DIR`** — the history partition files (default `data`).
- **`CENTRA_SITE_URL`** — the canonical URL, for Open Graph and generated links.
- **`CENTRA_ADMIN_KEY`** — 32+ characters; the key to the owner's status page, `/online.html`.
- **`CENTRA_CATALOG_URL`** — where the recorder and backfill read exchange names.
- **`CENTRA_FOOTPRINT_HISTORY`** — `market@first-day,...` footprints read from Binance's archive.
- **`RUST_LOG`** — `tracing` verbosity, for example `info` or `centra_server=debug`.

</details>

<details>
<summary><b>Where data lives</b></summary>

<br>

- **Candles:** partition files under `CENTRA_DATA_DIR`, served as `/data` and cached by the browser for a year. Candles never enter PostgreSQL.
- **Everything else:** PostgreSQL — accounts and sessions, layouts and workspaces, drawings, alerts, journal, training, Frost Scripts, watchlists, push subscriptions. Migrations in `migrations/` apply themselves on start.
- **Accounts:** this build signs in through local mode only (one account per server). Sessions are random tokens; the server keeps only their hash, in an httpOnly cookie. No password and no phone number leaves the server.

</details>

## How it's built

- **Engine:** Rust to WebAssembly (about 165 kB gzip) in a Web Worker, WebGL2 on an OffscreenCanvas.
- **History:** columnar partition files, about 16 bytes a minute: five years of BTCUSDT minutes in 42 MB, cached by the browser for a year.
- **Live:** exchange WebSockets straight to the browser; the server relays only when a browser can't reach an exchange.
- **Frost Script:** `crates/frost-script`, its own WebAssembly module; the server checks every saved script with the same crate.
- **Server:** Rust (Axum, Tokio) and PostgreSQL 18 for metadata only.
- **UI:** SolidJS, about 70 kB brotli at start; the rest loads when it is first used.

## License

AGPL-3.0. See [LICENSE](LICENSE).
