# Migrating from ONLYOFFICE DocumentServer / Collabora (CODE) to World-Office self-host

This guide walks an operator through cutting over an existing deployment that
edits documents with **ONLYOFFICE DocumentServer** (or **Collabora Online /
CODE**) into the World-Office self-hosted stack:

* **OpenCloud (oCIS)** — storage and the `collaboration` service, which is the
  **WOPI host** (port `9300`).
* **`wo-docserver`** — the World-Office document server (`codeberg.org/world-office/docserver`).
  It serves the editor UI bundle, proxies WOPI traffic to the collaboration
  service, and exposes the ONLYOFFICE-compatible integration surface
  (`/hosting/discovery`, conversion API, editor embed).
* Deployed either with `docker-compose.prod.yml` or the Helm chart in `helm/`.

The editors are stateless with respect to your files: the **content of truth
lives in the storage backend** (Nextcloud / OpenCloud data volumes), not in the
editor. That is what makes the cutover low-risk — you are swapping the *editing
application*, not moving document storage.

---

## 1. What maps to what

| Current (ONLYOFFICE / Collabora)      | World-Office equivalent                                   |
| ------------------------------------- | --------------------------------------------------------- |
| ONLYOFFICE `documentserver` container | `docserver` (`wo-docserver`) container                    |
| Collabora `CODE` / `coolwsd` container | `docserver` (serves editor UI + WOPI proxy)               |
| WOPI host (Nextcloud `collabora` app, oCIS `collaboration`) | OpenCloud `collaboration` service on `:9300` |
| `discovery.xml` at `/hosting/discovery` | same path on `wo-docserver` — the entrypoint integrations discover apps from |
| Conversion service (`ConvertService.ashx` / `lool/convert-to`) | `POST /api/conversion/convert`, `GET /api/conversion/formats` |
| JWT secret in `local.json` / WOPI shared secret | `JWT_SECRET` shared by `docserver` + `collaboration` |
| Editor iframe (`DocsAPI.DocEditor` / `cool` iframe) | editor at `https://<editor-host>/editor/{docId}` minted from the WOPI action URL |

