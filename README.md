# Comalli

Cliente nativo de macOS para MySQL, PostgreSQL, MongoDB y Redis en una sola
ventana. Requiere macOS 14 o posterior y Apple Silicon.

- Árbol de conexiones por proyecto, con búsqueda, y contraseñas en Keychain.
- En MongoDB puedes pegar una URI `mongodb://` completa, con el botón o en **Host**, y se
  llenan los campos. Sin `authSource`, la base de la URI es la de autenticación, como en
  Mongoose.
- Editor SQL para MySQL y PostgreSQL, filtros y comandos para MongoDB y búsqueda de
  keys con tipo y TTL para Redis. Resultados de 200 filas por página; en Redis puede variar.
- En MongoDB se pueden pegar comandos de `mongosh`, uno o varios, con comentarios y
  claves sin comillas: `find`, `findOne`, `aggregate`, `insertOne`, `insertMany`,
  `updateOne`, `updateMany`, `deleteOne` y `deleteMany`. Al escribir, dice cuántos
  documentos encontró y cuántos cambió.
- Pestañas por conexión que se conservan al cerrar la app, con colores,
  autocompletado del esquema, historial y consultas favoritas.
- Confirmación antes de un `UPDATE` o `DELETE` sin `WHERE`, un `DROP` o un
  `TRUNCATE`. En MongoDB, antes de `updateMany`, `deleteMany`, `$out` y `$merge`.
- Cada `UPDATE` o `DELETE` corre en una transacción: ves cuántas filas cambió y
  decides si confirmar o deshacer. También puedes usar `BEGIN` y `COMMIT`.
- Edición en la propia tabla, en los cuatro motores: doble clic, escribe e Intro.
  Los cambios quedan marcados hasta que los guardas o los descartas. En SQL puedes
  ver antes las sentencias; la consulta debe salir de una sola tabla e incluir su
  clave primaria.
- Agregar, duplicar y borrar filas, documentos y keys. Lo que se borra queda en rojo
  hasta guardar.
- Clic en un encabezado para ordenar y filtros por columna, que se resuelven en el
  servidor. Desde una llave foránea se salta a la fila relacionada.
- Estructura de cada tabla: columnas, índices y llaves foráneas (en MongoDB,
  índices). Muestra el SQL antes de aplicarlo.
- Vistas, procedimientos, funciones, triggers y eventos, para ver, crear, editar y
  borrar su código.
- Keys de Redis agrupadas por prefijo y filtro por tipo.
- Vaciar la base de Redis de la conexión, o solo un grupo de keys, con clic derecho.
  Antes muestra conexión, servidor y base, y al vaciarla, cuántas keys tiene; en
  producción hay que escribir el nombre de la conexión. No está disponible en solo lectura.
- Recargar bases, colecciones o grupos de keys sin que el árbol se cierre. Al crear o
  borrar una base desde el editor, la lista se recarga sola.
- Copiar filas como JSON, CSV, Markdown o `INSERT`; dar formato al SQL y ver el
  plan de ejecución.
- Fila, documento o key completa editable, con validación de JSON. En MongoDB y
  Redis, si alguien más cambió el dato, se avisa y no se guarda.
- El JSON se ve con sangría y con los colores de VS Code, con llaves y corchetes
  de un color por nivel. Si estaba guardado en una sola línea, así se vuelve a
  guardar; sin cambios no se toca.
- En Redis se editan el nombre, el valor y el TTL (`90 s`, `15 m`, `2 h`, `7 d`, o
  vacío para que no expire). Las listas, hashes, sets y zsets se abren completos.
- Cada conexión se abre en el árbol y muestra sus bases, tablas, columnas e
  índices. Con cientos de bases, búscalas por nombre o fija arriba las que más
  uses. Un clic en una base lleva a una pestaña de esa base; doble clic en una
  tabla muestra sus filas.
- Exportar e importar conexiones, sin contraseñas, para llevarlas a otra Mac.
- Panel dividido, paleta de comandos y exportación a CSV
  con clic derecho o desde la barra inferior (todos menos Redis).
- Túnel SSH y autoridad TLS propia (archivo PEM).
- Conexiones de producción marcadas en rojo y en solo lectura por defecto.

