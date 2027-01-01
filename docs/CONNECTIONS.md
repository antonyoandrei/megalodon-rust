# Conexiones, perfiles e imágenes

Megalodon lee vídeos sin necesitar Jellyfin. Engranaje → Añadir conexión ofrece Carpeta local, Google Drive, Mi nube (WebDAV) o Jellyfin. Puedes guardar varias, abrir otra o quitarlas sin borrar archivos. La búsqueda y el catálogo pertenecen a la conexión activa.

El avatar abre los perfiles y «+» crea uno con nombre e imagen, sin contraseña. Favoritos, progreso y ajustes de experiencia pertenecen a cada perfil local, incluso usando Jellyfin. La app no escribe el progreso en cuentas del servidor. Las sesiones recordadas anteriores se importan conservando imágenes e historial ya guardado en el equipo. Con Drive y WebDAV se comparten entre tus equipos, como explica el apartado siguiente.

Las autorizaciones de Google, WebDAV o Jellyfin permiten leer la biblioteca; no son contraseñas de perfil. Las credenciales se protegen para la cuenta de Windows y no se exportan con el código. Drive usa rclone incluido y autorización de lectura; guardar imágenes o el progreso compartido requiere permitir la escritura una vez, y Google la concede para el Drive completo. El transporte HTTP autenticado escucha en localhost y se cierra al cambiar de conexión o salir. Los servicios abiertos manualmente no se cierran.

Los NFO locales y remotos aportan títulos, sinopsis, fechas, temporadas, episodios e IDs. Se conservan las imágenes de las carpetas. Los NFO remotos se copian a una caché local sin modificar la fuente ni descargar los vídeos completos.

## El mismo Megalodon en todos tus equipos

La biblioteca contiene una carpeta `.megalodon-state/devices` con dos archivos por equipo: uno con perfiles, avatares, temas, progreso, favoritos, títulos ocultos, imágenes elegidas y preferencias de imágenes, y otro con la ficha y la dirección de las imágenes de cada título. Cada equipo escribe solo los suyos y lee los demás. Ante dos cambios de lo mismo prevalece el más reciente, aunque suponga retroceder en un vídeo.

Los títulos se reconocen por su ruta dentro de la biblioteca. Un equipo conectado al Drive completo encuentra la carpeta que contiene la biblioteca y muestra solo lo que hay en ella. El primero que busca las imágenes de un título decide las de todos; cambiar los proveedores o el idioma las renueva en todos los equipos.

Megalodon lee al abrir y cada pocos minutos, y guarda poco después de cada cambio y al cerrar. En cada lectura compara también la carpeta de imágenes: lo que se añade, sustituye o borra en ella, desde cualquier equipo o desde Drive, se actualiza sin volver a leer la biblioteca entera. Sin conexión trabaja con la copia local y envía lo pendiente más tarde. Las credenciales, las claves de los proveedores, los complementos, el volumen y el perfil en uso son de cada equipo. El progreso de `.megalodon-state/progress`, de la versión anterior de Megalodon, se importa solo para quien no tenga ninguno. Antes de la primera lectura se guardan copias `*.before-sync.json` en la carpeta de datos.

## Completar fichas y arte

Ajustes → Imágenes y fichas permite añadir un token de lectura de TMDB y una clave personal de fanart.tv. Son opcionales; no se incluyen claves de terceros. Los enlaces llevan a cada proveedor. Las autorizaciones se guardan cifradas con DPAPI y pueden desconectarse.

Los IDs TMDB/IMDb/TVDB del NFO prevalecen. Sin IDs se exige coincidencia única por título y año cuando existe. Películas y series reciben ficha en español, carteles verticales, fondos panorámicos preferentemente sin texto y logotipos PNG. Se filtran miniaturas, proporciones incorrectas e idiomas; se compara resolución útil y valoración. Las coincidencias dudosas conservan el original. Los capítulos mantienen los datos NFO.

Solo se rellenan imágenes ausentes por defecto. «Mejorar también las imágenes existentes» permite reemplazarlas dentro de la app. Los archivos permanecen intactos. Consultas en caché siete días; arte descargado con caché local. No se envían perfiles, favoritos ni posiciones a los proveedores.

Fuentes: [TMDB e idiomas](https://developer.themoviedb.org/docs/image-languages), [atribución TMDB](https://developer.themoviedb.org/docs/faq), [API fanart.tv](https://api.fanart.tv/), [WebDAV](https://rclone.org/webdav/).

El envío directo de Drive/carpetas/WebDAV a receptores sigue pendiente; los adaptadores de transmisión existentes usan Jellyfin. Las pruebas de hardware permanecen aplazadas.

TVmaze completa imágenes de series por defecto, sin clave, con coincidencias únicas por ID o título y año. Se puede desactivar en Ajustes → Imágenes y fichas. No reemplaza las sinopsis españolas con texto en otro idioma. [API y atribución CC BY-SA](https://www.tvmaze.com/api). TMDB y fanart.tv requieren autorización propia.

Los nombres alternativos se aceptan solo cuando el proveedor los enumera expresamente y coincide el año conocido. Los episodios sin miniatura propia utilizan el fondo de su serie como respaldo visual, conservando su número y título.
