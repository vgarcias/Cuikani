//! Gets the engines ready at start-up: downloads yt-dlp, deno and (on Windows) ffmpeg
//! into the app's own folder (see `engine::managed_dir`) when they are missing, and keeps
//! them up to date: yt-dlp on every start (`-U`), and the ffmpeg and deno copies Cuikani
//! installed when a newer build is published (looked for every 30 and 7 days).
//! On macOS and Linux ffmpeg comes from the system (Homebrew, apt…).
//! Every download is checked against the SHA-256 GitHub publishes for that release
//! before it is used; a file that does not match is thrown away.

use crate::engine;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const YTDLP_RELEASE: &str = "https://api.github.com/repos/yt-dlp/yt-dlp/releases/latest";
#[cfg(windows)]
const YTDLP_ASSET: &str = "yt-dlp.exe";
#[cfg(target_os = "macos")]
const YTDLP_ASSET: &str = "yt-dlp_macos";
#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
const YTDLP_ASSET: &str = "yt-dlp_linux_aarch64";
#[cfg(all(target_os = "linux", not(target_arch = "aarch64")))]
const YTDLP_ASSET: &str = "yt-dlp_linux";
const YTDLP_SUMS: &str = "SHA2-256SUMS";
/// FFmpeg built by the yt-dlp team for yt-dlp ("shared": smaller download, exe + DLLs).
const FFMPEG_RELEASE: &str = "https://api.github.com/repos/yt-dlp/FFmpeg-Builds/releases/tags/latest";
const FFMPEG_ASSET: &str = "ffmpeg-master-latest-win64-gpl-shared.zip";
const FFMPEG_SUMS: &str = "checksums.sha256";
/// Deno: the JavaScript runtime yt-dlp uses for YouTube's player code.
const DENO_RELEASE: &str = "https://api.github.com/repos/denoland/deno/releases/latest";
macro_rules! deno_for {
    ($name:literal) => {
        const DENO_ASSET: &str = concat!("deno-", $name, ".zip");
        const DENO_SUMS: &str = concat!("deno-", $name, ".zip.sha256sum");
    };
}
#[cfg(all(windows, target_arch = "aarch64"))]
deno_for!("aarch64-pc-windows-msvc");
#[cfg(all(windows, not(target_arch = "aarch64")))]
deno_for!("x86_64-pc-windows-msvc");
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
deno_for!("aarch64-apple-darwin");
#[cfg(all(target_os = "macos", not(target_arch = "aarch64")))]
deno_for!("x86_64-apple-darwin");
#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
deno_for!("aarch64-unknown-linux-gnu");
#[cfg(all(target_os = "linux", not(target_arch = "aarch64")))]
deno_for!("x86_64-unknown-linux-gnu");

