//! Runs the yt-dlp engine for one link and turns its output into progress updates.
//! The options come from app/MECHANICS.md (read from yt-dlp 2026.08.19).

use std::collections::HashSet;
use std::ffi::OsString;
use std::io::{Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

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

const MAX_STDERR_BYTES: usize = 64 * 1024;
const MAX_LINE_BYTES: usize = 64 * 1024;
const VERSION_TIMEOUT: Duration = Duration::from_secs(10);
const UPDATE_TIMEOUT: Duration = Duration::from_secs(120);

pub struct Tools {
    pub ytdlp: Option<PathBuf>,
    pub ffmpeg: Option<PathBuf>,
    pub ffprobe: Option<PathBuf>,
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
    let mut seen = HashSet::new();
    let mut push = |p: PathBuf| {
        if !p.as_os_str().is_empty() && seen.insert(p.clone()) {
            dirs.push(p);
        }
    };
    if let Some(p) = preferred {
        push(p.to_path_buf());
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(d) = exe.parent() {
            push(d.to_path_buf());
            push(d.join("bin"));
        }
    }
    if let Some(m) = managed_dir() {
        push(m.join("ffmpeg"));
        push(m.join("deno"));
        push(m);
    }
    // No working folder or fixed shared folders here: another user could plant an
    // exe there and the app runs it at start-up (`--version`).
    if let Some(path) = std::env::var_os("PATH") {
        for p in std::env::split_paths(&path) {
            if p.is_absolute() {
                push(p);
            }
        }
    }
    // Apps opened from Finder get a short PATH without Homebrew's folders.
    #[cfg(target_os = "macos")]
    for p in [PathBuf::from("/opt/homebrew/bin"), PathBuf::from("/usr/local/bin")] {
        push(p);
    }
    dirs
}

fn is_executable(p: &Path) -> bool {
    if !p.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(p).is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        true
    }
}

pub fn find_tools(preferred: Option<&Path>) -> Tools {
    let dirs = candidate_dirs(preferred);
    let ytdlp = dirs.iter().map(|d| d.join(exe_name("yt-dlp"))).find(|p| is_executable(p));
    // ffmpeg next to yt-dlp first, then anywhere else.
    let mut ff_dirs: Vec<PathBuf> = Vec::new();
    if let Some(y) = &ytdlp {
        if let Some(d) = y.parent() {
            ff_dirs.push(d.to_path_buf());
        }
    }
    ff_dirs.extend(dirs);
    let ffmpeg = ff_dirs.iter().map(|d| d.join(exe_name("ffmpeg"))).find(|p| is_executable(p));
    let ffprobe = ff_dirs.iter().map(|d| d.join(exe_name("ffprobe"))).find(|p| is_executable(p));
    let deno = ff_dirs.iter().map(|d| d.join(exe_name("deno"))).find(|p| is_executable(p));
    Tools { ytdlp, ffmpeg, ffprobe, deno }
}

/// Ensures a spawned child process is killed and reaped on drop (e.g. panic or early return).
struct ChildGuard(Option<Child>);

impl ChildGuard {
    fn take(&mut self) -> Option<Child> {
        self.0.take()
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn wait_with_timeout(child: &mut Child, timeout: Duration) -> Result<ExitStatus, String> {
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("tiempo de espera agotado ({} s)", timeout.as_secs()));
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => return Err(e.to_string()),
        }
    }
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
    let mut child = base_command(ytdlp)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let mut guard = ChildGuard(Some(child));
    let out_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.by_ref().take(4096).read_to_end(&mut buf);
        String::from_utf8_lossy(&buf).trim().to_string()
    });
    let mut child = guard.take()?;
    let status = wait_with_timeout(&mut child, VERSION_TIMEOUT).ok()?;
    let v = out_thread.join().ok()?;
    (status.success() && !v.is_empty()).then_some(v)
}

