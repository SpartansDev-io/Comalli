# Comalli

Cliente nativo de macOS para MySQL, MongoDB y Redis en una sola ventana.
Requiere macOS 14 o posterior y Apple Silicon.

Esta versión administra conexiones: árbol por proyecto, contraseñas en Keychain,
prueba de conexión con versión y latencia, y varias conexiones activas a la vez.
Todavía no incluye editor, resultados ni explorador de datos.

## Instalar

1. Descarga `Comalli-vX.Y.Z.zip` desde
   [Releases](https://github.com/SpartansDev-io/Comalli/releases) y descomprímelo.
2. Mueve `Comalli.app` a Aplicaciones.
3. Ábrela. macOS la bloqueará, porque tiene firma ad hoc y no está notarizada.
4. Ve a **Ajustes del Sistema > Privacidad y seguridad**, baja hasta el aviso
   sobre Comalli y pulsa **Abrir de todos modos**. Solo hace falta una vez por
   versión descargada.

Como alternativa a los pasos 3 y 4, quita la cuarentena desde Terminal:

```sh
xattr -dr com.apple.quarantine /Applications/Comalli.app
```

La firma ad hoc cambia en cada versión. Por eso, tras actualizar, macOS puede
pedir permiso otra vez para leer de Keychain las contraseñas guardadas.

## Desarrollo

Requisitos: Xcode 26, [rustup](https://rustup.rs) y Docker, más:

```sh
brew install xcodegen swiftlint
```

`rustup` instala por sí solo la versión de Rust fijada en
`core/rust-toolchain.toml`.

```sh
make lint              # rustfmt, Clippy y SwiftLint
make test              # pruebas unitarias del núcleo
make test-integration  # los tres motores en Docker
make test-app          # pruebas de la app
make app               # genera build/Comalli.app
```

Las reglas del proyecto y la estructura del repositorio están en
[AGENTS.md](AGENTS.md).

## Publicar una versión

Actualiza `MARKETING_VERSION` en `app/project.yml`, haz commit y crea el tag:

```sh
git tag v0.1.0 && git push origin v0.1.0
```

GitHub Actions compila la app y publica el `.zip` en un Release. El build de
macOS corre solo con tags `v*`.

## Límites conocidos

- MongoDB se conecta a un único host. No acepta URIs `mongodb+srv://`.
- TLS valida contra autoridades públicas; no acepta certificados autofirmados.
- El máximo de cinco conexiones por servidor se aplica a cada conexión guardada. Dos conexiones
  guardadas que apunten al mismo servidor suman las suyas.
