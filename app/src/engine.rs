//! Runs the yt-dlp engine for one link and turns its output into progress updates.
//! The options come from app/MECHANICS.md (read from yt-dlp 2026.08.19).

use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

/// CREATE_NO_WINDOW: keep yt-dlp's console hidden behind the app.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Best VBR quality for libmp3lame (`--audio-quality 0` → `-q:a 0`).
pub const AUDIO_QUALITY: &str = "0";
/// Format picked by yt-dlp when extracting audio (`bestaudio/best`).
pub const FORMAT: &str = "bestaudio/best";
/// Audio codec target.
pub const AUDIO_FORMAT: &str = "mp3";
/// File name template (title only, no id).
pub const OUTPUT_TEMPLATE: &str = "%(title)s.%(ext)s";

#[derive(Clone, Debug)]
pub enum Update {
    Title(String),
    Progress { fraction: Option<f32>, speed: Option<f64>, eta: Option<u64> },
    Converting(String),
    File(PathBuf),
    #[allow(dead_code)]
    Log(String),
}

pub struct Tools {
    pub ytdlp: Option<PathBuf>,
    pub ffmpeg: Option<PathBuf>,
    /// JavaScript runtime yt-dlp needs for YouTube's player code.
    pub deno: Option<PathBuf>,
}

/// File name of a program: `name.exe` on Windows, `name` elsewhere.
pub const fn exe_name(base: &'static str) -> &'static str {
    // Only the engines' names are ever asked for.
    #[cfg(windows)]
    {
        match base.as_bytes() {
            b"yt-dlp" => "yt-dlp.exe",
            b"ffmpeg" => "ffmpeg.exe",
            b"ffprobe" => "ffprobe.exe",
            b"deno" => "deno.exe",
            _ => panic!("unknown program"),
        }
    }
    #[cfg(not(windows))]
    {
        base
    }
}

/// Where Cuikani keeps the engines it downloads itself (per user, not shared):
/// `%LOCALAPPDATA%\Cuikani\bin`, `~/Library/Application Support/Cuikani/bin`
/// or `~/.local/share/Cuikani/bin`.
pub fn managed_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    let base = dirs::data_local_dir();
    base.map(|d| d.join("Cuikani").join("bin"))
}

/// Folders to look in for yt-dlp and ffmpeg, best first.
fn candidate_dirs(preferred: Option<&Path>) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(p) = preferred {
        dirs.push(p.to_path_buf());
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(d) = exe.parent() {
            dirs.push(d.to_path_buf());
            dirs.push(d.join("bin"));
        }
    }
    if let Some(m) = managed_dir() {
        dirs.push(m.join("ffmpeg"));
        dirs.push(m.join("deno"));
        dirs.push(m);
    }
    // No working folder or fixed shared folders here: another user could plant an
    // exe there and the app runs it at start-up (`--version`).
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    // Apps opened from Finder get a short PATH without Homebrew's folders.
    #[cfg(target_os = "macos")]
    dirs.extend([PathBuf::from("/opt/homebrew/bin"), PathBuf::from("/usr/local/bin")]);
    dirs
}

pub fn find_tools(preferred: Option<&Path>) -> Tools {
    let dirs = candidate_dirs(preferred);
    let ytdlp = dirs.iter().map(|d| d.join(exe_name("yt-dlp"))).find(|p| p.is_file());
    // ffmpeg next to yt-dlp first, then anywhere else.
    let mut ff_dirs: Vec<PathBuf> = Vec::new();
    if let Some(y) = &ytdlp {
        if let Some(d) = y.parent() {
            ff_dirs.push(d.to_path_buf());
        }
    }
    ff_dirs.extend(dirs);
    let ffmpeg = ff_dirs.iter().map(|d| d.join(exe_name("ffmpeg"))).find(|p| p.is_file());
    let deno = ff_dirs.iter().map(|d| d.join(exe_name("deno"))).find(|p| p.is_file());
    Tools { ytdlp, ffmpeg, deno }
}

