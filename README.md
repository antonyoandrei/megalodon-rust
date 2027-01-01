<p align="center">
  <img src="static/brand/mark.png" width="92" alt="">
</p>
<h1 align="center">Megalodon</h1>
<p align="center">
  Tus películas y series en Windows y Linux, desde una carpeta, Google Drive, WebDAV o Jellyfin.
</p>
<p align="center">
  <strong><a href="https://github.com/antonyoandrei/megalodon-rust/releases">Descargas para Windows y Linux</a></strong> ·
  <a href="docs/DESKTOP.md">Guía de uso</a> ·
  <a href="docs/CONNECTIONS.md">Conexiones</a> ·
  <a href="docs/RELEASE.md">Novedades</a>
</p>

Megalodon es un reproductor de escritorio escrito en Rust con interfaz nativa en egui y vídeo mediante libmpv. Cada persona tiene su perfil, su lista de favoritos y su punto de reproducción. Puedes empezar directamente con tus archivos, sin montar un servidor multimedia.

## Instalar

### Windows x64

1. Abre [Releases](https://github.com/antonyoandrei/megalodon-rust/releases) y elige la publicación más reciente de **Windows x64**. Las compilaciones de `main` aparecen como **Pre-release**.
2. En **Assets**, descarga `Megalodon-<versión>-windows-x64-setup.exe`. Ábrelo y pulsa **Instalar Megalodon**.
3. Crea un perfil, elige un avatar y un tema, y conecta tu primera biblioteca.

Necesitas Windows 10 u 11 de 64 bits y un controlador gráfico con OpenGL. El instalador incluye el reproductor y rclone. Se instala para tu usuario de Windows y conserva tus datos al actualizar. Las compilaciones actuales no tienen firma digital.

**Versión portátil.** Descarga el archivo que termina en `-windows-x64-portable.zip`, descomprímelo entero y abre `Megalodon.exe`. Las actualizaciones de esta edición son manuales.

### Linux x64

Elige la publicación **Linux x64**. En Ubuntu 24.04, descarga el paquete `.deb` y ejecuta `sudo apt install ./Megalodon-0.6.0-linux-x64.deb` desde la carpeta de descarga. Aparecerá en el menú de aplicaciones. La [guía de Linux](docs/LINUX.md) explica cómo usar el archivo portátil, actualizar y compilar desde el código fuente.

## Conectar una biblioteca

Abre el engranaje junto al avatar y selecciona **Conexiones → Añadir conexión**. Puedes guardar varias conexiones y cambiar entre ellas. La búsqueda y las filas de Inicio muestran la biblioteca activa. Quitar una conexión conserva los archivos originales.

| Fuente | Cómo empezar |
| --- | --- |
| **Carpeta** | Elige la carpeta que contiene tus películas o series. |
| **Google Drive** | Pulsa **Conectar con Google Drive** y autoriza la lectura en el navegador. También puedes usar una configuración de rclone existente. |
| **WebDAV** | Introduce la URL de la carpeta de tu NAS, Nextcloud o nube propia y tus credenciales. |
| **Jellyfin** | Introduce la dirección de tu servidor y conecta tu cuenta. Los perfiles de Megalodon siguen siendo locales. |

<details>
<summary>Cómo organizar los vídeos, las imágenes y los avatares</summary>

```text
Películas/
  Título (Año)/
    Título (Año).mkv
    Título (Año).nfo
    poster.jpg
    fanart.jpg
    logo.png
Series/
  Nombre de la serie/
    Temporada 1/
      Nombre - S01E01 - Título.mkv
posters/
  Título (Año)/
    poster.jpg
    background.jpg
    logo.png
  avatars/
    Categoría/
      Nombre.png
```

Los archivos `.nfo` y las imágenes son opcionales. Megalodon aprovecha los títulos, identificadores y sinopsis que ya tengas. También reconoce las carpetas `images`, `artwork`, `covers` y `portadas`. Las imágenes de `avatars` se agrupan por categoría.

Para completar una ficha puedes elegir el cartel, el fondo o el logotipo desde el propio título. **Ajustes → Imágenes y fichas** permite configurar fuentes opcionales como TMDB y fanart.tv. Consulta la [guía de conexiones e imágenes](docs/CONNECTIONS.md).

</details>

## Usar Megalodon

- **Inicio y búsqueda.** El destacado rota entre títulos de la biblioteca. Pulsa `Ctrl+F` para buscar en la conexión activa.
- **Seguir viendo.** La tarjeta muestra el fondo de la película o serie. Al pasar el ratón o enfocarla con el teclado aparece un fotograma del vídeo si está disponible. Conserva a la vista el episodio y el progreso. También encontrarás esta fila en **Favoritos**.
- **Reproducción.** Pulsa `Espacio` para pausar o continuar. Los saltos de diez segundos se acumulan. En **Audio y subtítulos** puedes cambiar de pista y ajustar el volumen.
- **Episodios.** Guarda cada serie en su carpeta dentro de `Series`. Megalodon entiende `S01E01`, `1x01` y numeraciones simples como `Serie - 01 - Título.mp4`.
- **Subtítulos externos.** Megalodon ofrece los archivos SRT, ASS, SSA, VTT, SUB, SUP y SMI que estén junto al vídeo o en una carpeta `Subs`, tanto en Drive y WebDAV como en carpetas locales. Usa el nombre del vídeo y añade el idioma: `Película (2026).es.srt`, `Película (2026).en.forced.srt`. En los episodios basta con que coincida el número (`S01E02`). Las parejas IDX y SUB solo funcionan en carpetas locales.
- **Perfiles.** Pulsa el avatar y después **+** para crear otro perfil sin contraseña. Con **Gestionar perfiles** cambias el nombre o el avatar de cualquiera, o lo eliminas. Para cambiar el tema de ese perfil abre **Ajustes → Apariencia** y compara Cine, Abisal, Marea, Ámbar, Nebulosa y Negro puro.
- **Televisión.** Envía vídeos de Drive, carpetas, WebDAV o Jellyfin a un Chromecast o al reproductor propio de la TV (DLNA). AirPlay utiliza un enlace temporal que se abre en Safari. Consulta la [compatibilidad y los límites de transmisión](docs/CASTING.md).

## Actualizaciones en Windows y Linux

En **Ajustes → Actualizaciones** elige la opción que prefieras para este equipo.

| Modo | Qué ocurre |
| --- | --- |
| **Avisar** | Es la opción inicial. Recibes un aviso y decides cuándo instalar. |
| **Instalar al cerrar** | Descarga y verifica el instalador en segundo plano. Lo aplica al salir y deja la aplicación cerrada. Puedes cancelar el cambio de versión eligiendo otro modo antes de salir. |
| **Manual** | Solo consulta GitHub cuando pulsas **Buscar ahora**. |

Los dos primeros modos buscan publicaciones al iniciar y cada 15 minutos. Si hay una reproducción o una transmisión, la consulta espera. La instalación automática solo está disponible con el repositorio de origen.

- **Windows** requiere la aplicación instalada con el asistente.
- **Linux** permite actualizar el `.deb` con autorización del sistema o el portátil en una carpeta propia con permiso de escritura. Si usas Linux 0.4.0, instala la versión actual una vez para activar estas opciones. Consulta la [guía de actualización](docs/LINUX.md#actualizaciones).

Cada cambio que llega a `main` y supera las pruebas genera una publicación identificada por su commit. La app puede distinguir dos compilaciones con el mismo número de versión. Para recibirlas en otro PC basta con instalar Megalodon una vez y elegir **Instalar al cerrar** en ese equipo. No necesitas Git ni Rust para actualizar la aplicación.

## Complementos de vídeo

1. En **Ajustes → Complementos**, pega la dirección HTTPS o `stremio://` de un `manifest.json`. Comprueba el nombre y el dominio del proveedor antes de añadirlo.
2. Abre la ficha de una película o episodio con identificador IMDb y entra en **Otras fuentes**.
3. Elige un proveedor y un vídeo. Puedes desactivar o quitar el complemento desde el mismo perfil.

Se admite el recurso `stream` del [protocolo de Stremio](https://github.com/Stremio/stremio-addon-sdk/blob/master/docs/protocol.md) con vídeo directo por HTTPS. Las pruebas en el propio equipo admiten HTTP local. Esta versión no importa catálogos externos, torrents ni enlaces que requieran cabeceras especiales.

## Datos y privacidad

Los perfiles, favoritos, ajustes e historial se guardan en `%LOCALAPPDATA%\MegalodonRust` en Windows y en `$XDG_DATA_HOME/megalodon` o `~/.local/share/megalodon` en Linux. Desinstalar conserva estos datos. Con Google Drive o WebDAV, se comparten además entre tus equipos mediante la carpeta `.megalodon-state` de tu biblioteca, junto con las imágenes elegidas para cada título. Cada equipo escribe solo sus propios archivos y prevalece el cambio más reciente. Las credenciales, las claves de los proveedores y los complementos no se comparten. Quien tenga acceso a esa carpeta de la biblioteca puede leer los nombres de perfil y el historial. Quien use la misma cuenta del sistema puede cambiar de perfil.

Las credenciales de las conexiones y los enlaces de configuración de los complementos se protegen mediante DPAPI en Windows y una clave de Secret Service en Linux. rclone gestiona la autorización de Drive en su propio archivo de configuración. Al consultar un complemento, el proveedor elegido recibe el identificador de la obra y, cuando corresponde, la temporada y el episodio. Las fuentes de imágenes consultan datos del título y no reciben el historial ni los favoritos.

## Desarrollo

Para compilar en Windows x64 necesitas Rust estable, un compilador de recursos (`rc` o `windres`), Python 3.11 o posterior y `tar`. Desde la raíz del repositorio, ejecuta en PowerShell los comandos que necesites.

```powershell
# Preparar las dependencias nativas
.\scripts\setup-mpv.ps1
.\scripts\setup-rclone.ps1
.\scripts\setup-vulkan.ps1

# Ejecutar y comprobar el cliente
.\desktop.ps1 -Action run
.\desktop.ps1 -Action test
.\desktop.ps1 -Action lint

# Generar el instalador y el paquete portátil en dist/
.\package.ps1
.\Instalar.ps1 -VerifyOnly
```

| Ruta | Contenido |
| --- | --- |
| [src/native](src/native) | Aplicación nativa, reproductor, perfiles, fuentes e integración por sistema en [platform](src/native/platform) |
| [client](client) y [static](static) | Cliente web, recursos y puente para AirPlay |
| [scripts](scripts) | Preparación de dependencias, licencias y empaquetado |
| [linux.yml](.github/workflows/linux.yml) | Pruebas en Wayland y X11, paquete de Ubuntu y archivo portátil de Linux |
| [windows.yml](.github/workflows/windows.yml) | Pruebas y publicación de compilaciones de Windows |

Consulta [distribución](docs/DISTRIBUTION.md) para el flujo de publicación y [cliente web](docs/WEB.md) para el puente de AirPlay. Configura tus claves de proveedores en la app. Las compilaciones privadas pueden leer `MEGALODON_TMDB_TOKEN` y `MEGALODON_FANART_KEY` desde `.local/providers.env`. Esas claves se podrían extraer del ejecutable. El empaquetado normal excluye las claves privadas. Reserva `-SkipBuild` para pruebas locales.

## Licencia y terceros

Megalodon se distribuye bajo [PolyForm Noncommercial 1.0.0](LICENSE) para uso no comercial. Puedes hacer un fork para uso personal. El repositorio no acepta contribuciones externas. Consulta la [política de contribución](CONTRIBUTING.md) y la [política de seguridad](SECURITY.md).

Las dependencias conservan sus [licencias y atribuciones](docs/THIRD-PARTY.md). Este producto usa la API de TMDB. TMDB no lo respalda ni lo certifica.
