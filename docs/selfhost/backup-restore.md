# Backup & Restore Runbook — self-hosted stack (legion)

**Scope:** the production self-hosted stack on the legion host (`192.168.42.42`,
VPN-reachable), published through the VPS traefik at `cloud.graphwiz.ai` /
`editor.cloud.graphwiz.ai`. Docs only — this file describes *how to back up,
restore and verify* that stack.

Related reading (link, not duplicate):

- [`plan/operations-runbook.md`](../../plan/operations-runbook.md) — the WO
  services stack (api-gateway/identity/storage/coauthoring/...), monitoring,
  incident response. The services stack shares the same docker host; its
  Postgres is covered in [Backup targets](#backup-targets) below.
- [`helm/`](../../helm/) — Helm chart packaging the same docserver for
  Kubernetes deployments (`helm lint helm/` clean, chart v2).

## Stack inventory (what exists on legion)

| Component | Image | Endpoint | State |
|---|---|---|---|
| OpenCloud (WOPI host, storage, IDM) | `quay.io/opencloudeu/opencloud-rolling:9.2.0` | `192.168.42.42:9200` → `https://cloud.graphwiz.ai` | **named volumes** `opencloud-compose_opencloud-data` (~335 MB), `opencloud-compose_opencloud-config` |
| Collaboration (WOPI bridge) | same 9.2.0 image | `collaboration:9300` (internal) | ephemeral (`/tmp/opencloud`), shares `opencloud-config` |
| wo-docserver (editors + WOPI app) | `worldoffice/documentserver:latest` | `192.168.42.42:8082` → `https://editor.cloud.graphwiz.ai` | **stateless** — bind mounts only (`editor-ui`, dictionaries) |
| litellm proxy | `litellm-opencode:latest` | `0.0.0.0:4000` | config + env bind mounts; own pg/redis |
| WO services stack (dev/prod compose) | per `docker-compose.prod.yml` | `:8000-8005, 8089` | named volume `server_postgres_data` |
| traefik (TLS/routing) | on the VPS `178.254.2.90` | `:80/:443` | `/opt/git/docker-traefik/dynamic/routers.yml` (**not in git** — file backups are the only history) |

Compose project: `/home/weiss/opencloud-compose/docker-compose.yml`
(project `opencloud-compose`, network `opencloud-net`). The docserver
container bind-mounts:

- `/home/weiss/editor-ui-latest/{word,sheet,slide,diagram,pdf}` → `/app/editor-ui/...` (`:ro`)
  — `editor-ui-latest` is a **symlink** to `/home/weiss/editor-ui-<sha>`; the
  deployed sha is what `/word/build-info.json` reports.
- `/home/weiss/git/World-Office/server/assets/dictionaries` → `/app/assets/dictionaries` (`:ro`)
  (hunspell; without it the editor logs `Missing 'aff' in dictionary`).

## Backup targets

Back these up, in priority order:

| # | What | Path / volume | Why |
|---|---|---|---|
| 1 | **All user documents + LDAP/IDM DB** | docker volume `opencloud-compose_opencloud-data` (`/var/lib/opencloud` inside the container) | THE crown jewels: every saved docx/odt, users, shares. Unrecoverable otherwise. |
| 2 | **OpenCloud config** (generated secrets) | docker volume `opencloud-compose_opencloud-config` (`/etc/opencloud`, esp. `opencloud.yaml`) | `opencloud init` wrote **random service-user passwords** here. Restoring data without this config → LDAP bind failures (see the comment block in `docker-compose.yml`). Always restore #1+#2 as a pair. |
| 3 | Compose + sidecar config | `/home/weiss/opencloud-compose/` (`docker-compose.yml`, `config/opencloud/{csp.yaml,banned-password-list.txt,apps/}`, `nginx-lang/nginx.conf`, the `.bak-*` history) | Reconstructs the whole project (ports, env, secrets like `OC_JWT_SECRET`/`JWT_SECRET`). |
| 4 | Editor UI bundle provenance | `/home/weiss/editor-ui-latest` symlink **target name** + the sha from `/word/build-info.json` | The bundle itself is rebuildable from the repo (`tests/parity/make-editor-ui.sh <sha>`); record *which* sha was live. |
| 5 | litellm config + provider keys | `/home/weiss/git/litellm/{config.yaml,docker-compose.yaml,.env}` | `config.yaml` = model list; `.env` = `ZAI_API_KEY` etc. `.env` is secret material — store encrypted. |
| 6 | WO services DB (if used) | postgres container `world-office-postgres`, volume `server_postgres_data`, db `world_office` | Identity/storage/session state for the services stack. Dump with `pg_dump`. |
| 7 | Helm release values (k8s deployments) | `helm get values world-office -n world-office -a` | Recreates the release; the chart itself lives in `helm/` (in git). |
| 8 | VPS traefik routing | `178.254.2.90:/opt/git/docker-traefik/dynamic/routers.yml` | Routes the three `*.graphwiz.ai` hosts to legion. No git repo there — keep dated `.bak` copies. |

**Do NOT back up (ephemeral / rebuildable):** the collaboration container's
`/tmp/opencloud` (in-memory CS3 scratch), the docserver's container-local
`./data` (`DOCSERVER_DATA_DIR` unset in compose — documents live in
OpenCloud, not the docserver), docker image layers, `litellm-logs`.

### How to back up

Consistency rule: OpenCloud's decomposedfs is a plain directory tree — a live
copy can tear across files. The volumes are small (~335 MB), so prefer a
**maintenance-window stop → snapshot → start** for backup #1/#2. For daily
safety, a live `docker cp`/`tar` of #1 is far better than nothing, but treat
it as crash-consistent.

```sh
# 0. Where backups go (change to a second disk / remote host in practice!)
BK=/home/weiss/backups/$(date +%F); mkdir -p "$BK"

# 1. Config files, compose project, sidecars (cheap, always safe)
tar czf "$BK/opencloud-compose-etc.tar.gz" -C /home/weiss opencloud-compose
cp -a /home/weiss/git/litellm/{config.yaml,docker-compose.yaml,.env} "$BK/"
docker exec world-office-postgres pg_dump -U worldoffice -d world_office \
  > "$BK/world_office.sql"        # services-stack DB (schema+data)

# 2. Consistent snapshot of the OpenCloud volumes (stop the writers first)
cd /home/weiss/opencloud-compose
docker compose stop opencloud collaboration docserver
docker run --rm -v opencloud-compose_opencloud-data:/src:ro  -v "$BK":/dst \
  alpine tar czf /dst/opencloud-data.tar.gz    -C /src .
docker run --rm -v opencloud-compose_opencloud-config:/src:ro -v "$BK":/dst \
  alpine tar czf /dst/opencloud-config.tar.gz  -C /src .
docker compose start opencloud collaboration docserver

# 3. Record editor bundle provenance (instead of backing up the wasm payload)
curl -s http://192.168.42.42:8082/word/build-info.json | tee "$BK/build-info.json"
readlink /home/weiss/editor-ui-latest | tee "$BK/editor-ui-symlink-target.txt"

# 4. Helm release values (for k8s variants of the docserver deployment)
helm get values world-office -n world-office -a > "$BK/helm-world-office-values.yaml"

# 5. Ship it off-host (restic to a remote repo — recommended)
restic -r /mnt/backuprepo --password-file ~/.restic-pw backup "$BK"
#   or: rsync -a "$BK" backup@nas:/tank/backups/legion/
```

`docker run … alpine tar` (or `docker cp opencloud-compose-opencloud-1:/var/lib/opencloud -`)
is preferred over reading `/var/lib/docker/volumes/...` directly: it works
without root on the host and respects the volume abstraction.

## Restore

### Fresh/composed stack (docker compose on legion)

```sh
# 1. Host prereqs: docker + compose plugin; WireGuard up (192.168.42.42).
# 2. Restore the compose project + sidecar config:
tar xzf <backup>/opencloud-compose-etc.tar.gz -C /home/weiss
#    -> /home/weiss/opencloud-compose/{docker-compose.yml,config/,nginx-lang/}

# 3. Recreate volumes and untar the snapshots INTO them (order matters:
#    volumes must exist before compose starts the containers).
docker volume create opencloud-compose_opencloud-data
docker volume create opencloud-compose_opencloud-config
docker run --rm -v opencloud-compose_opencloud-data:/dst  -v "$PWD":/src:ro \
  alpine sh -c 'tar xzf /src/opencloud-data.tar.gz   -C /dst'
docker run --rm -v opencloud-compose_opencloud-config:/dst -v "$PWD":/src:ro \
  alpine sh -c 'tar xzf /src/opencloud-config.tar.gz -C /dst'

# 4. Editor bundle: rebuild from the recorded sha, restore the symlink
cd /home/weiss/git/World-Office
bash tests/parity/make-editor-ui.sh "$(jq -r .sha <backup>/build-info.json)"
ln -sfn /home/weiss/editor-ui-<sha> /home/weiss/editor-ui-latest

# 5. Boot the stack. Do NOT run `opencloud init` — opencloud.yaml came back
#    with the volume; re-init would mint new service-user passwords that
#    mismatch the restored LDAP (see the entrypoint comment in docker-compose.yml).
cd /home/weiss/opencloud-compose && docker compose up -d

# 6. Services-stack DB, if restored via dump:
docker exec -i world-office-postgres psql -U worldoffice -d world_office \
  < <backup>/world_office.sql
#    (if you restored server_postgres_data as a volume tarball instead, skip this)

# 7. litellm: config + .env restored in step 2's copy target; bring it up in
#    its own project dir:  cd /home/weiss/git/litellm && docker compose up -d
```

### Kubernetes / Helm variant

```sh
helm install world-office ./helm -n world-office --create-namespace \
  -f <backup>/helm-world-office-values.yaml
```

Restore the chart's PVC content from the same volume tarballs
(`kubectl exec`/a helper pod with the backup mounted, untar into
`/app/data` for the docserver PVC and into the OpenCloud data PVC).

### Partial restores

- **Only a lost document:** it lives in `opencloud-data`; either restore the
  whole volume pair to a scratch project and copy the file out, or (preferred)
  rely on OpenCloud's own trash bin / version history first.
- **Only the docserver** (editors 404/500, WOPI discovery broken): nothing to
  restore from backup — rebuild the image from
  `core/crates/wo-docserver/Dockerfile`, restage the editor bundle, `docker
  compose up -d docserver`.
- **traefik routing lost** (VPS): redeploy the newest
  `routers.yml.bak.*` into `/opt/git/docker-traefik/dynamic/` — the file
  watcher hot-reloads; verify with `curl -sk --resolve` on the VPS.

## Verify a restore

Boot the stack (compose step 5 above), then check, in order:

```sh
# 1. Containers healthy
cd /home/weiss/opencloud-compose && docker compose ps
docker compose logs --since=2m opencloud collaboration docserver | grep -iE 'error|fatal' || echo clean

# 2. Docserver alive + correct editor bundle
curl -s http://192.168.42.42:8082/health                       # -> ok
curl -s http://192.168.42.42:8082/word/build-info.json         # -> {"sha":"<expected>","builtAt":"…"}
#    sha must equal the pre-incident build-info you archived

# 3. WOPI plumbing
curl -s http://192.168.42.42:8082/hosting/discovery | head -20 # WOPI discovery XML, word/sheet/... actions
curl -s http://192.168.42.42:8082/app/list                     # app providers registered (mime-type table)

# 4. OpenCloud alive + auth
curl -s http://192.168.42.42:9200/.well-known/openid-configuration | head -c 120
curl -s -o /dev/null -w '%{http_code}\n' https://cloud.graphwiz.ai/   # 200 (through the VPS)
```

Then the end-to-end **WOPI document round-trip** (proves data volume + config
volume + docserver + collaboration all agree):

1. Log into `https://cloud.graphwiz.ai` (admin / `IDM_ADMIN_PASSWORD`), upload
   a small `.docx`, open it — the World Office editor must load with content.
2. Edit a word, save, close, re-open — the edit must persist (save-back goes
   `POST /wopi/files/{id}/contents` with `X-WOPI-Override: PUT` through the
   collaboration service into the restored volume).
3. Re-download the file from OpenCloud and confirm the edited marker is in
   the bytes.
4. A different user account still logs in (proves the LDAP entries and the
   restored `opencloud.yaml` service-user passwords still bind — the classic
   post-restore failure mode).

If `/health` is `ok` but the editor fails to load a doc, check
`docker compose logs collaboration` for WOPI 500s and confirm the shared
`OC_JWT_SECRET` / `COLLABORATION_WOPI_SECRET` / docserver `JWT_SECRET` trio
came back from the compose backup intact.
