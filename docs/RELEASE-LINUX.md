## Megalodon 0.4.3 para Linux x64

**Actualizaciones opcionales en Linux** para Ubuntu 24.04 de 64 bits con Wayland y X11. Si usas la 0.4.0, instala esta versión manualmente una vez.

Descarga **Megalodon-0.4.3-linux-x64.deb** y, desde la carpeta de descarga, ejecuta `sudo apt install ./Megalodon-0.4.3-linux-x64.deb`. Para probarlo sin instalar el programa, el archivo `.tar.gz` utiliza libmpv y rclone del sistema.

- Abre vídeos locales o conecta una carpeta, Google Drive, WebDAV o un servidor Jellyfin existente.
- Crea perfiles locales y conserva los favoritos y el progreso de cada persona.
- Puedes abrir otro vídeo desde el explorador de archivos en la ventana existente.

En **Ajustes → Actualizaciones**, elige **Manual**, **Avisar** (opción inicial) o **Instalar al cerrar**. El paquete `.deb` pide autorización del sistema. El portátil se actualiza sin permisos de administrador en una carpeta propia con acceso de escritura. La app mantiene el formato que instalaste.

Consulta la [guía de Linux](https://github.com/antonyoandrei/megalodon-rust/blob/main/docs/LINUX.md) para ver dependencias y opciones de actualización.

**Episodios numerados.** Los vídeos de una carpeta dentro de `Series` con nombres como `Serie - 01 - Título.mp4`, `01. Título.mkv` o `1x01` aparecen como episodios. Sin carpeta de temporada se asignan a la primera.

**Subtítulos externos.** Los archivos SRT, ASS, SSA, VTT, SUB, SUP y SMI que estén junto al vídeo o en una carpeta `Subs` aparecen en **Audio y subtítulos**, también en Google Drive y WebDAV. Añade el idioma al nombre: `Película (2026).es.srt`.
