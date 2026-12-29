#!/bin/sh
# Instala o actualiza Comalli:
#   curl -fsSL https://raw.githubusercontent.com/SpartansDev-io/Comalli/main/scripts/install.sh | sh
#
# COMALLI_FOLDER cambia la carpeta de destino y COMALLI_ARCHIVE usa un .zip local.
set -eu

url="https://github.com/SpartansDev-io/Comalli/releases/latest/download/Comalli.zip"
# Huella del certificado con el que se firma cada versión.
fingerprint="80B928470DB0FA6F21CDCFF3A59AD7E69327170E"
requirement="identifier \"io.spartansdev.comalli\" and certificate leaf = H\"$fingerprint\""
folder="${COMALLI_FOLDER:-/Applications}"
app="$folder/Comalli.app"

fail() {
    echo "Error: $1" >&2
    exit 1
}

check_system() {
    [ "$(uname -s)" = Darwin ] || fail "Comalli solo funciona en macOS."
    [ "$(uname -m)" = arm64 ] || fail "Comalli requiere Apple Silicon."
    [ "$(sw_vers -productVersion | cut -d. -f1)" -ge 14 ] || fail "Comalli requiere macOS 14 o posterior."
    [ -w "$folder" ] || fail "No tienes permiso para escribir en $folder."
}

# Reemplazarla abierta dejaría una versión en memoria y otra en disco.
check_closed() {
    ! pgrep -qf "^$app/Contents/MacOS/Comalli" || fail "Cierra Comalli y vuelve a ejecutar el comando."
}

download() {
    if [ -n "${COMALLI_ARCHIVE:-}" ]; then
        cp "$COMALLI_ARCHIVE" "$1"
    else
        echo "Descargando Comalli…"
        curl --fail --silent --show-error --location --proto '=https' "$url" --output "$1"
    fi
}

replace() {
    if [ -e "$app" ]; then
        mv "$app" "$staging/previous.app"
    fi
    mv "$staging/new/Comalli.app" "$app" || fail "No se pudo colocar Comalli en $folder."
}

# Si el reemplazo quedó a medias, la versión anterior vuelve a su lugar.
clean_up() {
    if [ ! -e "$app" ] && [ -e "$staging/previous.app" ]; then
        mv "$staging/previous.app" "$app" || exit 1
    fi
    rm -rf "$staging"
}

main() {
    check_system
    check_closed
    # En la carpeta de destino, para que el reemplazo sea un cambio de nombre.
    staging="$(mktemp -d "$folder/.comalli.XXXXXX")"
    trap clean_up EXIT
    trap 'exit 1' HUP INT TERM

    download "$staging/Comalli.zip"
    ditto -x -k "$staging/Comalli.zip" "$staging/new" || fail "La descarga está dañada."
    codesign --verify --deep --strict -R="$requirement" "$staging/new/Comalli.app" ||
        fail "La descarga no tiene la firma de Comalli. No se instaló nada."
    replace

    version="$(defaults read "$app/Contents/Info" CFBundleShortVersionString)"
    echo "Comalli $version quedó en $app"
}

# En una función para que una descarga cortada del script no ejecute nada a medias.
main
