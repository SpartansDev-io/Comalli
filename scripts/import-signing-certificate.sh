#!/usr/bin/env bash
# Carga el certificado de firma en un llavero temporal del runner de GitHub Actions
# y deja su huella en SIGNING_IDENTITY para `make app`.
set -euo pipefail

: "${CERTIFICATE:?falta el secreto SIGNING_CERTIFICATE}"
: "${PASSWORD:?falta el secreto SIGNING_CERTIFICATE_PASSWORD}"

keychain="$RUNNER_TEMP/signing.keychain-db"
archive="$RUNNER_TEMP/signing.p12"
trap 'rm -f "$archive"' EXIT

(umask 077 && base64 --decode <<<"$CERTIFICATE" >"$archive")
security create-keychain -p "$PASSWORD" "$keychain"
security unlock-keychain -p "$PASSWORD" "$keychain"
security import "$archive" -k "$keychain" -P "$PASSWORD" -T /usr/bin/codesign
security set-key-partition-list -S apple-tool:,apple: -s -k "$PASSWORD" "$keychain" >/dev/null
# codesign solo busca identidades en los llaveros de esta lista.
security list-keychains -d user -s "$keychain" login.keychain-db

fingerprint="$(security find-certificate -Z "$keychain" | awk '/^SHA-1 hash:/ { print $3 }')"
echo "SIGNING_IDENTITY=$fingerprint" >>"$GITHUB_ENV"