Reference implementations of the integration surface live in
`integrations/document-server-integration/` — that tree is the
ONLYOFFICE-compatible entrypoint contract (discovery XML, conversion API,
editor embed) in ten languages (Node.js, PHP, Python, Java, Go, C#, Ruby …).
Anything you integrated against ONLYOFFICE's DocumentServer API has a drop-in
equivalent there: the examples only need `http://documentserver` replaced with
your World-Office editor host (e.g.
`web/documentserver-example/nodejs/config/default.json` or
`web/documentserver-example/python/src/configuration/configuration.py`).

---

## 2. Prerequisites

* A host (or Kubernetes cluster) with Docker / Helm, meeting the requirements
  in `DEPLOYMENT.md`.
* TLS certificate for the editor hostname (e.g. `editor.example.com`) and for
  the storage hostname (`cloud.example.com`).
* A strong shared secret (≥ 32 chars) — this is the WOPI shared secret AND the
  docserver JWT secret in this stack.
* Outbound + internal reachability between `docserver` and the WOPI host
  (collaboration `:9300`).
* A maintenance window: the actual cutover is minutes, but budget an hour
  including verification and a rollback rehearsal.

---

## 3. Step 1 — Export / inventory existing documents

You do **not** need to export files out of the editor itself in the common
case, but verify the inventory first:

1. **Files in the DMS (typical Collabora/Nextcloud and OpenCloud setups):**
   documents already live in the storage backend (`data/` volume or
   object storage). Export/inventory via WebDAV:
   `curl -u user:pass https://cloud.example.com/remote.php/webdav/ -X PROPFIND`.
   These need no conversion — only the editor changes.

2. **ONLYOFFICE DocumentServer caches:** DocumentServer keeps conversion
   caches and in-flight edit sessions (`/var/log/onlyoffice`,
   `/app/onlyoffice/DocumentServer/data`). Nothing user-authored lives here —
   force-save open sessions (DocumentServer command service `forcesave`, or
   wait for users to close editors) before cutover so no unsaved deltas are
   lost.

3. **ONLYOFFICE Docs / DocSpace private storage** (if you ran the full
   product): export documents from its storage to OOXML (`docx`, `xlsx`,
   `pptx`) and upload them into OpenCloud via WebDAV or the Graph API before
   cutover. `.docx/.xlsx/.pptx` are native formats for World-Office, same as
   for ONLYOFFICE; `.odt/.ods/.odp` (Collabora-native) are supported through
   the conversion API.

4. **Fonts:** if you relied on custom fonts in either editor, install them on
   the World-Office docserver image / volume so pagination matches the old
   renders.

---

## 4. Step 2 — Deploy the World-Office docserver + WOPI stack

### Docker Compose

Use `docker-compose.prod.yml`. The relevant pair of services is already
wired:

```yaml
collaboration:                      # OpenCloud WOPI host
  environment:
    COLLABORATION_HTTP_ADDR: 0.0.0.0:9300
    COLLABORATION_WOPI_SRC: http://docserver:80      # where the editor iframe lives
    COLLABORATION_APP_ADDR: https://editor.example.com
    COLLABORATION_WOPI_SECRET: <shared-secret>

docserver:                          # World-Office document server
  image: codeberg.org/world-office/docserver:latest
  environment:
    JWT_SECRET: <shared-secret>                      # same secret as above
    WOPI_HOST_URL: http://collaboration:9300         # WOPI host URL — see note
    WOPI_TOKEN_MODE: passthrough
    DOCSERVER_PUBLIC_URL: https://editor.example.com
```

> **Important — WOPI host URL:** `WOPI_HOST_URL` must point at the
> collaboration service **directly** (`http://collaboration:9300`), **not** at
> the OpenCloud proxy (`:9200`). The proxy does not forward `/wopi/*` to the
> collaboration service, and pointing the docserver at it yields 502s on every
> CheckFileInfo/GetFile/PutFile round-trip.

### Helm

Set the equivalent values in `helm/values.yaml`:

```yaml
docserver:
  jwtSecret: "<shared-secret>"
  wopiHostUrl: "http://collaboration:9300"   # or cluster-internal service DNS
  publicUrl: "https://editor.example.com"
  wopiTokenMode: "passthrough"               # OpenCloud/Reva WOPI tokens
  wopiInsecure: false
  authEnabled: false                         # keep OFF — see note below
```

> **Editor auth stays OFF in production.** `authEnabled: false` is the
> supported configuration: WOPI editors authenticate with signed WOPI access
> tokens minted by the collaboration service, not with the `/api/*`
> bearer-token gate — editors do not send those tokens. Do not enable
> `DOCSERVER_AUTH_ENABLED`/`authEnabled` as part of a migration.

Bring it up and smoke-test:

```sh
docker compose -f docker-compose.prod.yml up -d docserver collaboration
curl -fsS http://localhost:80/health                        # docserver health
curl -fsS http://localhost:80/hosting/discovery | head      # WOPI discovery XML
curl -fsS http://localhost:9300/wopi/discovery | head       # WOPI host discovery
```

---

## 5. Step 3 — Point the WOPI host at the new docserver

The WOPI host needs to register World-Office as the editing app, the same way
it registered ONLYOFFICE (`wopi_url`) or Collabora (`collabora` app):

1. In `docker-compose.prod.yml` (or the Helm values / `opencloud.yaml`
   `app_registry`), set for the collaboration service:

   ```yaml
   COLLABORATION_WOPI_SRC: http://docserver:80        # internal editor URL
   COLLABORATION_APP_ADDR: https://editor.example.com # public editor URL
   COLLABORATION_APP_NAME: WorldOffice
   COLLABORATION_WOPI_SECRET: <shared-secret>         # shared with docserver JWT_SECRET
   ```

2. Map the default mime types to the new app in the OpenCloud app registry
   (`docx/xlsx/pptx/odt/...` → `WorldOffice`), replacing the ONLYOFFICE /
   Collabora entries.

3. Restart the collaboration service and confirm it parsed the new discovery:

   ```sh
   docker compose -f docker-compose.prod.yml restart collaboration
   docker compose -f docker-compose.prod.yml logs collaboration | grep -i discovery
   ```

---

## 6. Step 4 — Swap the editor iframe URL

How you do this depends on how the old editors were embedded:

* **Users open files from the OpenCloud/Nextcloud web UI** (the common case):
  nothing to change manually — the UI reads the registered app + `/hosting/discovery`
  action URLs from the WOPI host. After step 3 the "open with" action already
  targets `https://editor.example.com/editor/{docId}`.

* **You embedded ONLYOFFICE via `DocsAPI.DocEditor`** in a custom portal
  (this is what the `integrations/document-server-integration/` examples do):
  replace the DocumentServer address and re-open the editor. The docserver
  answers the same discovery + config contract; in the example configs that is
  the `http://documentserver` value (Node.js: `config/default.json`,
  Python: `configuration.py`, PHP: `ConfigurationManager.php`, …). The frame
  URL is then derived from the `edit`/`view` action in the discovery XML.

* **You embedded Collabora with a hand-built `wopi_src` iframe**: build the
  frame URL the WOPI way instead — take the `urlsrc` attribute for the file's
  extension from `/hosting/discovery` and append
  `?access_token=<token>&access_token_ttl=<ms>` exactly as the WOPI spec and
  the integration examples do.

---

## 7. Step 5 — DNS cutover

1. Lower the TTL of the editor record (e.g. `editor.example.com`) to 60 s a
   day ahead.
2. Repoint the record at the World-Office edge (reverse proxy / Ingress /
   Traefik rule) that fronts `docserver:80`.
   * Traefik users: add a router for
     `Host(editor.example.com) && PathPrefix(/hosting)` → the docserver
     service — `/hosting/*` must reach the docserver, not the storage SPA.
3. Verify the public edge serves the real discovery before telling users:
   `curl -fsS https://editor.example.com/hosting/discovery | head`.
4. Keep `DOCSERVER_PUBLIC_URL` equal to this public URL — it is written into
   the discovery XML so browsers frame the right origin (it must be in the
   storage UI's CSP `frame-src` allowlist).

---

## 8. Step 6 — Verification (open + edit + save a migrated file)

Do this end-to-end per document type you care about (`docx`, `xlsx`, `pptx`,
`odt`):

1. **UI path:** log into OpenCloud, open a migrated file, confirm the
   World-Office editor loads in the iframe (no blank frame / CSP errors in the
   browser console).
2. **Edit:** type a marker string, e.g. `WO-MIGRATION-MARKER-2026`.
3. **Save:** Ctrl+S / ⌘S in the editor, then verify bytes landed in storage:
   ```sh
   curl -u user:pass https://cloud.example.com/remote.php/webdav/migrated.docx \
        --output /tmp/migrated.docx && unzip -p /tmp/migrated.docx word/document.xml \
        | grep -c "WO-MIGRATION-MARKER-2026"
   ```
4. **API path (what the editor actually does under WOPI):**
   `CheckFileInfo` → `GetFile` → `Lock` →
   `POST /wopi/files/{id}/contents` with **`X-WOPI-Override: PUT`** and
   `X-WOPI-Lock: <lock>` → re-read to confirm the marker. The `/contents`
   route with the override header is the save-back form the OpenCloud WOPI
   host accepts; always lock before saving.
5. **Conversion API:** `curl -fsS https://editor.example.com/api/conversion/formats`
   and one `POST /api/conversion/convert` for a legacy file.
6. Watch `docker compose -f docker-compose.prod.yml logs -f docserver collaboration`
   for 4xx/5xx during the soak period.

---

## 9. Rollback

Rollback is a DNS flip plus a registry flip — keep the old stack **stopped,
not destroyed** until the soak period (recommend 1–2 weeks) is over:

1. Repoint the `editor.example.com` DNS record back to the ONLYOFFICE /
   Collabora edge (TTL is 60 s from step 7, so this propagates fast).
2. Re-register the old app in the OpenCloud app registry / collaboration
   config (the ONLYOFFICE `wopi_url` or Collabora `wopi` endpoint) and restart
   the collaboration service.
3. Re-enable the old containers (`docker compose start documentserver` /
   `coolwsd`).
4. Files never moved (storage was the source of truth), so there is nothing to
   migrate back. Any documents created *during* the soak already live in the
   DMS in `docx/xlsx/pptx/odt` form and open fine in the old editors.
5. Only after the soak: `docker compose down` the World-Office editor stack, or
   uninstall the Helm release (`helm uninstall <release>`). Keep the shared
   JWT/WOPI secret recorded for any remaining integration consumers.

---

## 10. Checklist

- [ ] Existing documents inventoried; unsaved ONLYOFFICE sessions force-saved
- [ ] Shared secret generated (≥ 32 chars), set on `docserver.JWT_SECRET` and
      `collaboration.COLLABORATION_WOPI_SECRET`
- [ ] `WOPI_HOST_URL` points at `collaboration:9300` (not the proxy `:9200`)
- [ ] `WOPI_TOKEN_MODE=passthrough`, `authEnabled` **off**
- [ ] App registry / `COLLABORATION_WOPI_SRC` + `COLLABORATION_APP_ADDR` point
      at the new docserver
- [ ] DNS cut over; public `/hosting/discovery` serves the World-Office XML
- [ ] Open + edit + save verified for every target format
- [ ] Conversion API verified for legacy formats
- [ ] Rollback path rehearsed; old stack stopped (not removed) through the soak
