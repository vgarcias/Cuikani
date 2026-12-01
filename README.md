# Cuikani

Aplicación de escritorio para Windows (Rust + egui) que descarga el audio de enlaces de YouTube como MP3 en la mejor calidad posible.

Cuikani es una interfaz gráfica sobre [yt-dlp](https://github.com/yt-dlp/yt-dlp) y [ffmpeg](https://ffmpeg.org/): pega un enlace, elige la carpeta y obtén un MP3 (LAME V0, ~245 kb/s VBR) con portada y metadatos incrustados.

![Cuikani](app/shots/now.png)

## Requisitos

- Windows 10/11
- `yt-dlp.exe`, `ffmpeg.exe` y `ffprobe.exe` (no incluidos). Cuikani los busca en: la carpeta elegida en "Buscar motor…", la carpeta de la app (y su `bin`) y el `PATH`.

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
