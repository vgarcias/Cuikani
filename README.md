# Cuikani

Aplicación de escritorio para Windows (Rust + egui) que descarga el audio de enlaces de YouTube como MP3 en la mejor calidad posible.

Cuikani es una interfaz gráfica sobre [yt-dlp](https://github.com/yt-dlp/yt-dlp) y [ffmpeg](https://ffmpeg.org/): pega un enlace, elige la carpeta y obtén un MP3 (LAME V0, ~245 kb/s VBR) con portada y metadatos incrustados.

![Cuikani](app/shots/now.png)

## Requisitos

- Windows 10/11 (64 bits) y conexión a internet.

Cuikani usa [yt-dlp](https://github.com/yt-dlp/yt-dlp), [ffmpeg](https://ffmpeg.org/) y [deno](https://deno.com/) (el entorno de JavaScript que yt-dlp necesita para YouTube) y se encarga de ellos al iniciar:

- Si no los encuentra, los descarga de sus versiones oficiales en GitHub ([yt-dlp](https://github.com/yt-dlp/yt-dlp/releases), el [ffmpeg compilado por yt-dlp](https://github.com/yt-dlp/FFmpeg-Builds/releases) y [deno](https://github.com/denoland/deno/releases)) a `%LOCALAPPDATA%\Cuikani\bin`. Cada archivo se verifica con la suma SHA-256 que publica GitHub antes de usarlo; si no coincide, se descarta.
- Los mantiene al día: yt-dlp en cada inicio (`yt-dlp -U`), porque YouTube cambia a menudo; deno y ffmpeg, si los descargó Cuikani, cuando sale una versión nueva (lo revisa cada 7 y 30 días). Si tienes tus propias copias, no las toca.

También puedes usar los tuyos: Cuikani los busca en la carpeta elegida en "Buscar motor…", la carpeta de la app (y su `bin`), `%LOCALAPPDATA%\Cuikani\bin` y el `PATH`.

## Compilar

```sh
cd app
cargo build --release
```

El ejecutable queda en `app/target/release/cuikani.exe`.

## Cómo funciona

Ver [app/MECHANICS.md](app/MECHANICS.md) para los argumentos exactos que se pasan a yt-dlp y el porqué de cada uno.

## Aviso

Descarga solo contenido que tengas derecho a descargar y respeta los términos de servicio de YouTube y los derechos de autor.

## Licencia

[MIT](LICENSE)
