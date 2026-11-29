use anyhow::{anyhow, Context, Result};
use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
};
use tempfile::TempDir;
use walkdir::WalkDir;

#[derive(Clone, Debug)]
pub struct Frame {
    pub key: String,
    pub path: PathBuf,
}

pub struct Inputs {
    pub frames: Vec<Frame>,
    // Retain temporary extraction storage until processing has ended.
    _temp: TempDir,
}

pub fn discover(paths: &[PathBuf], password: Option<&str>) -> Result<Inputs> {
    let temp = make_tempdir()?;
    let mut frames = Vec::new();
    let mut serial = 0usize;
    for path in paths {
        let metadata = fs::metadata(path).with_context(|| format!("cannot inspect input {}", path.display()))?;
        if metadata.is_dir() {
            for entry in WalkDir::new(path).follow_links(false).into_iter() {
                let entry = match entry {
                    Ok(e) => e,
                    Err(e) => return Err(anyhow!("directory scan failed at {}: {e}", e.path().unwrap_or(path).display())),
                };
                let p = entry.path();
                if entry.file_type().is_dir() { continue; }
                if entry.file_type().is_file() && !is_junk_path(p) && is_image(p) {
                    let len = entry.metadata().with_context(|| format!("cannot inspect {}", p.display()))?.len();
                    if len > 0 {
                        frames.push(Frame { key: normalized(&p.to_string_lossy()), path: p.to_path_buf() });
                    }
                }
            }
        } else if is_junk_path(path) {
            continue;
        } else if is_image(path) {
            if metadata.len() == 0 { continue; }
            frames.push(Frame { key: normalized(&path.to_string_lossy()), path: path.clone() });
        } else if is_zip(path) {
            collect_zip(path, password, &temp, &mut frames, &mut serial)?;
        } else if is_7z(path) {
            collect_7z(path, password, &temp, &mut frames, &mut serial)?;
        } else {
            return Err(anyhow!("unsupported input {}: expected an image, directory, .zip, or .7z", path.display()));
        }
    }
    frames.sort_by(|a, b| natord::compare_ignore_case(&a.key, &b.key));
    if frames.is_empty() { return Err(anyhow!("no valid, non-empty supported images found; check the input paths and formats")); }
    Ok(Inputs { frames, _temp: temp })
}

fn make_tempdir() -> Result<TempDir> {
    if let Ok(dir) = tempfile::Builder::new().prefix("satak_").tempdir() { return Ok(dir); }
    let cwd = std::env::current_dir().context("cannot determine current directory for temporary fallback")?;
    tempfile::Builder::new().prefix(&format!(".satak_tmp_{}-", std::process::id())).tempdir_in(cwd)
        .context("cannot create a scoped fallback temporary directory; check current-directory permissions and free disk space")
}

fn collect_zip(path: &Path, password: Option<&str>, temp: &TempDir, frames: &mut Vec<Frame>, serial: &mut usize) -> Result<()> {
    let file = File::open(path).with_context(|| format!("cannot open ZIP {}", path.display()))?;
    let mut archive = zip::ZipArchive::new(file).with_context(|| format!("corrupted ZIP archive {}", path.display()))?;
    for index in 0..archive.len() {
        let mut member = match password {
            Some(pwd) => archive.by_index_decrypt(index, pwd.as_bytes()),
            None => archive.by_index(index),
        }.with_context(|| format!("cannot read entry {index} in {}; check archive integrity/password", path.display()))?;
        let name = normalized(member.name());
        if member.is_dir() || junk_name(&name) || !is_image(Path::new(&name)) || member.size() == 0 { continue; }
        *serial += 1;
        let dest = temp.path().join(format!("member_{:08}.{}", *serial, extension(&name)));
        let mut output = File::create(&dest).with_context(|| format!("cannot create temporary frame for {}::{name}", path.display()))?;
        std::io::copy(&mut member, &mut output).with_context(|| format!("cannot extract {}::{name}; check archive integrity/password", path.display()))?;
        output.flush()?;
        frames.push(Frame { key: format!("{}::{name}", normalized(&path.to_string_lossy())), path: dest });
    }
    Ok(())
}

fn collect_7z(path: &Path, password: Option<&str>, temp: &TempDir, frames: &mut Vec<Frame>, serial: &mut usize) -> Result<()> {
    let pwd = password.map(sevenz_rust2::Password::from).unwrap_or_else(sevenz_rust2::Password::empty);
    let mut reader = sevenz_rust2::ArchiveReader::open(path, pwd).with_context(|| format!("cannot open 7z archive {}; check integrity and password", path.display()))?;
    reader.for_each_entries(|entry, data| {
        let name = normalized(&entry.name);
        if entry.is_directory || !entry.has_stream || entry.size == 0 || junk_name(&name) || !is_image(Path::new(&name)) {
            return Ok(true);
        }
        *serial += 1;
        let dest = temp.path().join(format!("member_{:08}.{}", *serial, extension(&name)));
        let mut output = File::create(&dest).map_err(sevenz_rust2::Error::from)?;
        std::io::copy(data, &mut output).map_err(sevenz_rust2::Error::from)?;
        output.flush().map_err(sevenz_rust2::Error::from)?;
        frames.push(Frame { key: format!("{}::{name}", normalized(&path.to_string_lossy())), path: dest });
        Ok(true)
    }).with_context(|| format!("failed decoding entries from 7z archive {}", path.display()))?;
    Ok(())
}

fn normalized(s: &str) -> String { s.replace('\\', "/") }
fn extension(s: &str) -> String { Path::new(s).extension().and_then(|x| x.to_str()).unwrap_or("img").to_ascii_lowercase() }
fn is_zip(p: &Path) -> bool { p.extension().and_then(|s| s.to_str()).is_some_and(|s| s.eq_ignore_ascii_case("zip")) }
fn is_7z(p: &Path) -> bool { p.extension().and_then(|s| s.to_str()).is_some_and(|s| s.eq_ignore_ascii_case("7z")) }
fn is_image(p: &Path) -> bool { p.extension().and_then(|s| s.to_str()).is_some_and(|s| matches!(s.to_ascii_lowercase().as_str(), "jpg"|"jpeg"|"tif"|"tiff"|"dng"|"png"|"webp"|"bmp")) }
fn is_junk_path(p: &Path) -> bool { junk_name(&normalized(&p.to_string_lossy())) }
fn junk_name(name: &str) -> bool {
    name.split('/').any(|part| part.starts_with('.') || part.eq_ignore_ascii_case("__MACOSX"))
        || name.rsplit('/').next().is_some_and(|n| n.starts_with("._") || n.eq_ignore_ascii_case("Thumbs.db") || n.eq_ignore_ascii_case("desktop.ini"))
}