/// Lets the owner run a downloaded program (macOS/Linux); nothing to do on Windows.
fn make_runnable(_path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(_path, std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

#[derive(Clone, Default)]
pub struct Status {
    /// Work is going on; downloads wait until it ends.
    pub running: bool,
    /// What is happening now, in plain words.
    pub message: String,
    pub fraction: Option<f32>,
    /// Set when the work ends; the window then looks for the engines again.
    pub finished: bool,
    /// A short note to show once done (an update result or a problem).
    pub note: Option<Result<String, String>>,
}

pub type Shared = Arc<Mutex<Status>>;

fn set(st: &Shared, repaint: &dyn Fn(), f: impl FnOnce(&mut Status)) {
    f(&mut st.lock().unwrap());
    repaint();
}

/// Checks and prepares the engines. Runs on its own thread.
pub fn run(preferred: Option<PathBuf>, st: Shared, repaint: impl Fn()) {
    let repaint: &dyn Fn() = &repaint;
    set(&st, repaint, |s| {
        *s = Status { running: true, message: "Revisando el motor…".into(), ..Default::default() };
    });
    let tools = engine::find_tools(preferred.as_deref());
    let dir = engine::managed_dir();
    let mut problems: Vec<String> = Vec::new();
    let mut note: Option<String> = None;

    match (&tools.ytdlp, &dir) {
        (Some(y), _) => {
            set(&st, repaint, |s| s.message = "Buscando actualizaciones de yt-dlp…".into());
            match engine::self_update(y) {
                Ok(m) => note = Some(m),
                // Not fatal: the installed copy still works (e.g. it came from winget).
                Err(m) => note = Some(format!("yt-dlp no se pudo actualizar: {m}")),
            }
        }
        (None, Some(d)) => {
            match install_ytdlp(d, &st, repaint) {
                Ok(()) => note = Some("Motor descargado".into()),
                Err(e) => problems.push(format!("No se pudo descargar yt-dlp: {e}")),
            }
        }
        (None, None) => problems.push("No se encontró la carpeta de datos del usuario".into()),
    }

    if let Some(m) = &dir {
        clean_leftovers(m);
        let now = now_secs();
        let mut engines = vec![(&DENO, tools.deno.as_deref())];
        // Only Windows gets ffmpeg from here; elsewhere it comes from the system.
        if cfg!(windows) {
            engines.insert(0, (&FFMPEG, tools.ffmpeg.as_deref()));
        }
        for (e, found) in engines {
            let last = read_marker(&m.join(e.sub)).1;
            let Some(action) = plan(found, &m.join(e.sub).join(e.main), last, now, e.check_every_days) else { continue };
            let add = |note: &mut Option<String>, msg: String| {
                *note = Some(note.take().map_or(msg.clone(), |n| format!("{n} · {msg}")));
            };
            match (action, prepare_zip(e, m, action, &st, repaint)) {
                (_, Ok(false)) => {}
                (Action::Install, Ok(true)) => add(&mut note, format!("{} descargado", e.label)),
                (Action::Update, Ok(true)) => add(&mut note, format!("{} actualizado", e.label)),
                // The old copy is still there and works.
                (Action::Update, Err(err)) => add(&mut note, format!("{} no se pudo actualizar: {err}", e.label)),
                (Action::Install, Err(err)) if e.optional => add(&mut note, format!("No se pudo descargar {}: {err}", e.label)),
                (Action::Install, Err(err)) => problems.push(format!("No se pudo descargar {}: {err}", e.label)),
            }
        }
    }

    set(&st, repaint, |s| {
        s.running = false;
        s.finished = true;
        s.fraction = None;
        s.message.clear();
        s.note = if problems.is_empty() { note.map(Ok) } else { Some(Err(problems.join(" · "))) };
    });
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .user_agent("Cuikani")
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .build()
        .into()
}

/// Download link and SHA-256 (lowercase hex) of one file of a GitHub release.
fn asset(release_api: &str, name: &str, sums_name: &str) -> Result<(String, String), String> {
    let a = agent();
    let text = a
        .get(release_api)
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| e.to_string())?
        .body_mut()
        .read_to_string()
        .map_err(|e| e.to_string())?;
    let rel: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let assets = rel["assets"].as_array().ok_or("la versión no tiene archivos")?;
    let find = |n: &str| assets.iter().find(|x| x["name"].as_str() == Some(n));
    let file = find(name).ok_or_else(|| format!("no está {name} en la versión publicada"))?;
    let url = file["browser_download_url"].as_str().ok_or("falta el enlace")?.to_string();
    // GitHub's own digest for the file; otherwise the release's checksum list.
    if let Some(d) = file["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")) {
        return Ok((url, d.to_lowercase()));
    }
    let sums = find(sums_name).ok_or("la versión no publica sumas SHA-256")?;
    let sums_url = sums["browser_download_url"].as_str().ok_or("falta el enlace")?;
    let list = a.get(sums_url).call().map_err(|e| e.to_string())?.body_mut().read_to_string().map_err(|e| e.to_string())?;
    let sha = sum_for(&list, name).ok_or_else(|| format!("{name} no aparece en {sums_name}"))?;
    Ok((url, sha))
}

