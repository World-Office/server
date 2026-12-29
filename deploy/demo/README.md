# World-Office + OpenCloud demo sandbox

A single-host demo of the full WOPI editing flow:

```
Browser ──► OpenCloud (9200, file storage + WOPI host)
               │
               ▼
        collaboration (WOPI proxy inside the OpenCloud image)
               │
               ▼
        World-Office docserver (8082, Rust WOPI client + editor UI)
               │  same origin: /sessions + /ws/{id} via the nginx edge (gw)
               ▼
        coauthoring (8004, sessions + WebSocket fan-out — collaborative editing)
```

Documents you create/upload in OpenCloud open in the **World-Office**
editors (word/sheet/slide/diagram/pdf) through the WOPI protocol — edits save
straight back into OpenCloud storage.

This sandbox is not the public demo: the rebuilt side-by-side comparison rig
(OnlyOffice reference vs our ribbon-leptos/word-dom editors, with the census
numbers panel and its does-NOT-prove list) lives in the separate
[wo-website repo](https://github.com/tobias-weiss-ai-xr/wo-website) and is
served at [`world-office.graphwiz.ai/demo/`](https://world-office.graphwiz.ai/demo/).
Both READMEs tell the same truth, including the named gaps and the stale
OO golden (`oo.json`, capturedAt 2026-11-27, de-DE, 827 px).

## Prerequisites

- Docker (this repo's own images + the OpenCloud image)
- Built + pushed World-Office images:
  `scripts/build-images.sh --push` (pushes to `registry.openedusuite.org/world-office/*`)
- A reachable address for `HOST_IP` (default `192.168.42.7`)

## Quick start

```bash
cp deploy/demo/.env.example .env   # optional overrides
docker compose -f deploy/demo/docker-compose.yml up -d
docker compose -f deploy/demo/docker-compose.yml ps
deploy/demo/smoke.sh               # optional: probe every route through the edge
```

Then open (TLS with the self-signed cert from `deploy/demo/setup-certs.sh`):

| Service | URL |
|---|---|
| OpenCloud | `https://<HOST_IP>:9200` |
| World-Office word editor (standalone) | `https://<HOST_IP>:8082/word/` |

## Demo accounts

OpenCloud comes with demo users enabled
(`IDM_CREATE_DEMO_USERS=true`):

| User | Password |
|---|---|
| `admin` | sandbox-only, see `IDM_ADMIN_PASSWORD` in the compose |
| `einstein` | `relativity` |
| `marie` | `radioactivity` |
| `richard` | `superfluidity` |
| `charlotte` | `radioactivity` |
| `edith` | `winfinity` |

(Exact demo-user set varies with the OpenCloud version — check the image's
release notes if a user is missing.)

## How the WOPI flow is wired

1. You open a `.docx` in OpenCloud's web UI.
2. OpenCloud's **collaboration** service (advertised via
   `COLLABORATION_APP_ADDR` / `FRONTEND_APP_HANDLER_SECURE_VIEW_APP_ADDR`)
   requests a WOPI session from the docserver (`COLLABORATION_WOPI_SRC`).
3. The docserver renders the editor UI in an iframe; content is read/written
   via WOPI `GetFile`/`PutFile` through the collaboration proxy
   (`WOPI_HOST_URL=http://collaboration:9300`).

## Collaborative editing

Two people opening the **same document** through OpenCloud edit it together in
near-real-time: text changes, remote cursors and presence flow between the
editors through the `coauthoring` service (WebSocket). Saving is unchanged —
each editor still writes back through the WOPI `PutFile` path above.

**Best-effort and solo-degrading by design.** Co-editing rides on top of the
single-user flow and never blocks it: if the service is down, the edge route is
missing or the socket drops, the editor simply keeps working solo (no reconnect
loop, no error dialog). The session state lives inside the `coauthoring`
container (memory + a local SQLite file) — it is not durable storage and not a
conflict-resolution layer; OpenCloud storage remains the source of truth.

### How to see it

1. Bring the stack up (`docker compose -f deploy/demo/docker-compose.yml up -d`).
   `deploy/demo/smoke.sh` checks that every route below answers through the edge.
2. Log into OpenCloud (`https://<HOST_IP>:9200`) as one demo user and open a
   `.docx` in the word editor.
3. Open the **same file** from a second session — another browser profile, an
   incognito window logged in as a second demo user (e.g. `marie`), or a second
   machine. The editor iframe runs on the same origin (`:8082`) for both.
4. Type in one window: the text and a remote cursor show up in the other.
   Closing a window removes its cursor; a late joiner catches up on open.

### What carries it — the two nginx routes

The editor derives every URL from the page origin (`https://<HOST_IP>:8082`),
so the `gw` edge routes both paths **straight to the `coauthoring` container**
(`registry.openedusuite.org/world-office/coauthoring-service`, port 8004, no
host port of its own). OpenCloud's gateway cannot carry this traffic: its
`/sessions` route demands a token the browser client never sends, and its proxy
strips the WebSocket `Upgrade` header.

| Route on `:8082` | Backend | Purpose |
|---|---|---|
| `/sessions` | `coauthoring:8004` | plain HTTP — create / list / join a session, late-join catch-up |
| `/ws/{session_id}` | `coauthoring:8004` | the WebSocket (`wss://`): HTTP/1.1 + `Upgrade`/`Connection` forwarded, 24 h read timeout (neither side sends heartbeats) |

`/coauthoring/health` (same backend, exact-match location) exists for
`deploy/demo/smoke.sh`; the docserver's own `/health` is untouched.

## Fixes baked in (from production, `deploy/reference/legion-docker-compose.yml`)

- **Dataprovider binding** — `STORAGE_USERS_HTTP_ADDR=0.0.0.0:9158` +
  `STORAGE_USERS_DATA_SERVER_URL=http://opencloud:9158/data`. Without it the
  collaboration container dials loopback inside the OpenCloud container and
  WOPI `GetFile`/`PutFile` 500 (ocis-e2e `editor-save`/`editor-load`).
- **Internal OC_URL for collaboration** — the public URL hairpins and 403s on
  TUS uploads.
- **Shared JWT secret** — `OC_JWT_SECRET` must equal `COLLABORATION_WOPI_SECRET`
  and the docserver `JWT_SECRET` (REVA token minting).
- **Config-init guard** — `command: [ -f /etc/opencloud/opencloud.yaml ] || opencloud init ...`
  never re-regenerates service-user passwords over persistent → LDAP mismatch.

## Tearing down

```bash
docker compose -f deploy/demo/docker-compose.yml down       # keep data
docker compose -f deploy/demo/docker-compose.yml down -v    # wipe sandbox data
```

Sandbox volumes `opencloud-config` + `opencloud-data` hold all state; delete
them to reset the demo completely.
