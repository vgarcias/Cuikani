# Cuikani

Aplicación de escritorio para Windows, macOS y Linux (Rust + egui) que descarga el audio de enlaces de YouTube como MP3 en la mejor calidad posible.

Cuikani es una interfaz gráfica sobre [yt-dlp](https://github.com/yt-dlp/yt-dlp) y [ffmpeg](https://ffmpeg.org/): pega un enlace, elige la carpeta y obtén un MP3 (LAME V0, ~245 kb/s VBR) con portada y metadatos incrustados.

![Cuikani](app/shots/now.png)

## Descargar

| Sistema | Descarga |
|---|---|
| Windows 10/11 — instalador | [Cuikani-windows-x64-setup.exe](https://github.com/vgarcias/Cuikani/releases/latest/download/Cuikani-windows-x64-setup.exe) |
| Windows 10/11 — portable (sin instalar) | [Cuikani-windows-x64-portable.exe](https://github.com/vgarcias/Cuikani/releases/latest/download/Cuikani-windows-x64-portable.exe) |
| macOS 11+ (Apple Silicon e Intel) | [Cuikani-macos-universal.dmg](https://github.com/vgarcias/Cuikani/releases/latest/download/Cuikani-macos-universal.dmg) |
| Linux x64 | [Cuikani-linux-x64.tar.gz](https://github.com/vgarcias/Cuikani/releases/latest/download/Cuikani-linux-x64.tar.gz) |

Todas las versiones y las sumas SHA-256 (`SHA256SUMS.txt`) están en [Releases](https://github.com/vgarcias/Cuikani/releases).

- **Windows:** el instalador no pide permisos de administrador; se instala en `%LOCALAPPDATA%\Programs\Cuikani` con acceso en el menú Inicio. SmartScreen puede avisar la primera vez porque el ejecutable no está firmado.
- **macOS:** abre el `.dmg` y arrastra Cuikani a Aplicaciones. Como no está firmado con un certificado de Apple, la primera vez ábrelo con clic derecho → Abrir (o en Ajustes del Sistema → Privacidad y seguridad → «Abrir igualmente»). Necesita ffmpeg: `brew install ffmpeg`.
- **Linux:** descomprime y ejecuta `./cuikani`. Necesita ffmpeg del sistema (por ejemplo `sudo apt install ffmpeg`).

## Requisitos

- Windows 10/11, macOS 11 o Linux (64 bits), y conexión a internet.

Cuikani usa [yt-dlp](https://github.com/yt-dlp/yt-dlp), [ffmpeg](https://ffmpeg.org/) y [deno](https://deno.com/) (el entorno de JavaScript que yt-dlp necesita para YouTube) y se encarga de ellos al iniciar (ffmpeg solo en Windows; en macOS y Linux se usa el del sistema):

- Si no los encuentra, los descarga de sus versiones oficiales en GitHub ([yt-dlp](https://github.com/yt-dlp/yt-dlp/releases), el [ffmpeg compilado por yt-dlp](https://github.com/yt-dlp/FFmpeg-Builds/releases) y [deno](https://github.com/denoland/deno/releases)) a su carpeta de datos (`%LOCALAPPDATA%\Cuikani\bin`, `~/Library/Application Support/Cuikani/bin` o `~/.local/share/Cuikani/bin`). Cada archivo se verifica con la suma SHA-256 que publica GitHub antes de usarlo; si no coincide, se descarta.
- Los mantiene al día: yt-dlp en cada inicio (`yt-dlp -U`), porque YouTube cambia a menudo; deno y ffmpeg, si los descargó Cuikani, cuando sale una versión nueva (lo revisa cada 7 y 30 días). Si tienes tus propias copias, no las toca.

También puedes usar los tuyos: Cuikani los busca en la carpeta elegida en "Buscar motor…", la carpeta de la app (y su `bin`), esa carpeta de datos y el `PATH`.

## Compilar

```sh
cd app
cargo build --release
```

El ejecutable queda en `app/target/release/` (`cuikani.exe` en Windows). En Linux hacen falta las bibliotecas de desarrollo de X11/Wayland (ver `.github/workflows/build.yml`).

Los paquetes de cada versión los genera GitHub Actions (`.github/workflows/build.yml`) al subir una etiqueta `vX.Y.Z` igual a la versión de `app/Cargo.toml`.

## Cómo funciona

Ver [app/MECHANICS.md](app/MECHANICS.md) para los argumentos exactos que se pasan a yt-dlp y el porqué de cada uno.

## Aviso

Descarga solo contenido que tengas derecho a descargar y respeta los términos de servicio de YouTube y los derechos de autor.

## Solicitar cambios

Este repositorio no acepta pull requests. Cualquier cambio, corrección o mejora debe solicitarse mediante un *issue*: [Abrir un issue](https://github.com/vgarcias/Cuikani/issues/new).

## Licencia

[MIT](LICENSE)
