## Megalodon 0.4.0 para Windows x64

Descarga **Megalodon-0.4.0-windows-x64-setup.exe** para instalar o actualizar. Se conservan tus perfiles, el historial y las conexiones. Si prefieres la edición portátil, descomprime el archivo que termina en `-portable.zip` y abre `Megalodon.exe`.

### Cambios de esta versión

Windows y Linux se publican por separado. La edición de Windows conserva las ubicaciones de los perfiles, el cifrado DPAPI, los servicios opcionales y el instalador con actualización al cerrar. La lectura de una carpeta reutiliza la fecha de cada archivo durante el recorrido.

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

Conecta Google Drive, una carpeta, WebDAV o Jellyfin. El envío a Chromecast y DLNA requiere Jellyfin. AirPlay utiliza Safari mediante un enlace temporal. La compatibilidad con receptores físicos está pendiente de pruebas.

La publicación incluye instalador, edición portátil, fuentes, `build-info.json` y `SHA256SUMS.txt`. Los ejecutables no tienen firma digital.
