# Transmisión

El botón de pantalla del reproductor busca receptores solo cuando se abre. La app no busca ni controla televisores al arrancar.

| Destino | Implementación | Estado de comprobación |
| --- | --- | --- |
| Chromecast / Google Cast con vídeo | Descubrimiento mDNS, Cast V2, receptor multimedia, pausa, reanudación, saltos, posición y fin de sesión | Pruebas de protocolo y reproducción en el Chromecast integrado de una LG |
| LG y otros MediaRenderer DLNA | SSDP, descripción XML, AVTransport SOAP, Play/Pause/Seek/Stop y posición | Pruebas de protocolo y reproducción, saltos y parada en una LG; pendiente de otras marcas |
| AirPlay | Enlace temporal abierto en Safari de iPhone/iPad/Mac; controles AirPlay propios del sistema y progreso comunicado por Rust/Wasm | Sin pruebas físicas; requiere Safari y un receptor compatible |

AirPlay no es un emisor AirPlay 2 nativo para Windows. El cliente anterior también utilizaba las funciones de Safari. No se presenta el antiguo HTTP `/play` como compatible con todos los Apple TV modernos.

## Subtítulos

El receptor de Chromecast ignora los subtítulos que van dentro del vídeo. Megalodon los lee, los convierte a WebVTT y los sirve aparte desde el relay. Sirven las pistas de texto de un MKV (SRT, ASS, WebVTT) y los archivos SRT, ASS, SSA y VTT que acompañan al vídeo. Se empieza con el subtítulo activo en el reproductor; en la pantalla de transmisión se puede cambiar o desactivar.

De un MKV no se descarga el vídeo: se usa su índice para leer cada frase. En Drive son unas pocas lecturas por segundo, así que se entregan por partes: primero los tres minutos siguientes (unos 10 s), después los veinte siguientes y al final todo (varios minutos en una película). Si se salta a una parte aún no leída, los subtítulos aparecen cuando termina la lectura. El resultado se guarda en `subtitles`, dentro de los datos de la aplicación, para la próxima vez.

No se envían los subtítulos de imagen (PGS, VobSub), los de un MKV sin índice ni los estilos ASS. El reproductor propio de la TV (DLNA) gestiona sus subtítulos; Megalodon no se los envía aparte.

## Vídeo y sesión

Drive, WebDAV y las carpetas envían el archivo original, sin convertirlo. El relay lo sirve por rangos de bytes para permitir saltos. Que se vea depende del receptor: el reproductor propio de una TV suele abrir MKV, H.264 y HEVC; Chromecast admite menos formatos, sobre todo de audio (DTS y TrueHD). El enlace de Safari solo acepta MP4 y MOV.

El vídeo se pausa en el ordenador al elegir el receptor y continúa si no conecta. La app espera a que la TV empiece a reproducir antes de saltar a la posición guardada. Una LG no contesta a la orden de reproducir hasta que ha abierto el vídeo: con un MKV de 32 GB en Drive tarda unos 10 segundos. Se espera hasta un minuto. Si alguien para el vídeo con el mando, se guarda el último punto conocido y no se marca como visto.

Jellyfin negocia MP4/H.264/AAC para reproducción directa o HLS/H.264/AAC para transcodificar. Esto requiere que la cuenta y el servidor permitan la conversión cuando el archivo original no sea compatible. Algunos televisores DLNA no admiten HLS o búsquedas en determinados formatos: la aplicación muestra el rechazo del receptor. HDR, pistas externas y todas las combinaciones de códecs todavía no tienen verificación de hardware.

Un relay Rust temporal sirve exclusivamente el título elegido. Los receptores reciben una URL aleatoria de 192 bits, nunca la contraseña, la API key, el token de Jellyfin ni la clave local de Drive. Chromecast/DLNA restringen el relay al IP del receptor elegido. El enlace de Safari permite dispositivos de la misma red mediante el ticket temporal. Se limita el tamaño de mensajes y listas, se respetan peticiones Range y se reescriben los segmentos HLS sin credenciales. No se siguen redirecciones del servidor con autenticación ni se admiten URLs ajenas a ese título.

El cierre de la transmisión invalida el enlace y corta las respuestas de vídeo activas. Si una TV sigue abriendo un envío anterior de Megalodon que ya no existe, se para antes de mandar el nuevo; el contenido de otras aplicaciones no se detiene. Los controles comprueban el identificador o la URL de la sesión antes de enviar órdenes. Cambiar de perfil o cerrar Megalodon termina la sesión que inició la app. La posición recibida se informa usando la sesión del perfil que la abrió.

`casting.log`, en los datos de la aplicación, guarda los pasos técnicos del último envío para investigar fallos. No contiene títulos, direcciones ni credenciales.

No se abre ningún puerto permanente ni se cambia el firewall. Windows puede pedir acceso a la red privada cuando se solicita transmitir. Los dispositivos deben poder comunicarse entre sí; las redes de invitados con aislamiento no sirven para este flujo.

Referencias: [Cast V2 en rust-cast](https://github.com/azasypkin/rust-cast), [formatos de Google Cast](https://developers.google.com/cast/docs/media), [Jellyfin MediaInfo API](https://typescript-sdk.jellyfin.org/functions/generated-client.MediaInfoApiFactory.html), [limitaciones del flujo AirPlay heredado](https://docs.rs/cidermill-airplay/latest/cidermill_airplay/play/index.html).
