# Helm values reference — `helm/world-office`

Reference for every key in `helm/values.yaml` of the `world-office` chart
(v0.1.0, appVersion 1.0.0). The chart packages the cloud document server
(wo-docserver) plus the pre-built editor static bundle
(word/sheet/slide/pdf/diagram) baked into the `docserver` container image.
Docserver env vars mirror `core/crates/wo-docserver/src/config.rs`.

Usage:

```sh
helm lint helm/                 # validate the chart
helm template helm/             # render all manifests
helm install wo helm/ --set config.jwtSecret="$(head -c32 /dev/urandom | base64)"
helm install wo helm/ -f my-values.yaml
```

Rendered resources: ServiceAccount, Secret, ConfigMap, PersistentVolumeClaim,
Service, Deployment (and Ingress when `ingress.enabled=true`).

## Global

| Key | Default | Meaning | Consumed by |
| --- | --- | --- | --- |
| `replicaCount` | `1` | Number of docserver pod replicas. Keep at `1` unless the persistence backend supports `ReadWriteMany`. | `templates/deployment.yaml` (`spec.replicas`) |
| `nameOverride` | `""` | Replaces the chart name in generated resource names (`world-office.name` helper). | `_helpers.tpl` → all templates |
| `fullnameOverride` | `""` | Fully overrides the release+chart derived name (`world-office.fullname` helper). | `_helpers.tpl` → all templates |

## Image

| Key | Default | Meaning | Consumed by |
| --- | --- | --- | --- |
| `image.repository` | `codeberg.org/world-office/docserver` | Docserver image; published by `.github/workflows/docker.yml` (Codeberg Container Registry). Editors are baked in. | `templates/deployment.yaml` (`image`) |
| `image.tag` | `latest` | Image tag. When empty, falls back to `.Chart.AppVersion`. | `templates/deployment.yaml` (`image`) |
| `image.pullPolicy` | `IfNotPresent` | Kubernetes image pull policy. | `templates/deployment.yaml` (`imagePullPolicy`) |

## ServiceAccount

| Key | Default | Meaning | Consumed by |
| --- | --- | --- | --- |
| `serviceAccount.create` | `true` | Create a dedicated ServiceAccount (else the pod runs as `default`). | `templates/serviceaccount.yaml`, `deployment.yaml` (`serviceAccountName`) |
| `serviceAccount.name` | `""` | Explicit SA name; defaults to the fullname helper when empty. | `_helpers.tpl` (`serviceAccountName`) |
| `serviceAccount.annotations` | `{}` | Annotations merged onto the ServiceAccount (e.g. IRSA/EKS pod-identity). | `templates/serviceaccount.yaml` |

## Pod metadata

| Key | Default | Meaning | Consumed by |
| --- | --- | --- | --- |
| `podAnnotations` | `{}` | Extra annotations on the pod template (alongside the auto config/secret checksums that trigger rolling restarts). | `templates/deployment.yaml` (pod `annotations`) |
| `podLabels` | `{}` | Extra labels on the pod template (added next to the selector labels). | `templates/deployment.yaml` (pod `labels`) |

## Security contexts

| Key | Default | Meaning | Consumed by |
| --- | --- | --- | --- |
| `podSecurityContext` | `runAsNonRoot: true`, `runAsUser: 1001`, `runAsGroup: 1001`, `fsGroup: 1001` | Pod-level security context; UID/GID 1001 matches the image user and owns `/app/data`. | `templates/deployment.yaml` (pod `securityContext`) |
| `securityContext` | `capabilities.drop: [ALL]`, `readOnlyRootFilesystem: false`, `runAsNonRoot: true` | Container-level security context. `readOnlyRootFilesystem: false` is required for the runtime tmp dirs. | `templates/deployment.yaml` (container `securityContext`) |

## Service

| Key | Default | Meaning | Consumed by |
| --- | --- | --- | --- |
| `service.type` | `ClusterIP` | Service type (`ClusterIP`, `NodePort`, `LoadBalancer`). | `templates/service.yaml` (`spec.type`) |
| `service.port` | `80` | Exposed service port; always targets the container `http` port. | `templates/service.yaml` (`ports[0].port`) |

## Ingress

| Key | Default | Meaning | Consumed by |
| --- | --- | --- | --- |
| `ingress.enabled` | `false` | Render the Ingress resource. | `templates/ingress.yaml`, `NOTES.txt` |
| `ingress.className` | `""` | `ingressClassName`; omitted when empty. | `templates/ingress.yaml` |
| `ingress.annotations` | `{}` | Ingress annotations (TLS issuer, CORS, etc.). | `templates/ingress.yaml` |
| `ingress.hosts` | `[host: editor.example.com, paths: [{path: /, pathType: Prefix}]]` | Host/routing rules; every path backs onto the chart Service port `http`. | `templates/ingress.yaml` (`rules`), `NOTES.txt` |
| `ingress.tls` | `[]` | TLS entries: `secretName` + `hosts`; omitted when empty. | `templates/ingress.yaml` (`spec.tls`) |

