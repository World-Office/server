#!/usr/bin/env bash
# setup-certs.sh — generate a self-signed TLS cert for the demo sandbox.
#
# OpenCloud 9.x refuses to bootstrap without an https:// issuer, so the sandbox
# TLS-terminates at the `gw` nginx sidecar (the same shape as production:
# TLS in front, plain HTTP behind). If {HOST_IP} changes, regenerate + restart gw.
#
# Usage: scripts/setup-certs.sh [IP]
set -euo pipefail

IP="${1:-192.168.42.7}"
DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/certs"
mkdir -p "$DIR"

openssl req -x509 -newkey rsa:2048 -sha256 -days 365 -nodes \
  -keyout "$DIR/server.key" -out "$DIR/server.crt" \
  -subj "/CN=$IP" \
  -addext "subjectAltName=IP:$IP,DNS:localhost" >/dev/null 2>&1

echo "self-signed cert for $IP written to $DIR/ (server.crt, server.key)"
echo "→ import server.crt into your browser/keystore once, or just accept the warning."
