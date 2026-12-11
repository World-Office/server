# World-Office Helm Chart

Self-hosted World-Office document server. The chart packages the cloud
surface — the `wo-docserver` Rust service — which also serves the pre-built
editor static bundle (word / sheet / slide / pdf / diagram) from the container
image (`/app/editor-ui`). It can be wired to an OpenCloud/OCIS WOPI
collaboration service via `config.wopiHostUrl`.

## Install

```bash
helm install world-office ./helm -n world-office --create-namespace \
  --set config.jwtSecret='<your-own-32+char-random-secret>' \
  --set config.publicUrl='https://editor.example.com'
```

With an ingress:

```bash
helm install world-office ./helm -n world-office --create-namespace \
  --set ingress.enabled=true \
  --set ingress.hosts[0].host=editor.example.com
```

## Configuration

See [values.yaml](./values.yaml) for the full surface. Key settings (mirroring
`core/crates/wo-docserver/src/config.rs`):

| Parameter | Description | Default |
| --- | --- | --- |
| `config.jwtSecret` | JWT signing secret (must match the WOPI host) | `change-me-...` |
| `config.wopiHostUrl` | WOPI upstream URL (e.g. `http://ocis:9200`) | `http://ocis:9200` |
| `config.publicUrl` | Public URL served in WOPI discovery XML | `http://localhost:8080` |
| `config.wopiTokenMode` | `jwt` or `passthrough` | `jwt` |
| `config.wopiInsecure` | Accept self-signed TLS to the WOPI host | `false` |
| `config.authEnabled` | Enforce API auth on `/api/*` routes | `false` |
| `config.apiToken` | Shared `Bearer`/`X-API-Key` token (when auth enabled) | empty |
| `config.aiBaseUrl` | AI provider base URL (`AI_BASE_URL`; empty = built-in litellm default) | empty |
| `config.aiApiKey` | Bearer key forwarded to the AI provider (`AI_API_KEY`) | empty |
| `config.aiExistingSecret` | Existing Secret injected via `envFrom` (defines `AI_API_KEY`) | empty |
| `persistence.enabled` | PVC for saved documents (`/app/data`) | `true` |
| `service.port` / `ingress` | Service / ingress exposure | `80` / disabled |

The liveness/readiness probes hit `/health`.

## Verify

```bash
helm lint ./helm
kubectl -n world-office get pods -w
kubectl -n world-office port-forward svc/world-office 8080:80
curl http://127.0.0.1:8080/health
```
