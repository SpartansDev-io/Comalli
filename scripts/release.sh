#!/usr/bin/env bash
# Prueba, compila, firma y publica la versión de app/project.yml, y actualiza el
# cask. Parte de `main` ya fusionado; el tag lo crea el Release.
set -euo pipefail

cd "$(dirname "$0")/.."

repository="SpartansDev-io/Comalli"
archive="build/Comalli.zip"
binary="build/Comalli.app/Contents/MacOS/Comalli"
version="$(sed -n 's/^ *MARKETING_VERSION: //p' app/project.yml)"
tag="v$version"
SIGNING_IDENTITY="${SIGNING_IDENTITY:-$(sed -n 's/^fingerprint="\(.*\)"$/\1/p' scripts/install.sh)}"

fail() {
    echo "Error: $1" >&2
    exit 1
}

check_source() {
    [ -z "$(git status --porcelain)" ] || fail "hay cambios sin commit."
    git fetch --quiet origin main
    [ "$(git rev-parse HEAD)" = "$(git rev-parse FETCH_HEAD)" ] || fail "este commit no es el último de main."
    grep -qx "version = \"$version\"" core/Cargo.toml || fail "core/Cargo.toml no dice $version."
    local published
    published="$(git ls-remote --tags origin "refs/tags/$tag")"
    [ -z "$published" ] || fail "el tag $tag ya existe."
}

build() {
    # Sin esto, el binario lleva rutas con el nombre del usuario.
    export RUSTFLAGS="--remap-path-prefix=$HOME=/home"
    make test-app
    make app SIGNING_IDENTITY="$SIGNING_IDENTITY"
    ! grep -qF "$HOME/" "$binary" || fail "el binario contiene rutas de $HOME."
}

package() {
    rm -rf "$archive" build/install-test
    ditto -c -k --keepParent build/Comalli.app "$archive"
    mkdir build/install-test
    COMALLI_ARCHIVE="$archive" COMALLI_FOLDER="$PWD/build/install-test" ./scripts/install.sh
}

publish() {
    gh release create "$tag" "$archive" --repo "$repository" \
        --target "$(git rev-parse HEAD)" --latest --generate-notes
}

update_cask() {
    local checksum
    checksum="$(shasum -a 256 "$archive" | cut -d' ' -f1)"
    sed -i '' -E \
        -e "s/^  version \".*\"/  version \"$version\"/" \
        -e "s/^  sha256 \".*\"/  sha256 \"$checksum\"/" Casks/comalli.rb
    git commit --quiet --message "Actualiza el cask a $tag" Casks/comalli.rb
    git push origin HEAD:main
}

check_source
build
package
publish
update_cask
