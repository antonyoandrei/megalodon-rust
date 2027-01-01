## Megalodon 0.6.0 para Windows x64

Descarga **Megalodon-0.6.0-windows-x64-setup.exe** para instalar o actualizar. Se conservan tus perfiles, el historial y las conexiones. Si prefieres la edición portátil, descomprime el archivo que termina en `-portable.zip` y abre `Megalodon.exe`.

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

### Cambios de la 0.5.0

**Series.** La ficha cabe en una pantalla y los episodios van en un carrusel con portadas grandes. Se abre en el episodio que te toca. Hay saltos por número, flechas y paso directo a la temporada siguiente. El menú «⋯» marca un episodio, o todos hasta ese, como vistos.

**Seguir viendo.** Al terminar un episodio aparece el siguiente, también en Google Drive, carpetas y WebDAV. Los episodios vistos conservan su marca después de reproducir.

**Perfiles.** **Gestionar perfiles** permite cambiar el nombre o el avatar de cualquiera y eliminarlo. Los avatares de todos aparecen al abrir, sin entrar en cada perfil.

**Enviar a la tele.** Los vídeos de Google Drive, carpetas y WebDAV se pueden enviar a Chromecast y al reproductor propio de televisores DLNA. Se envía el archivo original y depende de los formatos que admita la tele.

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

Conecta Google Drive, una carpeta, WebDAV o Jellyfin. Los vídeos de cualquiera de ellos se pueden enviar a Chromecast y a televisores DLNA. Solo Jellyfin puede convertir formatos no compatibles. AirPlay utiliza Safari mediante un enlace temporal. El envío se ha probado con televisores LG; otros modelos pueden comportarse de otra forma.

La publicación incluye instalador, edición portátil, fuentes, `build-info.json` y `SHA256SUMS.txt`. Los ejecutables no tienen firma digital.