| Atajo       | Qué hace                                                    |
| ----------- | ----------------------------------------------------------- |
| `⌘↩`        | Ejecuta la selección o la sentencia donde está el cursor    |
| `⇧⌘↩`       | Ejecuta todas las sentencias en orden                       |
| `⌘.`        | Cancela la consulta; en SQL, también en el servidor         |
| `Esc`       | Muestra u oculta las sugerencias; `Tab` acepta la elegida   |
| `⌘T` y `⌘W` | Abre y cierra pestañas                                      |
| `⌘K`        | Paleta: conexiones, bases, tablas, pestañas y comandos      |
| `⌘D`        | Divide o une el panel                                       |
| `⌘Y`        | Historial y favoritas                                       |
| `Intro`     | Edita la fila elegida; `Tab` pasa a la celda siguiente      |
| `⌘S`        | Guarda las celdas cambiadas o la fila abierta               |
| `⌘N`, `⇧⌘N` | Crea una conexión o un proyecto                             |
| `⌘F`        | Busca en el editor o, con la tabla enfocada, filtra         |
| `⌘I`, `⌫`   | Agrega una fila o marca las elegidas para borrar            |
| `⌘R`, `⇧⌘R` | Recarga las filas, o las bases y los grupos de keys         |
| `⇧⌘F`, `⌘/` | Da formato o comenta                                        |
| `⌘C`        | Copia las filas seleccionadas                               |

La lista completa está en **Ayuda > Atajos de teclado**. El doble clic en el árbol
conecta.

## Instalar

