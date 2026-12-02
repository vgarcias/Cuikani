# Cuikani — rules taken from yt-dlp

Target: `D:\Youtube Music\yt-dlp.exe` (yt-dlp **2026.08.19**, stable channel, git 594bd50c,
PyInstaller bundle of Python 3.10). Its native code is only the PyInstaller boot loader
(entry 0x140001480); the real rules live in the bundled Python modules, which were
unpacked (evidence ev_bc7710b0…) and read with formats_bytecode_show (ev_86622fa6…).

| Rule | Value | Source |
|---|---|---|
| Format chosen when extracting audio | `bestaudio/best` | `yt_dlp/__init__.pyc` constant (used when `-x` and no `-f`) |
| Target audio format | `mp3` | `--audio-format`, `options.pyc` |
| Encoder for mp3 | `libmp3lame` | `ACODECS` table, `postprocessor/ffmpeg.pyc` `<module>` |
| Quality scale | 0 (best) … 10 (worst) VBR via `-q:a`; values > 10 are a bitrate `-b:a <n>k` | `FFmpegExtractAudioPP._quality_args` (ffmpeg.py line 443) + `--audio-quality` help in `options.pyc` |
| Quality used by Cuikani | `0` → `-q:a 0` (LAME V0, ~245 kb/s VBR) | chosen: "mejor calidad posible" |
| yt-dlp default quality | `5` | `yt_dlp/options.pyc`, `create_parser` constants: `'--audio-quality', 'QUALITY', 'audioquality', '5'` |
| ffmpeg call | `-y -loglevel repeat+info … -vn -acodec libmp3lame -q:a 0` | `real_run_ffmpeg` (line 326), `FFmpegExtractAudioPP.run_ffmpeg` (line 465) |
| Needs | ffmpeg and ffprobe ("ffmpeg not found. Please install or provide the path using --ffmpeg-location") | `check_version`, `get_audio_codec` |
| Cover + tags | `--embed-thumbnail --embed-metadata` (on by default in Cuikani) | `options.pyc` |
| Default file name in yt-dlp | `%(title)s [%(id)s].%(ext)s` | **estimated** (known yt-dlp default, matches the person's older files); Cuikani uses `%(title)s.%(ext)s` |
| Progress lines | `--newline --progress-template download:…` with `downloaded_bytes`, `total_bytes`, `total_bytes_estimate`, `speed`, `eta` | `options.pyc` help for `--progress-template` |
| Conversion messages | none are printed while ffmpeg converts in this mode | observed in a live run; the app shows "Convirtiendo a MP3…" once the download reaches 100% |

## What Cuikani runs for each link

```
yt-dlp -f bestaudio/best -x --audio-format mp3 --audio-quality 0
       [--embed-thumbnail --embed-metadata] --no-playlist|--yes-playlist
       -P <carpeta> -o "%(title)s.%(ext)s" --ffmpeg-location <ffmpeg.exe>
       --encoding utf-8 --newline --no-simulate --progress
       --print before_dl:TITLE|%(title)j --print after_move:FILE|%(filepath)j
       --progress-template download:PROG|… -- <enlace>
```

* Exit code 0 = done; anything else shows the last `ERROR:` line with a plain-Spanish hint.
* Up to 2 links download at once (estimated, a choice of the app); the rest wait in order.
* Verified live: "Me at the zoo" → MP3, 48 kHz stereo, VBR ~225 kb/s, title, artist,
  chapters and cover embedded.
* yt-dlp.exe and ffmpeg.exe are looked for in: the folder chosen in "Buscar motor…", the
  app's folder (and its `bin`), `%LOCALAPPDATA%\Cuikani\bin` (and its `ffmpeg` and `deno`), then PATH. The working folder and fixed shared folders are
  not searched, so another user cannot plant an exe that runs at start-up.
* Title and file are printed as JSON (`%(title)j`, `%(filepath)j`) so a newline in a title
  cannot fake a `FILE|` line, and only files inside the chosen folder are accepted.

## Engines at start-up (`src/setup.rs`)

* yt-dlp missing → download `yt-dlp.exe` from the latest yt-dlp/yt-dlp release.
* yt-dlp present → `yt-dlp -U` (yt-dlp checks its own update). A failure is only a note.
* ffmpeg missing → download `ffmpeg-master-latest-win64-gpl-shared.zip` (yt-dlp/FFmpeg-Builds,
  tag `latest`) and take only `bin/ffmpeg.exe`, `bin/ffprobe.exe` and `bin/*.dll`, written by
  bare file name into `%LOCALAPPDATA%\Cuikani\bin\ffmpeg`; ffmpeg.exe goes last.
* deno missing → download `deno-x86_64-pc-windows-msvc.zip` (denoland/deno, latest release) and
  take only `deno.exe` from its root into `%LOCALAPPDATA%\Cuikani\bin\deno`. Failing here is
  only a note: yt-dlp still works for many videos without it.
* When deno is found, each download adds `--js-runtimes deno:<path>` so yt-dlp can solve
  YouTube's JavaScript challenges (verified live: `[jsc:deno] Solving JS challenges using deno`).
* ffmpeg/deno copies Cuikani installed are kept up to date: a `cuikani-install.json` next to
  them stores the installed asset's SHA-256 and the last check. When the check is due (ffmpeg
  every 30 days, deno every 7) and the published SHA-256 differs, the new build is unpacked
  into `<name>.new.<pid>` and swapped in whole (`<name>` → `<name>.old.<pid>`, new → `<name>`),
  so a failed update keeps the old copy. Windows allows moving the folder of a running exe;
  an old folder still in use is removed on the next start. Copies found elsewhere (PATH,
  the chosen folder) are never touched.
* Every download is hashed while it is written and kept only if it matches the SHA-256 that
  GitHub publishes for the asset (`digest`), or the release's `SHA2-256SUMS` /
  `checksums.sha256`. Files land under a `.part` name and are renamed only once verified.
* Downloads in the list wait until this work ends, so yt-dlp is never replaced mid-download.
