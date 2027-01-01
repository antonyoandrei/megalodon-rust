## Megalodon 0.5.0 para Windows x64

Descarga **Megalodon-0.5.0-windows-x64-setup.exe** para instalar o actualizar. Se conservan tus perfiles, el historial y las conexiones. Si prefieres la edición portátil, descomprime el archivo que termina en `-portable.zip` y abre `Megalodon.exe`.

### Cambios de esta versión

**Series.** La ficha cabe en una pantalla y los episodios van en un carrusel con portadas grandes. Se abre en el episodio que te toca. Hay saltos por número, flechas y paso directo a la temporada siguiente. El menú «⋯» marca un episodio, o todos hasta ese, como vistos.

**Seguir viendo.** Al terminar un episodio aparece el siguiente, también en Google Drive, carpetas y WebDAV. Los episodios vistos conservan su marca después de reproducir.

**Perfiles.** **Gestionar perfiles** permite cambiar el nombre o el avatar de cualquiera y eliminarlo. Los avatares de todos aparecen al abrir, sin entrar en cada perfil.

**Enviar a la tele.** Los vídeos de Google Drive, carpetas y WebDAV se pueden enviar a Chromecast y al reproductor propio de televisores DLNA. Se envía el archivo original y depende de los formatos que admita la tele. Está probado con un receptor simulado, todavía no con una tele real. Los subtítulos en archivos aparte no se envían.

### Cambios de la 0.4.3

**Episodios numerados.** Los vídeos de una carpeta dentro de `Series` con nombres como `Serie - 01 - Título.mp4`, `01. Título.mkv` o `1x01` aparecen como episodios. Sin carpeta de temporada se asignan a la primera.

### Cambios de la 0.4.2

**Subtítulos externos.** Los archivos SRT, ASS, SSA, VTT, SUB, SUP y SMI que estén junto al vídeo o en una carpeta `Subs` aparecen en **Audio y subtítulos**, también en Google Drive y WebDAV. Añade el idioma al nombre: `Película (2026).es.srt`. Las parejas IDX y SUB solo funcionan en carpetas locales.

### Cambios de la 0.4.1

La instalación al cerrar comprueba que la descarga preparada corresponde a la publicación elegida. Windows conserva los tres modos de actualización y tus preferencias. La edición de Linux incorpora estos modos en su propia publicación.

### Correcciones anteriores

- Las esquinas de las imágenes en Apariencia y Seguir viendo ya no dejan pasar puntos claros entre la foto y el degradado al cambiar de tema.
- El instalador libera la carpeta de Megalodon antes de sustituirla en Windows, incluso si una versión anterior inició la actualización desde esa misma carpeta.

### Novedades recientes

- **Seguir viendo** muestra el fondo de la película o serie. Al pasar el ratón o enfocar la tarjeta, aparece un fotograma al azar del archivo si está disponible. El título, el episodio y el progreso permanecen en su sitio.
- **Inicio** da más espacio al fotograma, ajusta la escala de textos y carteles en pantallas grandes y suaviza las transiciones entre destacados.
- **Apariencia** permite comparar seis temas sobre una imagen de tu biblioteca. Cada perfil guarda su elección. Marea incorpora verde petróleo y tonos de espuma de mar.
- **Complementos** admite proveedores de Stremio con enlaces de vídeo directos por HTTPS. Entra en **Otras fuentes** desde una película o episodio con identificador IMDb. Los catálogos externos, torrents y cabeceras especiales no son compatibles.
- **Rendimiento** reutiliza el índice de búsqueda y los carruseles. Cambiar de tema conserva en memoria las fuentes tipográficas.

### Actualizaciones opcionales

En **Ajustes → Actualizaciones**, selecciona **Instalar al cerrar** para descargar, comprobar y aplicar las siguientes compilaciones al salir. **Avisar** te permite decidir en cada ocasión. **Manual** solo consulta GitHub al pulsar **Buscar ahora**. La preferencia se guarda en cada equipo.

### Compatibilidad

Conecta Google Drive, una carpeta, WebDAV o Jellyfin. Los vídeos de cualquiera de ellos se pueden enviar a Chromecast y a televisores DLNA. Solo Jellyfin puede convertir formatos no compatibles. AirPlay utiliza Safari mediante un enlace temporal. La compatibilidad con receptores físicos está pendiente de pruebas.

La publicación incluye instalador, edición portátil, fuentes, `build-info.json` y `SHA256SUMS.txt`. Los ejecutables no tienen firma digital.
