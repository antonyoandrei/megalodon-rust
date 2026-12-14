# Megalodon en Linux

La primera versión para Linux está orientada a **Ubuntu 24.04 x86_64** con Wayland o X11. El cliente comparte con Windows los perfiles, el catálogo, las conexiones y la interfaz de reproducción. Cada equipo conserva sus propios datos.

## Instalar

Descarga el archivo `Megalodon-0.4.0-linux-x64.deb` de la publicación de Linux. Abre una terminal en la carpeta de descarga y ejecuta lo siguiente.

```bash
sudo apt install ./Megalodon-0.4.0-linux-x64.deb
```

Abre **Megalodon** en el menú de aplicaciones. Puedes arrastrar un archivo de vídeo sobre la ventana o abrirlo con `megalodon --open "/ruta/al/vídeo.mkv"`. La segunda apertura envía el archivo a la ventana que ya está abierta.

Para actualizar, instala el nuevo paquete con APT. Si dos compilaciones tienen el mismo número, usa `sudo apt install --reinstall ./Megalodon-0.4.0-linux-x64.deb` desde la carpeta del nuevo paquete. La actualización automática desde la app está disponible en Windows. Para desinstalar usa `sudo apt remove megalodon`. Tus datos personales se conservan.

## Archivo portátil

El `.tar.gz` incluye el programa, el icono y las licencias. Utiliza las bibliotecas de Linux del equipo. En Ubuntu 24.04 con escritorio, instala las dependencias y ejecuta el programa dentro de la carpeta extraída.

```bash
sudo apt install libmpv2 rclone libssl3t64 libdbus-1-3 libegl1 libgl1 libxkbcommon0 libxkbcommon-x11-0 libwayland-client0 libwayland-egl1 libx11-6 libx11-xcb1 libxcursor1 libxi6 libxrandr2 xdg-desktop-portal xdg-utils ca-certificates fonts-dejavu-core
tar -xzf Megalodon-0.4.0-linux-x64.tar.gz
./Megalodon-0.4.0-linux-x64/megalodon
```

Si no aparece el selector de archivos, revisa el portal de tu escritorio. GNOME, KDE y GTK ofrecen implementaciones de `xdg-desktop-portal`. También se puede escribir la ruta en el formulario de carpeta.

## Bibliotecas y datos

- En **Ajustes → Conexiones** añade una carpeta, Google Drive, WebDAV o un servidor Jellyfin existente. En Linux gestionas el servidor Jellyfin por separado.
- Las carpetas funcionan sin conexión. Megalodon omite los enlaces simbólicos al recorrer la biblioteca.
- Para Drive y WebDAV se usa `rclone` del sistema. Conecta Drive en el navegador o elige una configuración de rclone ya existente. Los archivos de configuración de rclone contienen datos de acceso y deben permanecer privados.
- Los perfiles y el historial se guardan en `$XDG_DATA_HOME/megalodon` o, por defecto, en `~/.local/share/megalodon`. La carpeta nueva se crea con permisos de usuario. Para probar una biblioteca aparte, establece `MEGALODON_DATA_DIR` en una carpeta privada.
- Las credenciales de Jellyfin, WebDAV, complementos y proveedores se cifran con una clave de **Secret Service**. Si falta, instala o desbloquea el llavero de sesión, por ejemplo GNOME Keyring. El cliente no necesita el llavero para explorar carpetas locales. No copies credenciales de Windows a Linux.

## Reproducción y rendimiento

El vídeo se dibuja en el mismo contexto OpenGL que la interfaz. libmpv utiliza `hwdec=auto-safe`. El controlador, el formato y el equipo determinan si puede acelerar la decodificación. En renderizadores por software como llvmpipe se usa una sola pasada de vídeo para evitar bandas y fotogramas negros. Las capturas de diagnóstico se excluyen de la distribución.

En reposo la segunda apertura se detecta mediante inotify. Las entradas del usuario, los trabajos de biblioteca, los cambios de escena y los fotogramas solicitan sus propios repintados.

## Compilar y probar

Usa Rust estable, Python 3.11 o posterior y los paquetes del apartado portátil. Para compilar y ejecutar las comprobaciones en Ubuntu instala además estas herramientas.

```bash
sudo apt install build-essential pkg-config libssl-dev libdbus-1-dev libwayland-dev libxkbcommon-dev libx11-dev libegl-dev libgl-dev libgl1-mesa-dri ffmpeg xvfb xauth weston dbus-daemon gnome-keyring desktop-file-utils
export MEGALODON_PUBLIC_BUILD=1
cargo check --locked --features desktop --all-targets
cargo clippy --locked --features desktop --bin megalodon-desktop -- -D warnings
cargo test --locked --features desktop --bin megalodon-desktop
cargo test --locked --features desktop --bin megalodon-desktop drive::tests -- --ignored --test-threads=1
python3 scripts/package-linux.py
(cd dist && sha256sum -c SHA256SUMS-linux.txt)
```

El flujo `.github/workflows/linux.yml` comprueba también Secret Service en una sesión aislada y abre un vídeo 4:3 en Xvfb y Weston. La prueba toma muestras del reproductor para verificar que cambian los fotogramas y que los márgenes siguen negros. Para validar el rendimiento físico quedan las pruebas con GPU, audio, vídeo 4K y las conexiones personales del usuario.