fn base_command(ytdlp: &Path) -> Command {
    let mut cmd = Command::new(ytdlp);
    cmd.env("PYTHONIOENCODING", "utf-8").env("PYTHONUTF8", "1");
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

/// `yt-dlp --version`
pub fn version(ytdlp: &Path) -> Option<String> {
    let out = base_command(ytdlp).arg("--version").stdin(Stdio::null()).output().ok()?;
    let v = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!v.is_empty()).then_some(v)
}

/// `yt-dlp -U`: returns the engine's own message.
pub fn self_update(ytdlp: &Path) -> Result<String, String> {
    let out = base_command(ytdlp)
        .arg("-U")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let last = text.lines().filter(|l| !l.trim().is_empty()).last().unwrap_or("").to_string();
    if out.status.success() { Ok(last) } else { Err(last) }
}

pub struct Request<'a> {
    pub ytdlp: &'a Path,
    pub ffmpeg: Option<&'a Path>,
    pub deno: Option<&'a Path>,
    pub url: &'a str,
    pub out_dir: &'a Path,
    pub embed_meta: bool,
    pub whole_playlist: bool,
}

/// The exact arguments given to yt-dlp (see MECHANICS.md).
pub fn arguments(req: &Request) -> Vec<String> {
    let mut a: Vec<String> = vec![
        "-f".into(), FORMAT.into(),
        "-x".into(),
        "--audio-format".into(), AUDIO_FORMAT.into(),
        "--audio-quality".into(), AUDIO_QUALITY.into(),
    ];
    if req.embed_meta {
        a.extend(["--embed-thumbnail".into(), "--embed-metadata".into()]);
    }
    a.push(if req.whole_playlist { "--yes-playlist".into() } else { "--no-playlist".into() });
    a.extend([
        "-P".into(), req.out_dir.to_string_lossy().into_owned(),
        "-o".into(), OUTPUT_TEMPLATE.into(),
    ]);
    if let Some(ff) = req.ffmpeg {
        a.extend(["--ffmpeg-location".into(), ff.to_string_lossy().into_owned()]);
    }
    if let Some(d) = req.deno {
        a.extend(["--js-runtimes".into(), format!("deno:{}", d.to_string_lossy())]);
    }
    a.extend([
        "--encoding".into(), "utf-8".into(),
        "--newline".into(),
        "--no-simulate".into(),
        "--progress".into(),
        // `j` = JSON string: a newline inside a title cannot fake another line.
        "--print".into(), "before_dl:TITLE|%(title)j".into(),
        "--print".into(), "after_move:FILE|%(filepath)j".into(),
        "--progress-template".into(),
        "download:PROG|%(progress.downloaded_bytes)s|%(progress.total_bytes)s|%(progress.total_bytes_estimate)s|%(progress.speed)s|%(progress.eta)s".into(),
        "--progress-template".into(),
        "postprocess:POST|%(progress.status)s|%(progress.postprocessor)s".into(),
        "--".into(),
        req.url.to_string(),
    ]);
    a
}

fn num(s: &str) -> Option<f64> {
    let s = s.trim();
    if s.is_empty() || s == "NA" || s == "None" { None } else { s.parse().ok() }
}

/// Value printed with `%(field)j`: a JSON string, or the raw text if it is not one
/// (e.g. `NA`). The line is already a single line either way.
fn json_text(s: &str) -> String {
    serde_json::from_str::<String>(s).unwrap_or_else(|_| s.to_string())
}

/// True when `file` sits inside `dir` (lexically, no `..`), so the app never
/// touches a path the engine output could point elsewhere (e.g. `\\server\share`).
fn inside(file: &Path, dir: &Path) -> bool {
    use std::path::Component;
    !file.components().any(|c| matches!(c, Component::ParentDir)) && file.starts_with(dir)
}