## Docserver configuration (`config.*` → env vars)

| Key | Default | Meaning | Env var | Consumed by |
| --- | --- | --- | --- | --- |
| `config.logLevel` | `info` | Log verbosity (`error`/`warn`/`info`/`debug`/`trace`). | `RUST_LOG` | `templates/configmap.yaml` |
| `config.jwtSecret` | `change-me-to-a-secure-random-string` | JWT signing secret shared with the WOPI host. **MUST be overridden in production.** | `JWT_SECRET` (Secret) | `templates/secret.yaml` |
| `config.wopiHostUrl` | `http://ocis:9200` | WOPI upstream base URL (e.g. OpenCloud/OCIS collaboration service). | `WOPI_HOST_URL` | `templates/configmap.yaml` |
| `config.publicUrl` | `http://localhost:8080` | Browser-facing URL used in the WOPI discovery XML. | `DOCSERVER_PUBLIC_URL` | `templates/configmap.yaml` |
| `config.wopiTokenMode` | `jwt` | `jwt` = validate `access_token` as a JWT; `passthrough` = forward it to the WOPI host. | `WOPI_TOKEN_MODE` | `templates/configmap.yaml` |
| `config.wopiInsecure` | `false` | Accept self-signed TLS when calling the WOPI host (only rendered as `true` when set). | `WOPI_INSECURE` | `templates/configmap.yaml` |
| `config.authEnabled` | `false` | Enforce cloud auth on `/api/*` routes (Bearer / `X-API-Key` / `access_token`). Self-host default stays off. | `DOCSERVER_AUTH_ENABLED` | `templates/configmap.yaml` |
| `config.apiToken` | `""` | Shared API token enforced on `/api/*` when `authEnabled` is true; empty = none (only rendered when non-empty). | `DOCSERVER_API_TOKEN` (Secret) | `templates/secret.yaml` |

Note: `deployment.yaml` injects **both** the ConfigMap and the Secret via
`envFrom`, and annotates the pod with `checksum/config` + `checksum/secret`,
so any `config.*` change rolls the pods automatically.

## Persistence

| Key | Default | Meaning | Consumed by |
| --- | --- | --- | --- |
| `persistence.enabled` | `true` | Mount a PVC at `/app/data` (`DOCSERVER_DATA_DIR`) for saved documents. | `templates/pvc.yaml`, `deployment.yaml` (`volumes`/`volumeMounts`) |
| `persistence.accessMode` | `ReadWriteOnce` | PVC access mode. | `templates/pvc.yaml` |
| `persistence.size` | `1Gi` | Requested storage size. | `templates/pvc.yaml` |
| `persistence.storageClass` | `""` | `storageClassName`; omitted when empty (cluster default). | `templates/pvc.yaml` |
| `persistence.existingClaim` | `""` | Bind an existing PVC instead of creating one (also suppresses `pvc.yaml`). | `templates/pvc.yaml`, `deployment.yaml` |

## Resources

| Key | Default | Meaning | Consumed by |
| --- | --- | --- | --- |
| `resources` | `{}` | Container requests/limits, e.g. `limits: {cpu: 500m, memory: 512Mi}`. | `templates/deployment.yaml` (container `resources`) |

## Scheduling

| Key | Default | Meaning | Consumed by |
| --- | --- | --- | --- |
| `nodeSelector` | `{}` | Simple node label constraints. | `templates/deployment.yaml` (`nodeSelector`) |
| `tolerations` | `[]` | Pod tolerations for tainted nodes. | `templates/deployment.yaml` (`tolerations`) |
| `affinity` | `{}` | Full pod/node affinity rules. | `templates/deployment.yaml` (`affinity`) |

## Template → rendered resource map

| Template | Resource | Rendered by default |
| --- | --- | --- |
| `serviceaccount.yaml` | ServiceAccount | yes (`serviceAccount.create`) |
| `secret.yaml` | Secret (Opaque) | yes |
| `configmap.yaml` | ConfigMap | yes |
| `pvc.yaml` | PersistentVolumeClaim | yes (`persistence.enabled` and no `existingClaim`) |
| `service.yaml` | Service | yes |
| `deployment.yaml` | Deployment | yes |
| `ingress.yaml` | Ingress | only when `ingress.enabled` |
| `NOTES.txt` | Post-install hints | yes |

## Production checklist

1. Override `config.jwtSecret` with a strong random value (shared with the
   WOPI host) — nothing else in the chart is safe-by-default.
2. Set `config.publicUrl` to the browser-visible HTTPS URL.
3. Point `config.wopiHostUrl` at your OpenCloud/OCIS collaboration service.
4. Enable `ingress` (with TLS) instead of port-forwarding.
5. Right-size `persistence.size` and `resources`.
6. Only turn on `config.authEnabled` + `config.apiToken` if your API clients
   can send credentials; the editors themselves do not send tokens, so
   prod editor auth stays off.