/// `yt-dlp -U`: returns the engine's own message.
pub fn self_update(ytdlp: &Path) -> Result<String, String> {
    let child = base_command(ytdlp)
        .arg("-U")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut guard = ChildGuard(Some(child));
    let mut stdout = guard.0.as_mut().and_then(|c| c.stdout.take()).expect("stdout");
    let mut stderr = guard.0.as_mut().and_then(|c| c.stderr.take()).expect("stderr");
    let out_thread = std::thread::spawn(move || read_capped(&mut stdout, MAX_STDERR_BYTES));
    let err_thread = std::thread::spawn(move || read_capped(&mut stderr, MAX_STDERR_BYTES));
    let mut child = guard.take().expect("child");
    let status = wait_with_timeout(&mut child, UPDATE_TIMEOUT)?;
    let out_text = out_thread.join().unwrap_or_default();
    let err_text = err_thread.join().unwrap_or_default();
    let text = format!("{out_text}{err_text}");
    let last = text.lines().filter(|l| !l.trim().is_empty()).last().unwrap_or("").trim().to_string();
    if status.success() {
        Ok(if last.is_empty() { "yt-dlp actualizado".into() } else { last })
    } else if last.is_empty() {
        Err(format!("yt-dlp -U terminó con código {}", status.code().unwrap_or(-1)))
    } else {
        Err(last)
    }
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

/// The exact arguments given to yt-dlp (see MECHANICS.md), preserving OS paths.
pub fn arguments_os(req: &Request) -> Vec<OsString> {
    let mut a: Vec<OsString> = vec![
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
        "-P".into(), req.out_dir.as_os_str().to_owned(),
        "-o".into(), OUTPUT_TEMPLATE.into(),
    ]);
    if let Some(ff) = req.ffmpeg {
        let loc = ff.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(ff);
        a.extend(["--ffmpeg-location".into(), loc.as_os_str().to_owned()]);
    }
    if let Some(d) = req.deno {
        let mut arg = OsString::from("deno:");
        arg.push(d.as_os_str());
        a.extend(["--js-runtimes".into(), arg]);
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
        req.url.into(),
    ]);
    a
}

