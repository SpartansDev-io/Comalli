#!/usr/bin/env bash
# Crea el certificado con el que se firman las versiones publicadas. Se ejecuta una
# sola vez: con otro certificado, las copias instaladas ya no aceptan actualizarse.
#
# La llave privada queda en el llavero de inicio de sesión, como respaldo, y en los
# secretos de GitHub Actions. Al terminar imprime la huella para scripts/install.sh.
set -euo pipefail

name="Comalli Release Signing"
repository="SpartansDev-io/Comalli"
login_keychain="$HOME/Library/Keychains/login.keychain-db"
# El de macOS basta, y su formato de .p12 es el que entiende `security`.
openssl=/usr/bin/openssl

if security find-certificate -c "$name" "$login_keychain" >/dev/null 2>&1; then
    echo "Ya existe el certificado «$name»." >&2
    exit 1
fi

folder="$(mktemp -d)"
trap 'rm -rf "$folder"' EXIT
umask 077

cat >"$folder/certificate.cnf" <<CONFIG
[req]
distinguished_name = subject
x509_extensions = extensions
prompt = no
[subject]
CN = $name
[extensions]
basicConstraints = critical,CA:false
keyUsage = critical,digitalSignature
extendedKeyUsage = critical,codeSigning
CONFIG

password="$("$openssl" rand -hex 32)"
"$openssl" req -x509 -newkey rsa:3072 -nodes -days 7300 -config "$folder/certificate.cnf" \
    -keyout "$folder/key.pem" -out "$folder/certificate.pem" 2>/dev/null
"$openssl" pkcs12 -export -name "$name" -inkey "$folder/key.pem" -in "$folder/certificate.pem" \
    -out "$folder/certificate.p12" -passout "pass:$password"

base64 <"$folder/certificate.p12" | gh secret set SIGNING_CERTIFICATE --repo "$repository"
printf '%s' "$password" | gh secret set SIGNING_CERTIFICATE_PASSWORD --repo "$repository"
# Al final: si falla la subida, el script se puede repetir.
security import "$folder/certificate.p12" -k "$login_keychain" -P "$password" -T /usr/bin/codesign

"$openssl" x509 -in "$folder/certificate.pem" -noout -fingerprint -sha1 | cut -d= -f2 | tr -d :
