# Megalodon · Windows

Abre `Megalodon.exe` o descarga el instalador de Windows x64 de la versión que quieras usar. No necesitas Rust, Node, Electron ni VLC para el cliente nativo. Requiere Windows 10/11 x64 y un controlador gráfico con OpenGL. Google Drive abre el navegador solo para autorizar la cuenta. Después de un pull, `Instalar.cmd` obtiene el paquete del commit cuando el flujo de GitHub haya terminado. Consulta [Distribución](DISTRIBUTION.md).

El instalador instala para tu usuario en `%LOCALAPPDATA%/Programs/Megalodon`, crea accesos en Inicio y Escritorio y registra la desinstalación en Windows. Sustituye la instalación anterior conservando sus datos. No requiere administrador para el cliente. Los archivos personales permanecen en `%LOCALAPPDATA%/MegalodonRust`. Puedes copiar la versión portable completa a otra carpeta.

## Conectar una biblioteca

Pulsa el engranaje junto al avatar → Añadir conexión. Puedes conservar varias conexiones y abrir cualquiera de ellas. Quitar una conexión no borra sus películas ni la carpeta original.

- **Google Drive:** autoriza tu cuenta en el navegador o utiliza una configuración existente de rclone. La app incluye rclone y sirve los vídeos solo en localhost, con autenticación. No necesita Jellyfin ni montar una unidad. La autorización nueva solicita lectura; el archivo de credenciales queda en la carpeta de datos del equipo.
- **Carpeta local:** selecciona una carpeta. Se leen sus vídeos, imágenes y metadatos NFO existentes sin modificarlos. Los nombres `Serie.S01E02.mkv` y las carpetas `Season 01` permiten organizar temporadas y episodios.
- **WebDAV:** introduce la dirección de la carpeta en tu NAS o nube y las credenciales que requiera. Se comprueba el acceso antes de guardarlo; la contraseña se protege con DPAPI. No requiere Jellyfin. [Conexiones y perfiles](CONNECTIONS.md) detalla las diferencias entre modos.
- **Jellyfin:** introduce dirección, usuario y contraseña. La sesión se cifra con DPAPI, vinculada a tu usuario de Windows; no guardamos la contraseña. No necesitas una clave de administrador para ver tu biblioteca. Se importa la conexión del Megalodon anterior cuando todavía no hay conexiones guardadas.

Inicio muestra destacados, novedades y Seguir viendo. Películas y Series filtran y ordenan el catálogo; la lupa o Ctrl+F buscan ambos tipos. Favoritos reúne Seguir viendo y las películas y series guardadas con el corazón. En una serie, selecciona temporada y episodio. Seguir viendo identifica temporada, número y título del capítulo.

Todos los perfiles pertenecen a Megalodon: nombre, avatar, favoritos y progreso locales, sin contraseña para crearlos o cambiarlos. Las credenciales de Jellyfin solo autorizan la conexión a la biblioteca. Las personas recordadas se importan y el historial guardado se vincula a los archivos directos únicamente cuando la coincidencia es única y exacta. Con Drive y WebDAV, perfiles, progreso e imágenes se comparten entre tus equipos; consulta CONNECTIONS.md.

El avatar abre los perfiles y «+» crea uno con nombre e imagen. «Gestionar perfiles» permite cambiar el nombre o el avatar de cualquiera y eliminarlo, con su progreso y favoritos, en todos los equipos que comparten la biblioteca. Ajustes → Personalizar muestra los 44 avatares originales por colecciones. Guardar confirma; Cancelar conserva la anterior. Imagen, tema, volumen, movimiento y siguiente episodio son por persona; conexiones y actualizaciones pertenecen a la instalación.

En **Ajustes → Apariencia**, pasa el puntero por las muestras o recórrelas con el tabulador para comparar Cine, Abisal, Marea, Ámbar, Nebulosa y Negro puro. Haz clic o pulsa Intro para guardar el tema en tu perfil. Los perfiles existentes conservan el color que usaban antes de la actualización.

## Reproducir

En **Seguir viendo**, la tarjeta usa la imagen de la película o serie. Pasa el puntero o enfoca la tarjeta con el teclado para ver un fotograma del vídeo. Megalodon guarda hasta cuatro por archivo en este equipo. Si el vídeo tarda en responder o la fuente no permite la vista previa, se mantiene la imagen de la biblioteca.

- Pulsa Reproducir. Si hay progreso, puedes reanudar o empezar de nuevo en la ficha.
- Archivos locales: arrastra el vídeo a la ventana, usa la ruta en Ajustes o ejecuta `Megalodon.exe --open "C:\Videos\pelicula.mkv"`.
- Espacio pausa. Izquierda y derecha saltan diez segundos. M silencia. F activa pantalla completa. Escape sale de pantalla completa o vuelve a la biblioteca.
- Los controles grandes de reproducción y salto flotan sobre el centro del vídeo y desaparecen al dejar de interactuar. Una línea fina permite buscar una posición y muestra el tiempo bajo el puntero. El botón de Audio y subtítulos abre un panel estable de dos pestañas; el volumen está dentro de Audio. Los saltos rápidos se acumulan (+20 s, +30 s…) antes de buscar el destino definitivo. No hay selector de velocidad. Izquierda y derecha cambian de pestaña dentro del panel; arriba, abajo y Enter recorren y seleccionan pistas. Escape cierra primero el menú. Los atajos de Windows no activan la reproducción.
- El progreso se guarda localmente cada diez segundos y al salir. Un episodio terminado sale de Seguir viendo; puede encadenarse el siguiente desde Ajustes.
- Se respeta el formato original, incluido 4:3, con bandas negras opacas. El arte de la biblioteca no se dibuja detrás del vídeo.

