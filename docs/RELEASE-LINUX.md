## Megalodon 0.6.0 para Linux x64

**Actualizaciones opcionales en Linux** para Ubuntu 24.04 de 64 bits con Wayland y X11. Si usas la 0.4.0, instala esta versión manualmente una vez.

Descarga **Megalodon-0.6.0-linux-x64.deb** y, desde la carpeta de descarga, ejecuta `sudo apt install ./Megalodon-0.6.0-linux-x64.deb`. Para probarlo sin instalar el programa, el archivo `.tar.gz` utiliza libmpv y rclone del sistema.

- Abre vídeos locales o conecta una carpeta, Google Drive, WebDAV o un servidor Jellyfin existente.
- Crea perfiles locales y conserva los favoritos y el progreso de cada persona.
- Puedes abrir otro vídeo desde el explorador de archivos en la ventana existente.

En **Ajustes → Actualizaciones**, elige **Manual**, **Avisar** (opción inicial) o **Instalar al cerrar**. El paquete `.deb` pide autorización del sistema. El portátil se actualiza sin permisos de administrador en una carpeta propia con acceso de escritura. La app mantiene el formato que instalaste.

Consulta la [guía de Linux](https://github.com/antonyoandrei/megalodon-rust/blob/main/docs/LINUX.md) para ver dependencias y opciones de actualización.

### Cambios de esta versión

**Todo igual en todos tus equipos.** Con Google Drive o WebDAV, los perfiles, sus avatares y temas, el progreso, los favoritos, lo que quitas de Seguir viendo y el cartel, el fondo y el logotipo de cada título se guardan en la carpeta `.megalodon-state` de tu biblioteca. Abre Megalodon en otro ordenador con la misma biblioteca y aparece todo como lo dejaste, aunque ese equipo no tenga clave de TMDB.

**Tus imágenes, también.** Los carteles, fondos, logotipos y avatares que subes, sustituyes o borras llegan a los demás equipos en la siguiente lectura, al abrir o a los pocos minutos. Sirve igual si cambias la carpeta de imágenes directamente en Drive.

**Solo tu biblioteca.** Si conectas el Drive completo y la biblioteca está en una carpeta, Megalodon la encuentra y muestra únicamente esa carpeta.

**Cada equipo escribe solo lo suyo.** Si dos cambian lo mismo, se queda lo más reciente. Sin conexión sigue funcionando y se envía después. Las contraseñas, las claves de los proveedores, los complementos y el volumen no salen de cada ordenador. Antes de empezar se guarda una copia de tus datos.

**Actualiza Megalodon en todos tus equipos.** Las conexiones creadas desde la app solo pueden leer Drive: en **Ajustes → Conexiones**, pulsa **Permitir guardar en Drive** una vez. Google pide entonces acceso de edición al Drive completo; Megalodon solo escribe en `.megalodon-state` y en tu carpeta de imágenes.

**Eliminar un perfil** lo elimina ahora en todos los equipos que comparten la biblioteca.

### Cambios de la 0.5.1

**Subtítulos en Chromecast.** Al enviar un vídeo se ven los subtítulos que tengas elegidos: los de texto incluidos en un MKV y los archivos SRT, ASS, SSA y VTT que lo acompañan. En la pantalla de transmisión puedes cambiarlos o quitarlos. Empiezan a los pocos segundos y el resto se carga mientras ves el vídeo. Los subtítulos de imagen (PGS, VobSub) no se pueden enviar.

**Televisores LG por DLNA.** Megalodon espera a que la tele abra archivos grandes desde Google Drive, en lugar de cortar a los pocos segundos. Si la tele se quedó atascada con un envío anterior de Megalodon, la libera antes de mandar el nuevo.

**Una sola reproducción.** El vídeo se pausa en el ordenador en cuanto eliges la tele. Si no conecta, continúa donde estaba.

### Versiones anteriores

**Series.** La ficha cabe en una pantalla y los episodios van en un carrusel con portadas grandes. Se abre en el episodio que te toca. Hay saltos por número, flechas y paso directo a la temporada siguiente. El menú «⋯» marca un episodio, o todos hasta ese, como vistos.

**Seguir viendo.** Al terminar un episodio aparece el siguiente, también en Google Drive, carpetas y WebDAV. Los episodios vistos conservan su marca después de reproducir.

**Perfiles.** **Gestionar perfiles** permite cambiar el nombre o el avatar de cualquiera y eliminarlo. Los avatares de todos aparecen al abrir, sin entrar en cada perfil.

**Enviar a la tele.** Los vídeos de Google Drive, carpetas y WebDAV se pueden enviar a Chromecast y al reproductor propio de televisores DLNA. Se envía el archivo original y depende de los formatos que admita la tele.

**Episodios numerados.** Los vídeos de una carpeta dentro de `Series` con nombres como `Serie - 01 - Título.mp4`, `01. Título.mkv` o `1x01` aparecen como episodios. Sin carpeta de temporada se asignan a la primera.

**Subtítulos externos.** Los archivos SRT, ASS, SSA, VTT, SUB, SUP y SMI que estén junto al vídeo o en una carpeta `Subs` aparecen en **Audio y subtítulos**, también en Google Drive y WebDAV. Añade el idioma al nombre: `Película (2026).es.srt`.