/// String representation of `arguments_os` for inspection/tests.
#[allow(dead_code)]
pub fn arguments(req: &Request) -> Vec<String> {
    arguments_os(req).into_iter().map(|s| s.to_string_lossy().into_owned()).collect()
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

/// True when `file` sits inside `dir` (rejecting `..` and resolving symlinks when possible).
fn inside(file: &Path, dir: &Path) -> bool {
    use std::path::Component;
    if file.components().any(|c| matches!(c, Component::ParentDir))
        || dir.components().any(|c| matches!(c, Component::ParentDir))
    {
        return false;
    }
    let strip_verbatim = |p: &Path| -> PathBuf {
        let s = p.to_string_lossy();
        if s.get(..8).is_some_and(|pre| pre.eq_ignore_ascii_case(r"\\?\UNC\")) {
            PathBuf::from(format!(r"\\{}", &s[8..]))
        } else if s.get(..4).is_some_and(|pre| pre.eq_ignore_ascii_case(r"\\?\")) {
            PathBuf::from(&s[4..])
        } else {
            p.to_path_buf()
        }
    };
    let lexical = |p: &Path| -> PathBuf {
        let stripped = strip_verbatim(p);
        let mut out = PathBuf::new();
        for comp in stripped.components() {
            if !matches!(comp, Component::CurDir) {
                out.push(comp.as_os_str());
            }
        }
        out
    };
    let resolve = |p: &Path| -> PathBuf {
        if let Ok(canon) = std::fs::canonicalize(p) {
            return strip_verbatim(&canon);
        }
        let mut ancestor = p.parent();
        while let Some(anc) = ancestor {
            if !anc.as_os_str().is_empty() {
                if let Ok(canon) = std::fs::canonicalize(anc) {
                    let base = strip_verbatim(&canon);
                    if let Ok(suffix) = p.strip_prefix(anc) {
                        return lexical(&base.join(suffix));
                    }
                    if let Some(name) = p.file_name() {
                        return lexical(&base.join(name));
                    }
                    break;
                }
            }
            ancestor = anc.parent();
        }
        lexical(p)
    };
    resolve(file).starts_with(resolve(dir))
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

fn read_capped(r: &mut impl Read, limit: usize) -> String {
    let mut ring = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        match r.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                ring.extend_from_slice(&chunk[..n]);
                if ring.len() > limit {
                    let excess = ring.len() - limit;
                    ring.drain(..excess);
                }
            }
        }
    }
    String::from_utf8_lossy(&ring).into_owned()
}

fn stream_lines(mut r: impl Read, tx: mpsc::Sender<String>) {
    let mut buf = Vec::with_capacity(512);
    let mut chunk = [0u8; 4096];
    let flush = |buf: &mut Vec<u8>| -> bool {
        if buf.is_empty() {
            return true;
        }
        let line = String::from_utf8_lossy(buf).into_owned();
        buf.clear();
        tx.send(line).is_ok()
    };
    loop {
        match r.read(&mut chunk) {
            Ok(0) | Err(_) => {
                let _ = flush(&mut buf);
                break;
            }
            Ok(n) => {
                for &b in &chunk[..n] {
                    if b == b'\n' || b == b'\r' {
                        if !flush(&mut buf) {
                            return;
                        }
                    } else if buf.len() < MAX_LINE_BYTES {
                        buf.push(b);
                    }
                }
            }
        }
    }
}

/// Runs one download to the end, or aborts cleanly if `cancel` turns true.
pub fn run_with_cancel(req: &Request, cancel: Option<&AtomicBool>, mut on_update: impl FnMut(Update)) -> Result<(), String> {
    let child = base_command(req.ytdlp)
        .args(arguments_os(req))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("No se pudo iniciar yt-dlp: {e}"))?;

    let mut guard = ChildGuard(Some(child));
    let mut stderr = guard.0.as_mut().and_then(|c| c.stderr.take()).expect("stderr");
    let stdout = guard.0.as_mut().and_then(|c| c.stdout.take()).expect("stdout");

    let err_thread = std::thread::spawn(move || read_capped(&mut stderr, MAX_STDERR_BYTES));
    let (tx, rx) = mpsc::channel::<String>();
    let out_thread = std::thread::spawn(move || stream_lines(stdout, tx));

    loop {
        if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
            drop(guard);
            let _ = out_thread.join();
            let _ = err_thread.join();
            return Err("Descarga cancelada.".into());
        }
        match rx.recv_timeout(Duration::from_millis(80)) {
            Ok(line) => match parse_line(&line) {
                Some(Update::File(p)) if !inside(&p, req.out_dir) => {
                    on_update(Update::Log(format!("Archivo ignorado fuera de la carpeta de salida: {}", p.display())));
                }
                Some(Update::File(p)) if !p.is_file() => {
                    on_update(Update::Log(format!("Archivo reportado no existe: {}", p.display())));
                }
                Some(u) => on_update(u),
                None => {}
            },
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    let mut child = guard.take().expect("child");
    let status = child.wait().map_err(|e| e.to_string())?;
    let _ = out_thread.join();
    let err_text = err_thread.join().unwrap_or_default();
    if status.success() {
        Ok(())
    } else {
        Err(friendly_error(&err_text, status.code()))
    }
}

/// Runs one download to the end. Calls `on_update` for every line; returns Err with the
/// engine's own error message when it fails.
#[allow(dead_code)]
pub fn run(req: &Request, on_update: impl FnMut(Update)) -> Result<(), String> {
    run_with_cancel(req, None, on_update)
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
    } else if low.contains("sign in to confirm") || low.contains("cookies") || low.contains("confirm your age") {
        "YouTube pide iniciar sesión o verificar edad para este video."
    } else if low.contains("http error 429") || low.contains("too many requests") {
        "YouTube limitó temporalmente las peticiones (error 429). Intenta más tarde."
    } else if low.contains("http error 403") || low.contains("forbidden") {
        "YouTube rechazó la descarga (403). Actualiza yt-dlp e intenta de nuevo."
    } else if low.contains("requested format is not available") {
        "No se encontró un formato de audio compatible para este video."
    } else if low.contains("no space left") || low.contains("not enough space") {
        "No hay suficiente espacio en disco."
    } else if low.contains("permission denied") || low.contains("access is denied") {
        "Permiso denegado al escribir en la carpeta de música."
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

    #[test]
    fn friendly_error_covers_common_cases() {
        assert!(friendly_error("ERROR: HTTP Error 403: Forbidden", Some(1)).contains("403"));
        assert!(friendly_error("ERROR: HTTP Error 429: Too Many Requests", Some(1)).contains("429"));
        assert!(friendly_error("ERROR: [Errno 28] No space left on device", Some(1)).contains("espacio"));
        assert!(friendly_error("ERROR: Sign in to confirm your age", Some(1)).contains("edad"));
        assert!(friendly_error("", Some(2)).contains("código 2"));
    }

    #[test]
    fn parse_line_handles_edge_cases() {
        assert!(matches!(parse_line("POST|finished|"), Some(Update::Converting(s)) if s.is_empty()));
        assert!(matches!(parse_line("PROG|NA|100|NA|NA|NA"), Some(Update::Progress { fraction: None, .. })));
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
