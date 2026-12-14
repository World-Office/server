#!/usr/bin/env bash
# build-images.sh — build all World-Office container images locally.
#
#   * six Rust microservices   (identity, storage, conversion, coauthoring,
#                               session, api-gateway) via services-all.Dockerfile
#                               — ONE shared compile stage, then one thin runtime
#                               stage per service (deps compiled exactly once).
#   * docserver                via core/crates/wo-docserver/Dockerfile with the
#                               editor UI baked in from frontend-dist/.
#
# Images are tagged for the primary registry ($REGISTRY/$NAMESPACE/<img>:<SHA> and
# :latest) but NOT pushed — use scripts/publish-images.sh to push, or pass --push.
#
# Usage:
#   scripts/build-images.sh                     # microservices + docserver
#   scripts/build-images.sh --microservices     # Rust services only
#   scripts/build-images.sh --docserver         # docserver only (stages editor UI)
#   scripts/build-images.sh --push              # build + push primary only
#   scripts/build-images.sh --push --mirror-ghcr
#
# Env:
#   REGISTRY   primary registry  (default: registry.openedusuite.org)
#   NAMESPACE  image namespace   (default: world-office)
#   TAG        extra tag besides :latest (default: git short sha, set TAG= to skip)
#   UI_SOURCE  where to stage the editor UI from for the docserver bake:
#              "build" (trunk builds — slow) | "legion" (rsync from prod, default)
set -euo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO"

SHA="$(git rev-parse --short HEAD)"
REGISTRY="${REGISTRY:-registry.openedusuite.org}"
NAMESPACE="${NAMESPACE:-world-office}"
[ "${TAG:-$SHA}" = "-" ] && TAG="" || TAG="${TAG:-$SHA}"
UI_SOURCE="${UI_SOURCE:-legion}"
DO_MICRO=false; DO_DOC=false; DO_PUSH=false; DO_MIRROR=false
[ $# -eq 0 ] && { DO_MICRO=true; DO_DOC=true; }
for a in "$@"; do
  case "$a" in
    --microservices) DO_MICRO=true ;;
    --docserver)     DO_DOC=true ;;
    --push)          DO_PUSH=true ;;
    --mirror-ghcr)   DO_MIRROR=true; DO_PUSH=true ;;
    *) echo "unknown option: $a" >&2; exit 2 ;;
  esac
done

MICRO_SERVICES=(identity-service storage-service conversion-service coauthoring-service session-service api-gateway)

ref() { # ref REGISTRY_OR_MIRROR NAME [TAG]
  local r="$1" n="$2" t="${3:-latest}"
  echo "$r/$NAMESPACE/$n:$t"
}

stage_editor_ui() {
  if [ -d frontend-dist/word ] && [ -n "$(ls frontend-dist/word/*_bg.wasm 2>/dev/null)" ]; then
    echo "ui: frontend-dist already present (word wasm ok) — reusing"
    return
  fi
  echo "ui: staging editor UI from $UI_SOURCE"
  if [ "$UI_SOURCE" = "legion" ]; then
    scp -q -o BatchMode=yes -o ConnectTimeout=8 -r legion:~/editor-ui-latest/. frontend-dist/
  else
    bash tests/parity/make-editor-ui.sh build
    # make-editor-ui stages into /tmp/editor-ui-<sha>; copy into frontend-dist
    rm -rf frontend-dist && cp -a "/tmp/editor-ui-$SHA/." frontend-dist/
  fi
  [ -f frontend-dist/word/index.html ] || { echo "ui staging failed: no word/" >&2; exit 1; }
  echo "ui: staged $(du -sh frontend-dist | cut -f1) (word/sheet/slide/diagram/pdf)"
}

build_microservices() {
  echo "== building ${#MICRO_SERVICES[@]} Rust microservices (shared compile) =="
  for svc in "${MICRO_SERVICES[@]}"; do
    echo "  ▶ $svc"
    docker build -f services-all.Dockerfile --target "wo-$svc" -t "$(ref "$REGISTRY" "$svc")" .
    [ -n "$TAG" ] && docker tag "$(ref "$REGISTRY" "$svc")" "$(ref "$REGISTRY" "$svc" "$TAG")"
  done
}

build_docserver() {
  echo "== building docserver =="
  stage_editor_ui
  docker build -f core/crates/wo-docserver/Dockerfile -t "$(ref "$REGISTRY" docserver)" .
  [ -n "$TAG" ] && docker tag "$(ref "$REGISTRY" docserver)" "$(ref "$REGISTRY" docserver "$TAG")"
}

publish() { # publish IMG
  local img="$1"
  echo "  ⇪ push $img"
  docker push "$img"
  if "$DO_MIRROR"; then
    local ghcr="ghcr.io/$NAMESPACE/${img#*/}"
    docker tag "$img" "$ghcr"
    echo "  ⇪ mirror $ghcr"
    docker push "$ghcr"
  fi
}

"$DO_MICRO" && build_microservices
"$DO_DOC" && build_docserver

if "$DO_PUSH"; then
  echo "== publishing =="
  [ -z "$(docker images -q "$(ref "$REGISTRY" identity-service)" 2>/dev/null)" ] \
    && { echo "images not built yet — run without --push first (or drop --push)" >&2; exit 1; }
  for svc in "${MICRO_SERVICES[@]}" docserver; do
    publish "$(ref "$REGISTRY" "$svc")"
    [ -n "$TAG" ] && publish "$(ref "$REGISTRY" "$svc" "$TAG")"
  done
fi

echo "== done =="
echo "built for $REGISTRY/$NAMESPACE (tag ${TAG:-latest})"
echo "next: scripts/publish-images.sh"