Para usar Comalli solo necesitas una Mac con Apple Silicon y macOS 14 o posterior.
Docker, Xcode y Rust son únicamente para [compilarla](#desarrollo).

```sh
curl -fsSL https://raw.githubusercontent.com/SpartansDev-io/Comalli/main/scripts/install.sh | sh
```

Comprueba la firma de la descarga y deja Comalli en Aplicaciones. El mismo comando
actualiza una copia existente sin tocar las conexiones guardadas.

Con Homebrew:

```sh
brew trust --cask spartansdev-io/comalli/comalli
brew tap spartansdev-io/comalli https://github.com/SpartansDev-io/Comalli
brew install --cask spartansdev-io/comalli/comalli
```

Si ya tienes Comalli en Aplicaciones, agrega `--force` al último comando para
reemplazarla. No uses `--adopt`: brew registraría la versión nueva y dejaría la vieja.

Comalli tiene un certificado propio y no está notarizada por Apple. Por eso, si la
instalas con Homebrew o descargas `Comalli.zip` con el navegador, macOS la bloquea la
primera vez. Dale permiso desde Terminal, solo a esta app:

```sh
xattr -dr com.apple.quarantine /Applications/Comalli.app
```

O ve a **Ajustes del Sistema > Privacidad y seguridad** y pulsa **Abrir de todos
modos**. Con el comando de `curl` no hace falta.

## Actualizar

Cuando hay una versión nueva, aparece **Actualizar** al pie del árbol de conexiones.
También puedes buscarla en **Comalli > Buscar actualizaciones…**. La app comprueba la
firma, se reemplaza y se vuelve a abrir.

Es la vía recomendada: macOS liga cada contraseña de Keychain a la versión que la
guardó, y solo así la versión vieja se las entrega a la nueva. Al actualizar con
`curl` o `brew upgrade`, macOS puede pedir permiso una vez por conexión; elige
**Permitir siempre**. Las versiones 0.0.2 y anteriores no traen el botón.

## Desarrollo

Prepara la Mac una sola vez, en este orden.

1. [Homebrew](https://brew.sh), si no lo tienes:

   ```sh
   /bin/bash -c "$(curl -fsSL https://raw.githubusercontent.com/Homebrew/install/HEAD/install.sh)"
   ```

2. Xcode 26, desde la [App Store](https://apps.apple.com/app/xcode/id497799835) o con
   `mas`. Después, actívalo y acepta su licencia:

   ```sh
   brew install mas && mas install 497799835
   sudo xcode-select --switch /Applications/Xcode.app
   sudo xcodebuild -license accept
   sudo xcodebuild -runFirstLaunch
   ```

3. Rust, con [rustup](https://rustup.rs). La versión exacta, fijada en
   `core/rust-toolchain.toml`, se instala sola al compilar:

   ```sh
   curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
   ```

4. XcodeGen, que genera el proyecto de Xcode, y SwiftLint:

   ```sh
   brew install xcodegen swiftlint
   ```

5. Docker, solo para `make test-integration`. Ábrelo una vez para aceptar sus términos
   y déjalo corriendo durante las pruebas:

   ```sh
   brew install --cask docker-desktop
   open -a Docker
   ```

Abre una Terminal nueva para que reconozca `cargo`, descarga el código y compila:

```sh
git clone https://github.com/SpartansDev-io/Comalli.git
cd Comalli
make app
open build/Comalli.app
```

Los comandos disponibles:

```sh
make lint              # rustfmt, Clippy y SwiftLint
make test              # pruebas unitarias del núcleo
make test-integration  # los cuatro motores en Docker
make test-app          # pruebas de la app
make app               # genera build/Comalli.app
```

Las reglas del proyecto y la estructura del repositorio están en
[AGENTS.md](AGENTS.md).

## Publicar una versión

Actualiza `MARKETING_VERSION` en `app/project.yml` y `version` en `core/Cargo.toml`,
fusiona el cambio en `main` y espera a que pase el CI. Después, desde una copia limpia
de `main` en la Mac que tiene el certificado, ejecuta:

```sh
make release
```

Prueba y compila la app, la firma, prueba el instalador, publica `Comalli.zip` en un
Release con su tag y actualiza el cask en `main`. Necesita [`gh`](https://cli.github.com)
con sesión iniciada. macOS puede pedir acceso a la llave de firma.

Si esa Mac no está disponible, el workflow **Release** de GitHub Actions hace lo mismo
al lanzarlo a mano sobre `main`.

El certificado se creó una vez con `scripts/create-signing-certificate.sh` y vive en
el Keychain de esa Mac y en los secretos `SIGNING_CERTIFICATE` y
`SIGNING_CERTIFICATE_PASSWORD`. Si se pierde, hay que crear otro, cambiar la huella en
`scripts/install.sh` y reinstalar con `curl`: las copias instaladas no aceptan una
firma distinta.

## Límites conocidos

- MySQL no puede deshacer cambios de estructura. Los de una tabla van en un solo
  `ALTER TABLE`, que se aplica completo o nada. Al editar una rutina se borra y se
  vuelve a crear: si falla se restaura, pero puede perder los permisos dados a
  otros usuarios.
- Cada consulta se corta a los 30 s. Una escritura cortada puede terminar de
  ejecutarse en el servidor.
- Colores y sugerencias se apagan en textos de más de 50,000 caracteres.
- Las sentencias que fijan contraseñas no se guardan en el historial ni en las
  pestañas.
- Exportar vuelve a ejecutar la consulta: hasta 100,000 filas y 4 minutos. En
  MongoDB usa las columnas de la página visible.
- Las celdas muestran hasta 2,000 caracteres.
- Los comandos de MongoDB van sobre la base de la pestaña y solo admiten valores
  literales y tipos como `ObjectId`, `ISODate` o `NumberLong`: ni variables, ni
  funciones, ni otras opciones. No tienen transacción: lo que cambian no se puede
  deshacer. El resultado de un `aggregate` no se edita.
- MongoDB se conecta a un único host. No acepta URIs `mongodb+srv://` ni
  con varios servidores.
- Mientras una transacción está abierta, bloquea las filas que cambió. Se deshace
  sola tras 2 min sin actividad, y también si se cancela una consulta. Las tablas
  MyISAM no admiten transacciones: ahí el cambio es inmediato.
- En PostgreSQL una transacción abarca una sola base: mientras esté abierta no se
  puede consultar otra desde la misma conexión guardada.
- El túnel usa el `ssh` del sistema, con agente o una clave sin frase, y el
  servidor ya debe estar en `known_hosts`. Dentro del túnel, TLS solo está
  disponible en MySQL y PostgreSQL.
- TLS siempre valida el certificado. Uno autofirmado necesita su autoridad.
- El máximo de cinco conexiones por servidor se aplica a cada conexión guardada. Dos conexiones
  guardadas que apunten al mismo servidor suman las suyas.
