#!/usr/bin/env bash
# publish-images.sh — push built World-Office images to the primary registry
# (registry.openedusuite.org) and optionally mirror to ghcr.io.
#
# Requires docker login to the target registries:
#   registry.openedusuite.org  (already configured on this host)
#   ghcr.io                    (needs a token with write:packages + org access)
#
# Usage:
#   scripts/publish-images.sh            # push :latest + git-short-sha to primary
#   scripts/publish-images.sh --mirror-ghcr
#   scripts/publish-images.sh --only docserver
#
# Env:
#   REGISTRY   primary registry (default: registry.openedusuite.org)
#   NAMESPACE  image namespace   (default: world-office)
#   TAG        extra tag to push (default: git short sha)
set -euo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"; cd "$REPO"
SHA="$(git rev-parse --short HEAD)"
REGISTRY="${REGISTRY:-registry.openedusuite.org}"
NAMESPACE="${NAMESPACE:-world-office}"
TAG="${TAG:-$SHA}"
MIRROR=false; ONLY=""

for a in "$@"; do case "$a" in
  --mirror-ghcr) MIRROR=true ;;
  --only) ONLY="" ;; # placeholder, actual value handled below
  --only=*) ONLY="${a#--only=}" ;;
  *) echo "unknown option: $a" >&2; exit 2 ;;
esac; done

IMAGES=(identity-service storage-service conversion-service coauthoring-service session-service api-gateway docserver)
[ -n "$ONLY" ] && IMAGES=("$ONLY")

push_one() { # push_one REG IMAGE TAG
  local reg="$1" img="$2" tag="$3"
  local src="$REGISTRY/$NAMESPACE/$img:$tag" dst="$reg/$NAMESPACE/$img:$tag"
  if [ "$reg" != "$REGISTRY" ]; then
    echo "  mirror $dst"
    docker tag "$src" "$dst"
    docker push "$dst"
  else
    echo "  push   $src"
    docker push "$src"
  fi
}

echo "== publishing to $REGISTRY/$NAMESPACE (tag: $TAG) =="
for img in "${IMAGES[@]}"; do
  docker images "$REGISTRY/$NAMESPACE/$img" >/dev/null 2>&1 \
    || { echo "not built: $REGISTRY/$NAMESPACE/$img — run scripts/build-images.sh first" >&2; exit 1; }
  push_one "$REGISTRY" "$img" latest
  [ -n "$TAG" ] && push_one "$REGISTRY" "$img" "$TAG"
  "$MIRROR" && { push_one "ghcr.io" "$img" latest; [ -n "$TAG" ] && push_one "ghcr.io" "$img" "$TAG"; }
done
echo "== done =="
