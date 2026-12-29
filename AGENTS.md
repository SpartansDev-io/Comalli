# Comalli

Cliente nativo de macOS para MySQL, PostgreSQL, MongoDB y Redis, de uso personal.
Prioridades, en orden: bajo consumo de RAM, arranque rápido y código simple de
mantener.

## Estructura

```
AGENTS.md             Reglas del proyecto (este archivo)
Makefile              Punto de entrada único: build, lint y test
docker-compose.yml    Los cuatro motores para pruebas de integración
core/                 Workspace de Rust
  tenamaztli/         Núcleo: trait común, un adaptador por motor, sesiones
  uniffi-bindgen/     Generador de los bindings de Swift
app/                  App SwiftUI (macOS 14+, Apple Silicon)
  project.yml         Definición de XcodeGen; el .xcodeproj no se versiona
  Sources/            Código de la app
  Icon/               SVG originales del ícono (`icon-small` para 16 y 32 px)
  Assets.xcassets/    Ícono exportado a PNG
  Tests/              Pruebas unitarias de la app
scripts/              Empaquetado, firma e instalador por curl
Casks/                Cask de Homebrew; `make release` le pone versión y checksum
.github/workflows/    CI en Linux con cada push; release manual de respaldo en macOS
```

Los artefactos generados (`core/target`, `app/Generated`, `app/Frameworks`,
`app/Comalli.xcodeproj`, `build`) no se versionan ni se editan a mano.

## Comandos

| Comando                 | Qué hace                                                  |
| ----------------------- | --------------------------------------------------------- |
| `make lint`             | rustfmt, Clippy y SwiftLint; cualquier aviso es un error  |
| `make format`           | Aplica rustfmt                                            |
| `make test`             | Pruebas unitarias de Rust                                 |
| `make test-integration` | Levanta docker-compose y prueba los cuatro motores         |
| `make test-app`         | Pruebas unitarias de la app (requiere Xcode)              |
| `make app`              | Genera `build/Comalli.app` (requiere Xcode)               |
| `make release`          | Compila, firma y publica la versión desde `main` (macOS)  |

Antes de cada commit, `make lint` y `make test` deben pasar.

## Código limpio

- Nombres descriptivos. Una responsabilidad por función.
- Sin código muerto ni duplicado.
- Comentarios solo para explicar el porqué, nunca el qué.
- Funciones de menos de 70 líneas (máximo 69).
- Complejidad por función menor a 14 (máximo 13).
- Prohibido desactivar reglas del linter para que pase el código: ni
  `#[allow]`, ni `#[expect]`, ni `swiftlint:disable`, ni subir los límites. Si
  una regla falla, se corrige el código.

## Rust

- Sin `unwrap()` ni `expect()` fuera de tests.
- Errores tipados con `thiserror`; nada de `String` ni `Box<dyn Error>` como
  error.
- Cada motor vive en su adaptador, detrás del trait `DatabaseDriver`. El resto
  del núcleo no conoce los crates de los motores.

## Swift

- Sin force unwrap (`!`), `try!` ni `as!`.
- Nada de red, disco, Keychain ni bloqueos en el hilo principal.

## Datos y seguridad

- Nunca guardar ni registrar en logs contraseñas o URIs con credenciales. Las
  contraseñas viven solo en Keychain; el JSON de conexiones no las incluye.
- Redis: usar `SCAN`, nunca `KEYS`.
- Toda lectura de datos lleva límite: 200 filas por página.
- El modo de solo lectura se aplica en el núcleo, nunca solo en la interfaz. En
  SQL son dos barreras: el tipo de sentencia y una sesión (MySQL) o transacción
  (PostgreSQL) `READ ONLY`.
- Actualizar nunca pierde conexiones: los campos nuevos de los archivos guardados
  son opcionales, y `StorageTests` lee los archivos de cada versión publicada.
- Una actualización solo se instala si lleva el mismo certificado que la app y una
  versión mayor. La llave privada nunca entra al repositorio.
- Conexiones lazy, máximo 5 por servidor, timeout de 5 s y cierre tras 5 min de
  inactividad.