/// Turns one line yt-dlp printed into an update.
pub fn parse_line(line: &str) -> Option<Update> {
    let line = line.trim_end_matches(['\r', '\n']);
    if let Some(rest) = line.strip_prefix("TITLE|") {
        return Some(Update::Title(json_text(rest)));
    }
    if let Some(rest) = line.strip_prefix("FILE|") {
        return Some(Update::File(PathBuf::from(json_text(rest))));
    }
    if let Some(rest) = line.strip_prefix("PROG|") {
        let p: Vec<&str> = rest.split('|').collect();
        let done = p.first().and_then(|s| num(s));
        let total = p.get(1).and_then(|s| num(s)).or_else(|| p.get(2).and_then(|s| num(s)));
        let fraction = match (done, total) {
            (Some(d), Some(t)) if t > 0.0 => Some((d / t).clamp(0.0, 1.0) as f32),
            _ => None,
        };
        let speed = p.get(3).and_then(|s| num(s));
        let eta = p.get(4).and_then(|s| num(s)).map(|e| e.max(0.0) as u64);
        return Some(Update::Progress { fraction, speed, eta });
    }
    if let Some(rest) = line.strip_prefix("POST|") {
        let pp = rest.split('|').nth(1).unwrap_or("").to_string();
        return Some(Update::Converting(pp));
    }
    let t = line.trim();
    (!t.is_empty()).then(|| Update::Log(t.to_string()))
}

/// Runs one download to the end. Calls `on_update` for every line; returns Err with the
/// engine's own error message when it fails.
pub fn run(req: &Request, mut on_update: impl FnMut(Update)) -> Result<(), String> {
    let mut child = base_command(req.ytdlp)
        .args(arguments(req))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("No se pudo iniciar yt-dlp: {e}"))?;

    let mut stderr = child.stderr.take().expect("stderr");
    let err_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stderr.read_to_end(&mut buf);
        String::from_utf8_lossy(&buf).into_owned()
    });

    let stdout = child.stdout.take().expect("stdout");
    let mut reader = BufReader::new(stdout);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match reader.read_until(b'\n', &mut buf) {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                let line = String::from_utf8_lossy(&buf);
                match parse_line(&line) {
                    Some(Update::File(p)) if !inside(&p, req.out_dir) => {}
                    Some(u) => on_update(u),
                    None => {}
                }
            }
        }
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    let err_text = err_thread.join().unwrap_or_default();
    if status.success() {
        Ok(())
    } else {
        Err(friendly_error(&err_text, status.code()))
    }
}