/// Finds `name` in a `sha256sum` list (`<hex>  <name>` or `<hex> *<name>`).
fn sum_for(list: &str, name: &str) -> Option<String> {
    list.lines().find_map(|l| {
        let mut it = l.split_whitespace();
        let hex = it.next()?;
        let file = it.next()?.trim_start_matches('*');
        (file == name && hex.len() == 64 && hex.chars().all(|c| c.is_ascii_hexdigit())).then(|| hex.to_lowercase())
    })
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Downloads `url` to `dest`, showing progress, and keeps it only if its SHA-256 matches.
fn download(url: &str, dest: &Path, sha: &str, label: &str, st: &Shared, repaint: &dyn Fn()) -> Result<(), String> {
    set(st, repaint, |s| {
        s.message = format!("{label}…");
        s.fraction = Some(0.0);
    });
    let mut resp = agent().get(url).call().map_err(|e| e.to_string())?;
    let total = resp.body().content_length();
    let mut reader = resp.body_mut().as_reader();
    let mut file = std::fs::File::create(dest).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    let mut done: u64 = 0;
    let mut shown = 0u32;
    let result = (|| -> Result<(), String> {
        loop {
            let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
            file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
            done += n as u64;
            if let Some(t) = total.filter(|t| *t > 0) {
                let pct = (done * 100 / t) as u32;
                if pct != shown {
                    shown = pct;
                    set(st, repaint, |s| s.fraction = Some(done as f32 / t as f32));
                }
            }
        }
        file.flush().map_err(|e| e.to_string())?;
        let got = hex(&hasher.finalize());
        if got != sha {
            return Err("el archivo descargado no coincide con su suma SHA-256 publicada".into());
        }
        Ok(())
    })();
    drop(file);
    if result.is_err() {
        let _ = std::fs::remove_file(dest);
    }
    result
}

/// Temporary name next to the final file, unique to this process.
fn part(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(format!(".{}.part", std::process::id()));
    PathBuf::from(s)
}

fn install_ytdlp(dir: &Path, st: &Shared, repaint: &dyn Fn()) -> Result<(), String> {
    set(st, repaint, |s| s.message = "Buscando yt-dlp…".into());
    let (url, sha) = asset(YTDLP_RELEASE, YTDLP_ASSET, YTDLP_SUMS)?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let target = dir.join(engine::exe_name("yt-dlp"));
    let tmp = part(&target);
    download(&url, &tmp, &sha, "Descargando yt-dlp", st, repaint)?;
    make_runnable(&tmp).and_then(|_| std::fs::rename(&tmp, &target)).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })
}

/// True for the files Cuikani needs from the ffmpeg zip: `<root>/bin/{ffmpeg,ffprobe}.exe, *.dll`.
fn ffmpeg_wanted(p: &Path) -> bool {
    let in_bin = p.parent().and_then(|d| d.file_name()).is_some_and(|n| n.eq_ignore_ascii_case("bin"));
    let l = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase();
    in_bin && (l == "ffmpeg.exe" || l == "ffprobe.exe" || l.ends_with(".dll"))
}

/// The deno zip holds just `deno.exe` at its root.
fn deno_wanted(p: &Path) -> bool {
    p.parent().is_some_and(|d| d.as_os_str().is_empty())
        && p.file_name().is_some_and(|n| n.eq_ignore_ascii_case(engine::exe_name("deno")))
}

/// One engine shipped as a zip on GitHub.
struct ZipEngine {
    label: &'static str,
    release: &'static str,
    asset: &'static str,
    sums: &'static str,
    /// Files to take from the archive (by their path inside it).
    wanted: fn(&Path) -> bool,
    /// The file the app looks for.
    main: &'static str,
    /// Its own folder inside the managed folder.
    sub: &'static str,
    /// How often to look for a newer build of a copy Cuikani installed.
    check_every_days: u64,
    /// Without it yt-dlp still works for many videos, so failing is only a note.
    optional: bool,
}

