//! Gets the engines ready at start-up: downloads yt-dlp and ffmpeg into the app's own
//! folder (%LOCALAPPDATA%\Cuikani\bin) when they are missing, and updates yt-dlp.
//! Every download is checked against the SHA-256 GitHub publishes for that release
//! before it is used; a file that does not match is thrown away.

use crate::engine;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const YTDLP_RELEASE: &str = "https://api.github.com/repos/yt-dlp/yt-dlp/releases/latest";
const YTDLP_ASSET: &str = "yt-dlp.exe";
const YTDLP_SUMS: &str = "SHA2-256SUMS";
/// FFmpeg built by the yt-dlp team for yt-dlp ("shared": smaller download, exe + DLLs).
const FFMPEG_RELEASE: &str = "https://api.github.com/repos/yt-dlp/FFmpeg-Builds/releases/tags/latest";
const FFMPEG_ASSET: &str = "ffmpeg-master-latest-win64-gpl-shared.zip";
const FFMPEG_SUMS: &str = "checksums.sha256";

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
        (None, None) => problems.push("No se encontró la carpeta LOCALAPPDATA".into()),
    }

    if tools.ffmpeg.is_none() {
        if let Some(d) = &dir {
            match install_ffmpeg(&d.join("ffmpeg"), &st, repaint) {
                Ok(()) => note = Some(note.map_or("ffmpeg descargado".into(), |n| format!("{n} · ffmpeg descargado"))),
                Err(e) => problems.push(format!("No se pudo descargar ffmpeg: {e}")),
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
    let target = dir.join(YTDLP_ASSET);
    let tmp = part(&target);
    download(&url, &tmp, &sha, "Descargando yt-dlp", st, repaint)?;
    std::fs::rename(&tmp, &target).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })
}

/// True for the files Cuikani needs from the ffmpeg zip's `bin` folder.
fn wanted(file_name: &str) -> bool {
    let l = file_name.to_ascii_lowercase();
    l == "ffmpeg.exe" || l == "ffprobe.exe" || l.ends_with(".dll")
}

fn install_ffmpeg(dir: &Path, st: &Shared, repaint: &dyn Fn()) -> Result<(), String> {
    set(st, repaint, |s| s.message = "Buscando ffmpeg…".into());
    let (url, sha) = asset(FFMPEG_RELEASE, FFMPEG_ASSET, FFMPEG_SUMS)?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let zip_path = part(&dir.join(FFMPEG_ASSET));
    download(&url, &zip_path, &sha, "Descargando ffmpeg", st, repaint)?;
    set(st, repaint, |s| {
        s.message = "Instalando ffmpeg…".into();
        s.fraction = None;
    });
    let result = extract_ffmpeg(&zip_path, dir);
    let _ = std::fs::remove_file(&zip_path);
    result
}

fn extract_ffmpeg(zip_path: &Path, dir: &Path) -> Result<(), String> {
    let f = std::fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(f).map_err(|e| e.to_string())?;
    // Everything in <root>/bin/ that we want, keyed by its bare file name (never a path
    // from the archive, so nothing can be written outside `dir`).
    let mut picked: Vec<(usize, String)> = Vec::new();
    for i in 0..zip.len() {
        let entry = zip.by_index(i).map_err(|e| e.to_string())?;
        if !entry.is_file() {
            continue;
        }
        let Some(p) = entry.enclosed_name() else { continue };
        let in_bin = p.parent().and_then(|d| d.file_name()).is_some_and(|n| n.eq_ignore_ascii_case("bin"));
        let Some(name) = p.file_name().and_then(|n| n.to_str()).map(str::to_string) else { continue };
        if in_bin && wanted(&name) {
            picked.push((i, name));
        }
    }
    if !picked.iter().any(|(_, n)| n.eq_ignore_ascii_case("ffmpeg.exe")) {
        return Err("el paquete de ffmpeg no trae ffmpeg.exe".into());
    }
    // ffmpeg.exe last: once it is in place, everything it needs is already there.
    picked.sort_by_key(|(_, n)| n.eq_ignore_ascii_case("ffmpeg.exe"));
    for (i, name) in picked {
        let mut entry = zip.by_index(i).map_err(|e| e.to_string())?;
        let target = dir.join(&name);
        let tmp = part(&target);
        let copy = (|| -> std::io::Result<()> {
            let mut out = std::fs::File::create(&tmp)?;
            std::io::copy(&mut entry, &mut out)?;
            out.flush()?;
            drop(out);
            std::fs::rename(&tmp, &target)
        })();
        if let Err(e) = copy {
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("{name}: {e}"));
        }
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
        assert!(wanted("ffmpeg.exe") && wanted("FFPROBE.EXE") && wanted("avcodec-62.dll"));
        assert!(!wanted("ffplay.exe") && !wanted("readme.txt"));
    }

    /// Real downloads into a throw-away LOCALAPPDATA:
    /// `CUIKANI_TEST_HOME=<dir> cargo test -- --ignored live_setup` (needs internet, ~115 MB).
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
        assert!(engine::version(&m.join("yt-dlp.exe")).is_some());
        // Second start: nothing missing, so it only asks yt-dlp to update itself.
        run(None, st.clone(), || {});
        println!("second note: {:?}", st.lock().unwrap().note);
    }

    #[test]
    fn hashes_like_sha256sum() {
        assert_eq!(hex(&Sha256::digest(b"abc")), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
}