/// Picks the engine's last ERROR line and explains the common ones in plain words.
pub fn friendly_error(stderr: &str, code: Option<i32>) -> String {
    let err = stderr
        .lines()
        .filter(|l| l.starts_with("ERROR:"))
        .last()
        .map(|l| l.trim_start_matches("ERROR:").trim().to_string())
        .or_else(|| stderr.lines().filter(|l| !l.trim().is_empty()).last().map(str::to_string))
        .unwrap_or_else(|| format!("yt-dlp terminó con el código {}", code.unwrap_or(-1)));
    let low = err.to_lowercase();
    let hint = if low.contains("ffmpeg") || low.contains("ffprobe") {
        "Falta ffmpeg: ponlo en la misma carpeta que yt-dlp."
    } else if low.contains("private video") || low.contains("video unavailable") {
        "El video no está disponible o es privado."
    } else if low.contains("sign in to confirm") {
        "YouTube pide iniciar sesión para este video."
    } else if low.contains("unsupported url") || low.contains("is not a valid url") {
        "El enlace no es válido."
    } else if low.contains("unable to download") || low.contains("getaddrinfo") || low.contains("timed out") {
        "Revisa tu conexión a internet."
    } else {
        ""
    };
    if hint.is_empty() { err } else { format!("{hint} ({err})") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_line() {
        match parse_line("PROG|500|1000|NA|2048.5|7\n") {
            Some(Update::Progress { fraction, speed, eta }) => {
                assert_eq!(fraction, Some(0.5));
                assert_eq!(speed, Some(2048.5));
                assert_eq!(eta, Some(7));
            }
            other => panic!("{other:?}"),
        }
        match parse_line("PROG|10|NA|40.0|NA|NA") {
            Some(Update::Progress { fraction, .. }) => assert_eq!(fraction, Some(0.25)),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn args_have_best_mp3() {
        let req = Request {
            ytdlp: Path::new("yt-dlp.exe"),
            ffmpeg: None,
            deno: None,
            url: "https://youtu.be/x",
            out_dir: Path::new("C:/M"),
            embed_meta: true,
            whole_playlist: false,
        };
        let a = arguments(&req).join(" ");
        assert!(a.contains("-f bestaudio/best -x --audio-format mp3 --audio-quality 0"));
        assert!(a.contains("--no-playlist"));
        assert!(a.ends_with("-- https://youtu.be/x"));
        assert!(a.contains("before_dl:TITLE|%(title)j"));
        assert!(a.contains("after_move:FILE|%(filepath)j"));
        assert!(!a.contains("--js-runtimes"));
        let deno = Path::new("C:/d/deno.exe");
        let with_deno = arguments(&Request { deno: Some(deno), ..req }).join(" ");
        assert!(with_deno.contains("--js-runtimes deno:C:/d/deno.exe"));
    }

    #[test]
    fn json_title_and_file() {
        match parse_line("TITLE|\"Canci\\u00f3n\\nFILE|x\"\n") {
            Some(Update::Title(t)) => assert_eq!(t, "Canción\nFILE|x"),
            other => panic!("{other:?}"),
        }
        match parse_line("FILE|\"C:\\\\M\\\\a.mp3\"") {
            Some(Update::File(p)) => assert_eq!(p, PathBuf::from(r"C:\M\a.mp3")),
            other => panic!("{other:?}"),
        }
        match parse_line("TITLE|NA") {
            Some(Update::Title(t)) => assert_eq!(t, "NA"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn files_must_stay_in_out_dir() {
        // Built with join so the separators are right on every system.
        let root = std::env::temp_dir();
        let dir = root.join("M");
        assert!(inside(&dir.join("a.mp3"), &dir));
        assert!(!inside(&dir.join("..").join("Windows").join("a.exe"), &dir));
        assert!(!inside(&root.join("Other").join("a.mp3"), &dir));
        #[cfg(windows)]
        assert!(!inside(Path::new(r"\\evil\share\a.mp3"), Path::new(r"C:\M")));
    }

    #[test]
    fn no_working_folder_in_search() {
        let cwd = std::env::current_dir().unwrap();
        let exe_dir = std::env::current_exe().unwrap().parent().unwrap().to_path_buf();
        let dirs = candidate_dirs(None);
        assert!(!dirs.contains(&PathBuf::from(r"D:\Youtube Music")));
        if cwd != exe_dir && !std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).any(|p| p == cwd) {
            assert!(!dirs.contains(&cwd));
        }
    }
}

#[cfg(test)]
mod live {
    use super::*;

    /// Real download: `cargo test -- --ignored live` (needs internet).
    #[test]
    #[ignore]
    fn live_download() {
        let tools = find_tools(None);
        let ytdlp = tools.ytdlp.expect("yt-dlp.exe");
        let out = std::env::current_dir().unwrap().join("shots").join("live");
        std::fs::create_dir_all(&out).unwrap();
        let req = Request {
            ytdlp: &ytdlp,
            ffmpeg: tools.ffmpeg.as_deref(),
            deno: tools.deno.as_deref(),
            url: "https://www.youtube.com/watch?v=jNQXAC9IVRw",
            out_dir: &out,
            embed_meta: true,
            whole_playlist: false,
        };
        let mut seen = Vec::new();
        let r = run(&req, |u| {
            println!("{u:?}");
            seen.push(u);
        });
        println!("result: {r:?}");
        assert!(r.is_ok());
        assert!(seen.iter().any(|u| matches!(u, Update::File(p) if p.extension().map(|e| e == "mp3").unwrap_or(false))));
    }
}
