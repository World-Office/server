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
```

Documents you create/upload in OpenCloud open in the **World-Office**
editors (word/sheet/slide/diagram/pdf) through the WOPI protocol — edits save
straight back into OpenCloud storage.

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
```

Then open:

| Service | URL |
|---|---|
| OpenCloud | `http://<HOST_IP>:9200` |
| World-Office word editor (standalone) | `http://<HOST_IP>:8082/word/` |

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