const FFMPEG: ZipEngine = ZipEngine {
    label: "ffmpeg",
    release: FFMPEG_RELEASE,
    asset: FFMPEG_ASSET,
    sums: FFMPEG_SUMS,
    wanted: ffmpeg_wanted,
    main: "ffmpeg.exe",
    sub: "ffmpeg",
    // New builds come out every day and weigh ~90 MB; MP3 conversion rarely needs them.
    check_every_days: 30,
    optional: false,
};

const DENO: ZipEngine = ZipEngine {
    label: "deno",
    release: DENO_RELEASE,
    asset: DENO_ASSET,
    sums: DENO_SUMS,
    wanted: deno_wanted,
    main: engine::exe_name("deno"),
    sub: "deno",
    check_every_days: 7,
    optional: true,
};

/// Written next to an engine Cuikani installed: which build it is and when we last looked.
const MARKER: &str = "cuikani-install.json";

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// (sha256 of the installed asset, last check in Unix seconds).
fn read_marker(dir: &Path) -> (Option<String>, u64) {
    let v: serde_json::Value = std::fs::read_to_string(dir.join(MARKER))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    (v["sha256"].as_str().map(str::to_string), v["checked"].as_u64().unwrap_or(0))
}

fn write_marker(dir: &Path, sha: &str, checked: u64) {
    let v = serde_json::json!({ "sha256": sha, "checked": checked });
    let _ = std::fs::write(dir.join(MARKER), v.to_string());
}

/// True when the last check is older than `days` (or never happened).
fn due(last_checked: u64, now: u64, days: u64) -> bool {
    now.saturating_sub(last_checked) >= days * 86_400
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Action {
    Install,
    Update,
}

/// Decides what to do with one zip engine at start-up. `found` is where the app found
/// it (if anywhere). Copies the person put elsewhere themselves are never touched.
fn plan(found: Option<&Path>, managed_main: &Path, last_checked: u64, now: u64, days: u64) -> Option<Action> {
    match found {
        None => Some(Action::Install),
        Some(p) if p == managed_main => due(last_checked, now, days).then_some(Action::Update),
        Some(_) => None,
    }
}

/// Installs or updates one zip engine. Ok(true) when new files were put in place.
fn prepare_zip(e: &ZipEngine, managed: &Path, action: Action, st: &Shared, repaint: &dyn Fn()) -> Result<bool, String> {
    let final_dir = managed.join(e.sub);
    set(st, repaint, |s| {
        s.message = match action {
            Action::Install => format!("Buscando {}…", e.label),
            Action::Update => format!("Buscando actualizaciones de {}…", e.label),
        };
        s.fraction = None;
    });
    let (url, sha) = asset(e.release, e.asset, e.sums)?;
    if action == Action::Update && read_marker(&final_dir).0.as_deref() == Some(sha.as_str()) {
        write_marker(&final_dir, &sha, now_secs());
        return Ok(false);
    }
    install_zip(e, managed, &url, &sha, action, st, repaint)?;
    Ok(true)
}

/// Unpacks into a fresh folder and swaps it in whole, so a failed or half-done
/// update never mixes files and the old copy keeps working.
fn install_zip(e: &ZipEngine, managed: &Path, url: &str, sha: &str, action: Action, st: &Shared, repaint: &dyn Fn()) -> Result<(), String> {
    let pid = std::process::id();
    let final_dir = managed.join(e.sub);
    let new_dir = managed.join(format!("{}.new.{pid}", e.sub));
    let old_dir = managed.join(format!("{}.old.{pid}", e.sub));
    let _ = std::fs::remove_dir_all(&new_dir);
    std::fs::create_dir_all(&new_dir).map_err(|e| e.to_string())?;
    let verb = if action == Action::Install { "Descargando" } else { "Actualizando" };
    let zip_path = part(&managed.join(e.asset));
    let result = (|| -> Result<(), String> {
        download(url, &zip_path, sha, &format!("{verb} {}", e.label), st, repaint)?;
        set(st, repaint, |s| {
            s.message = format!("Instalando {}…", e.label);
            s.fraction = None;
        });
        extract(&zip_path, &new_dir, e)?;
        write_marker(&new_dir, sha, now_secs());
        if final_dir.exists() {
            std::fs::rename(&final_dir, &old_dir)
                .map_err(|err| format!("{} está en uso, se actualizará la próxima vez ({err})", e.label))?;
        }
        if let Err(err) = std::fs::rename(&new_dir, &final_dir) {
            let _ = std::fs::rename(&old_dir, &final_dir);
            return Err(err.to_string());
        }
        let _ = std::fs::remove_dir_all(&old_dir);
        Ok(())
    })();
    let _ = std::fs::remove_file(&zip_path);
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&new_dir);
    }
    result
}

