# Distribuir Megalodon

Esta carpeta es el proyecto nativo independiente. No necesita archivos del proyecto hermano para compilar o instalar. Las rutas y credenciales personales se guardan fuera del repositorio. La importación del cliente anterior es opcional y solo ocurre en el equipo que ya lo tenía.

## Dos publicaciones independientes

Los flujos de Linux y Windows se ejecutan por separado en `main`. Cada uno publica su propia versión preliminar si supera las pruebas. Las ejecuciones manuales conservan los artefactos en Actions. Las etiquetas de Windows mantienen el formato `build-<SHA>`, que también usa `Instalar.ps1`. Linux usa `linux-<SHA>`, con `.deb`, `.tar.gz` y `SHA256SUMS-linux.txt`. Consulta la [guía de Linux](LINUX.md).

## Publicar y recibir una versión de Windows

1. Sube el contenido de esta carpeta a tu repositorio de GitHub y habilita Actions. El flujo `.github/workflows/windows.yml` compila, ejecuta las pruebas y produce instalador, portable, fuentes y hashes.
2. Cada push a `main` publica una versión preliminar `build-<SHA completo>` una vez superadas las pruebas. Un lanzamiento manual del flujo genera artefactos sin publicarlos.
3. En el portátil, descarga el instalador de Releases una vez. Activa **Ajustes → Actualizaciones → Instalar al cerrar** si quieres recibir las siguientes compilaciones automáticamente. Si trabajas con el código fuente también puedes ejecutar `Instalar.cmd` tras un pull.
4. El instalador incluye libmpv, sus bibliotecas, rclone y los avatares. Añade una carpeta local, conecta Google Drive desde el navegador o entra en tu servidor Jellyfin. Carpetas y Drive no necesitan un servidor ni WinFsp. Si quieres un Jellyfin local nuevo, marca su preparación en el instalador y completa el asistente inicial del servidor con tus carpetas.

Cada cuenta de Windows conserva sus propias sesiones y enlaces cifrados con DPAPI. Conecta tus bibliotecas y complementos una vez por equipo.

Un repositorio privado exige autenticarse también para descargar sus Releases: el script admite `GH_TOKEN` o el acceso existente de `gh`. Nunca escribe ese token en el proyecto. Si la carpeta no tiene un remoto GitHub, se puede indicar `./Instalar.ps1 -Repository propietario/repositorio` dentro del checkout correspondiente.

## Actualización desde 0.2.4

El nombre visible es Megalodon. El instalador migra su paquete anterior de `Programs/Megalodon Rust` a `Programs/Megalodon`, actualiza Inicio, Escritorio y la entrada de desinstalación. La carpeta de datos conserva su nombre interno `MegalodonRust` para no perder preferencias ni sesiones. No migra ni elimina instalaciones ajenas sin el registro propio de archivos.

## Actualizaciones dentro de la app

Actions incorpora `MEGALODON_UPDATE_REPO` y `MEGALODON_BUILD_COMMIT` al compilar. Los modos **Avisar** e **Instalar al cerrar** consultan las publicaciones al abrir la app y cada 15 minutos. Si hay una reproducción o una transmisión, la consulta se aplaza. Se comparan la versión y la fecha de publicación de cada compilación, excluyendo el commit actual y versiones anteriores. El modo **Manual** solo consulta bajo petición.

La instalación automática requiere el repositorio de origen. Megalodon descarga por HTTPS desde GitHub, contrasta el SHA-256 de GitHub con el archivo de sumas de cada plataforma y vuelve a verificar el paquete antes de instalarlo. Al cerrar normalmente no reabre la app. **Reiniciar y actualizar** sí la abre. Cambiar a **Manual** o **Avisar** cancela la instalación al salir.

- Windows requiere una instalación registrada y una publicación `build-<SHA completo>` con `SHA256SUMS.txt`. El instalador espera a que termine el proceso.
- Linux requiere una publicación `linux-<SHA completo>` con `SHA256SUMS-linux.txt`. Tras cerrar la interfaz, el proceso verifica y sella una copia en memoria. Para el `.deb` comprueba nombre, versión y arquitectura antes de pedir autorización a polkit para ejecutar `dpkg`. Para el portátil, valida el binario ELF y sustituye solo el ejecutable en la carpeta original. Una instalación fallida o cancelada queda pendiente de reintento manual para esa publicación.

La comprobación de integridad no sustituye una firma digital. El repositorio de publicación y sus permisos de escritura son de confianza. Otras fuentes y el paquete portátil de Windows requieren intervención manual. El cliente no reutiliza `GH_TOKEN`. El instalador descargado por separado también comprueba si hay una versión posterior, salvo que se invoque con `--skip-update-check`.

## Compilar localmente

Windows x64 con Rust estable, MSVC o GNU, compilador de recursos, Python 3.11+ y `tar`. Para regenerar el puente de AirPlay: target `wasm32-unknown-unknown` y `wasm-bindgen-cli` 0.2.130. Los archivos generados del cliente están incluidos en el árbol.

```powershell
./client.ps1 -Action build
./dev.ps1 -Action test
./dev.ps1 -Action lint
./desktop.ps1 -Action test
./desktop.ps1 -Action lint
./desktop.ps1 -Action test -Binary megalodon-setup
./package.ps1
./Instalar.ps1 -VerifyOnly
```

`package.ps1` descarga las dependencias fijadas y verifica sus hashes, compila ambos ejecutables, crea el paquete con una lista explícita de archivos y ejecuta la verificación interna del setup. El código fuente se distribuye junto al binario. La publicación todavía necesita una decisión de firma y una revisión de derechos sobre los avatares de terceros antes de presentarlos como recursos propios reutilizables.

Referencias de los flujos: [checkout](https://github.com/actions/checkout), [upload-artifact](https://github.com/actions/upload-artifact) y [entorno MSVC](https://github.com/ilammy/msvc-dev-cmd).