## Interfaz y movimiento

El fondo y los títulos permanecen fijos, sin parallax. El hero precarga sus escenas y logotipos, mantiene la imagen anterior durante el fundido y conserva las acciones en su posición. Ajustes → Reducir movimiento deja los cambios inmediatos y los skeletons estáticos. Las cargas conservan espacio; los controles responden al pulsarlos y los paneles entran y salen con un fundido breve. Ctrl+F abre y enfoca la búsqueda. El reparto se ha retirado de las fichas.

## Ver en otro dispositivo

Durante la reproducción, el botón de pantalla permite buscar Chromecast y televisores DLNA, incluidos modelos LG compatibles. AirPlay utiliza un enlace temporal que se abre en Safari en iPhone, iPad o Mac. Drive, WebDAV y carpetas envían el archivo original, sin convertirlo. A Chromecast se envían también los subtítulos de texto. La transmisión se ha probado en televisores LG. Consulta [Transmisión](CASTING.md) para formatos y límites.

## Actualizar

En **Ajustes → Actualizaciones**, selecciona **Avisar** para decidir cuándo descargar e instalar, **Manual** para buscar solo cuando tú lo pidas o **Instalar al cerrar** para que se descargue y aplique al salir. Esta última opción solo está disponible con el instalador de Windows y el repositorio original. Cambia de modo antes de cerrar para cancelar una instalación pendiente.

La app revisa las versiones al abrirse y cada 15 minutos si tienes activados los avisos o la instalación automática. Las comprobaciones esperan a que termine el vídeo o la transmisión. El instalador comprueba el SHA-256 y espera al cierre del programa y sus servicios. Conserva los perfiles y las conexiones de este equipo.

## Complementos

En **Ajustes → Complementos**, pega la dirección de un manifiesto de Stremio de confianza y pulsa **Comprobar enlace**. Comprueba el dominio antes de pulsar **Añadir a este perfil**. El enlace de configuración queda cifrado con tu cuenta de Windows. Puedes activar, desactivar o quitar cada proveedor por separado.

Abre **Otras fuentes** en una ficha y elige qué complemento consultar y qué vídeo reproducir. En una serie se usa el episodio que aparece en el botón de reproducción. Para elegir otro, abre su ficha. Se conserva el progreso del perfil activo. La lista se consulta de nuevo al elegir una fuente, porque los enlaces pueden caducar.

Se admiten enlaces directos HTTPS del recurso `stream` para títulos de tu biblioteca con identificador IMDb. Los episodios necesitan el identificador de la serie, temporada y número. Solo el proveedor elegido recibe estos datos. No hay importación de catálogos de Stremio, torrents ni reproducción con cabeceras personalizadas.

## Alcance

La interfaz y lógica están escritas en Rust. La reproducción usa libmpv/FFmpeg, bibliotecas nativas con código en C y otros lenguajes. Los códecs no se han reescrito en Rust.

Esta versión de escritorio es Windows x64. Móvil, TV y HDR de extremo a extremo todavía no están implementados. La compilación local no está firmada digitalmente. El prototipo web se conserva por separado.

## Resolver problemas

Comprueba que Jellyfin y la unidad de los vídeos están disponibles. Ajustes permite revisar la conexión y actualizar el catálogo. Conserva `libmpv-2.dll` junto al ejecutable. Las imágenes se guardan en una caché local; las credenciales no se escriben en las URLs del vídeo.

Desinstala desde Configuración de Windows o ejecuta `Uninstall.exe --uninstall`. Se conserva la configuración personal y no se toca el servidor ni tus películas.

## Servicios locales

El cliente nativo no requiere Node, Electron ni el servidor web de desarrollo. El instalador incluye libmpv y el runtime gráfico necesario. La opción «Preparar también Jellyfin en este equipo» reutiliza los componentes existentes y obtiene los que falten mediante el catálogo oficial de winget. También está disponible en Ajustes → Preparar servicios. Las fuentes oficiales documentan [Jellyfin para Windows](https://jellyfin.org/docs/general/installation/windows/) y [rclone con WinFsp](https://rclone.org/commands/rclone_mount/).

La instalación del cliente es por usuario; instalar Jellyfin o WinFsp por primera vez puede requerir permisos de administrador de Windows. Una carpeta vacía no se considera un montaje preparado: el arranque espera a que WinFsp presente la unidad.

Si existe una instalación del Megalodon anterior, se leen sus rutas de Jellyfin y Drive sin modificar su proyecto ni copiar credenciales al paquete. La configuración local queda en services.json dentro de la carpeta de datos. Los servidores remotos se conectan directamente. La gestión automática local se aplica a localhost:8096.

Al abrir la app se comprueban primero el puerto, los procesos y el montaje; los servicios existentes se reutilizan y permanecen abiertos al salir. Cuando Megalodon inicia Jellyfin y Drive, conserva sus handles y solicita el cierre de Jellyfin antes de desmontar la unidad. El cierre del servidor requiere una cuenta administradora de Jellyfin. Si el servidor rechaza el cierre o no termina, se conserva el montaje para proteger sus operaciones y se registra el motivo en services-shutdown.txt. No se termina ningún proceso por su nombre.

Solo puede abrirse una instancia nativa por carpeta de datos. Una segunda apertura lleva a la ventana existente; --open remite el archivo a esa instancia. En una instalación local nueva, completa la configuración inicial de Jellyfin y conecta tu cuenta desde la app.