/// Removes folders a closed or crashed run left half-done (`<name>.new.<pid>`, `.old.`).
fn clean_leftovers(managed: &Path) {
    let Ok(rd) = std::fs::read_dir(managed) else { return };
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let leftover = [FFMPEG.sub, DENO.sub].iter().any(|s| {
            name.starts_with(&format!("{s}.new.")) || name.starts_with(&format!("{s}.old."))
        });
        if leftover && entry.path().is_dir() {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

fn extract(zip_path: &Path, dir: &Path, e: &ZipEngine) -> Result<(), String> {
    let f = std::fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(f).map_err(|e| e.to_string())?;
    // Wanted files keyed by their bare file name (never a path from the archive,
    // so nothing can be written outside `dir`).
    let mut picked: Vec<(usize, String)> = Vec::new();
    for i in 0..zip.len() {
        let entry = zip.by_index(i).map_err(|e| e.to_string())?;
        if !entry.is_file() {
            continue;
        }
        let Some(p) = entry.enclosed_name() else { continue };
        let Some(name) = p.file_name().and_then(|n| n.to_str()).map(str::to_string) else { continue };
        if (e.wanted)(&p) {
            picked.push((i, name));
        }
    }
    if !picked.iter().any(|(_, n)| n.eq_ignore_ascii_case(e.main)) {
        return Err(format!("el paquete de {} no trae {}", e.label, e.main));
    }
    for (i, name) in picked {
        let mut entry = zip.by_index(i).map_err(|e| e.to_string())?;
        let copy = (|| -> std::io::Result<()> {
            let mut out = std::fs::File::create(dir.join(&name))?;
            std::io::copy(&mut entry, &mut out)?;
            out.flush()?;
            drop(out);
            make_runnable(&dir.join(&name))
        })();
        copy.map_err(|err| format!("{name}: {err}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_checksum_lists() {
        let list = "aa  other.exe\n0123456789abcdef0123456789abcdef0123456789abcdef0123456789ABCDEF *yt-dlp.exe\n";
        assert_eq!(sum_for(list, "yt-dlp.exe").as_deref(), Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"));
        assert_eq!(sum_for(list, "other.exe"), None); // not a real hash
        assert_eq!(sum_for(list, "missing.exe"), None);
    }

    #[test]
    fn picks_only_needed_files() {
        let w = |s: &str| ffmpeg_wanted(Path::new(s));
        assert!(w("ff-win64/bin/ffmpeg.exe") && w("ff-win64/bin/FFPROBE.EXE") && w("ff-win64/bin/avcodec-62.dll"));
        assert!(!w("ff-win64/bin/ffplay.exe") && !w("ff-win64/doc/readme.txt") && !w("ff-win64/lib/x.dll"));
        let deno = engine::exe_name("deno");
        assert!(deno_wanted(Path::new(deno)));
        assert!(!deno_wanted(&Path::new("sub").join(deno)) && !deno_wanted(Path::new("other.exe")));
    }

    /// Real downloads into a throw-away LOCALAPPDATA:
    /// `CUIKANI_TEST_HOME=<dir> cargo test -- --ignored live_setup` (needs internet, ~115 MB).
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn live_setup() {
        let home = std::env::var_os("CUIKANI_TEST_HOME").expect("CUIKANI_TEST_HOME");
        std::env::set_var("LOCALAPPDATA", &home);
        std::env::set_var("PATH", "");
        let st: Shared = Default::default();
        run(None, st.clone(), || {});
        let s = st.lock().unwrap().clone();
        println!("note: {:?}", s.note);
        assert!(!s.running && s.finished);
        let tools = engine::find_tools(None);
        let m = engine::managed_dir().unwrap();
        assert_eq!(tools.ytdlp, Some(m.join("yt-dlp.exe")));
        assert_eq!(tools.ffmpeg, Some(m.join("ffmpeg").join("ffmpeg.exe")));
        assert!(m.join("ffmpeg").join("ffprobe.exe").is_file());
        assert_eq!(tools.deno, Some(m.join("deno").join("deno.exe")));
        assert!(engine::version(&m.join("yt-dlp.exe")).is_some());
        // Second start: nothing missing, so it only asks yt-dlp to update itself.
        run(None, st.clone(), || {});
        println!("second note: {:?}", st.lock().unwrap().note);

        // Our deno looks stale and its check is due: it gets replaced by the new build.
        let deno_dir = m.join("deno");
        write_marker(&deno_dir, "old-build", 0);
        run(None, st.clone(), || {});
        let note = format!("{:?}", st.lock().unwrap().note);
        println!("update note: {note}");
        assert!(note.contains("deno actualizado"), "{note}");
        let (sha, checked) = read_marker(&deno_dir);
        assert_ne!(sha.as_deref(), Some("old-build"));
        assert!(checked > 0);
        assert!(deno_dir.join("deno.exe").is_file());

        // Check due but already the newest build: nothing is downloaded.
        write_marker(&deno_dir, sha.as_deref().unwrap(), 0);
        run(None, st.clone(), || {});
        let note = format!("{:?}", st.lock().unwrap().note);
        assert!(!note.contains("deno"), "{note}");
        assert!(read_marker(&deno_dir).1 > 0);

        // deno running while an update is due: Windows lets the folder be moved, so the
        // update goes ahead; the old folder (still in use) is removed on the next start.
        write_marker(&deno_dir, "old-build", 0);
        let busy = std::process::Command::new(deno_dir.join("deno.exe"))
            .args(["eval", "await new Promise(r => setTimeout(r, 120000))"])
            .spawn()
            .unwrap();
        let mut busy = busy;
        run(None, st.clone(), || {});
        let _ = busy.kill();
        let _ = busy.wait();
        let note = format!("{:?}", st.lock().unwrap().note);
        println!("in-use note: {note}");
        assert!(note.contains("deno actualizado"), "{note}");
        assert!(deno_dir.join("deno.exe").is_file());
        assert!(engine::find_tools(None).deno.is_some());
        run(None, st.clone(), || {}); // next start cleans up
        let leftovers: Vec<_> = std::fs::read_dir(&m).unwrap().flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.contains(".new.") || n.contains(".old."))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
    }

    #[test]
    fn decides_install_or_update() {
        let managed = Path::new(r"C:\L\Cuikani\bin\deno\deno.exe");
        let day = 86_400;
        assert_eq!(plan(None, managed, 0, 100 * day, 7), Some(Action::Install));
        // Our copy: only once the wait is over.
        assert_eq!(plan(Some(managed), managed, 95 * day, 100 * day, 7), None);
        assert_eq!(plan(Some(managed), managed, 93 * day, 100 * day, 7), Some(Action::Update));
        assert_eq!(plan(Some(managed), managed, 0, 100 * day, 7), Some(Action::Update));
        // Someone else's copy (PATH, chosen folder): never touched.
        assert_eq!(plan(Some(Path::new(r"C:\tools\deno.exe")), managed, 0, 100 * day, 7), None);
    }

    #[test]
    fn marker_round_trip() {
        let dir = std::env::temp_dir().join(format!("cuikani-marker-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(read_marker(&dir), (None, 0));
        write_marker(&dir, "abc", 42);
        assert_eq!(read_marker(&dir), (Some("abc".into()), 42));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hashes_like_sha256sum() {
        assert_eq!(hex(&Sha256::digest(b"abc")), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
}
