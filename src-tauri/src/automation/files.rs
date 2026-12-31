//! Finding and opening files, only inside folders the person has granted (D-032: read and open only until Milestone 4).
//! Searches are bounded in depth, entries and time, and never follow links or junctions out of the granted folder.
use super::error::ToolError;
use super::permits::Permits;
use super::windows as wins;
use serde::Serialize;
use std::collections::VecDeque;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, UNIX_EPOCH};

const MAX_DEPTH: usize = 8;
const MAX_VISITED: usize = 20_000;
const MAX_TIME: Duration = Duration::from_secs(3);
const REPARSE_POINT: u32 = 0x400;
const HIDDEN: u32 = 0x2;

/// Never opened: opening them runs code.
const RUNS_CODE: &[&str] = &["exe", "com", "bat", "cmd", "ps1", "psm1", "vbs", "vbe", "js", "jse", "wsf", "wsh", "msi", "msp", "scr", "hta", "cpl", "lnk", "url", "reg", "pif", "appref-ms", "jar", "py", "pyw",
    "chm", "msc", "msix", "msixbundle", "appx", "appxbundle", "appinstaller", "application", "settingcontent-ms", "library-ms", "search-ms", "iso", "img",
    "vhd", "vhdx", "scf", "inf", "ws", "wsc", "sct", "jnlp", "diagcab", "rdp", "xll", "ps1xml", "sh"];

/// Kinds of file a search can ask for. Files of these kinds open without asking; any other kind asks first, because
/// opening it could run something.
pub const KINDS: &[(&str, &[&str])] = &[
    ("pdf", &["pdf"]),
    ("document", &["docx", "doc", "odt", "rtf", "txt", "md", "epub", "xps"]),
    ("spreadsheet", &["xlsx", "xls", "csv", "ods", "tsv"]),
    ("presentation", &["pptx", "ppt", "odp"]),
    ("picture", &["jpg", "jpeg", "png", "gif", "bmp", "webp", "heic", "tif", "tiff"]),
    ("video", &["mp4", "mov", "mkv", "avi", "wmv", "webm"]),
    ("audio", &["mp3", "wav", "m4a", "flac", "ogg", "wma"]),
];

pub fn extensions(kind: &str) -> &'static [&'static str] {
    KINDS.iter().find(|(k, _)| *k == kind).map_or(&[], |(_, e)| e)
}

fn extension(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Opening it would run a program, by its ending.
pub fn runs_code(path: &Path) -> bool {
    RUNS_CODE.contains(&extension(path).as_str())
}

/// A folder, or a file of a kind in `KINDS`.
pub fn known_kind(path: &Path) -> bool {
    let ext = extension(path);
    path.is_dir() || KINDS.iter().any(|(_, e)| e.contains(&ext.as_str()))
}

#[derive(Serialize, Clone, Debug)]
pub struct Found {
    pub path: PathBuf,
    pub is_dir: bool,
    pub size: u64,
    pub modified_ms: i64,
}

#[derive(Serialize, Clone, Debug)]
pub struct Search {
    /// Newest first.
    pub found: Vec<Found>,
    /// How many fitted, those left out of `found` included.
    pub total: usize,
    pub visited: usize,
    /// False when a limit stopped the search before it had looked everywhere.
    pub complete: bool,
}

fn found(path: PathBuf, md: &std::fs::Metadata) -> Found {
    let modified_ms = md.modified().ok().and_then(|m| m.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as i64);
    Found { path, is_dir: md.is_dir(), size: md.len(), modified_ms }
}

/// Files and folders under `root` whose names contain every word of `query`, case ignored. With `extensions` only files
/// of those kinds, with neither words nor kinds every file. The newest `max_results` are returned.
pub fn search(permits: &Permits, root: &Path, query: &str, extensions: &[&str], max_results: usize) -> Result<Search, ToolError> {
    permits.folder(root).ok_or_else(|| ToolError::Denied("EsyPilot has not been allowed to look in this folder".into()))?;
    let root = std::fs::canonicalize(root).map_err(|e| ToolError::NotFound(e.to_string()))?;
    let words: Vec<String> = query.to_lowercase().split_whitespace().map(str::to_string).collect();
    let started = Instant::now();
    let (mut out, mut visited, mut complete) = (Vec::new(), 0, true);
    let mut queue = VecDeque::from([(root, 0usize)]);
    'walk: while let Some((dir, depth)) = queue.pop_front() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            visited += 1;
            if visited > MAX_VISITED || started.elapsed() > MAX_TIME {
                complete = false;
                break 'walk;
            }
            // DirEntry metadata does not follow links, so a junction is seen as itself and never entered.
            let Ok(md) = e.metadata() else { continue };
            if md.file_attributes() & (REPARSE_POINT | HIDDEN) != 0 {
                continue;
            }
            let name = e.file_name().to_string_lossy().to_lowercase();
            let kind = if extensions.is_empty() { !words.is_empty() || !md.is_dir() } else { !md.is_dir() && extensions.contains(&extension(&e.path()).as_str()) };
            if kind && words.iter().all(|w| name.contains(w)) {
                out.push(found(e.path(), &md));
            }
            if md.is_dir() {
                if depth + 1 < MAX_DEPTH {
                    queue.push_back((e.path(), depth + 1));
                } else {
                    complete = false;
                }
            }
        }
    }
    out.sort_by_key(|f| std::cmp::Reverse(f.modified_ms));
    let total = out.len();
    out.truncate(max_results);
    Ok(Search { found: out, total, visited, complete })
}

/// The Recent items Windows keeps: how many shortcuts were read, and the targets inside granted folders, newest first.
/// Targets outside granted folders are counted, never returned.
pub fn recent(permits: &Permits) -> Result<(usize, Vec<Found>), ToolError> {
    let targets = super::apps::sta(|| unsafe {
        use windows::core::Interface;
        use windows::Win32::System::Com::{CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READ};
        use windows::Win32::UI::Shell::{IShellLinkW, SHGetKnownFolderPath, ShellLink, FOLDERID_Recent, KF_FLAG_DEFAULT};
        let p = SHGetKnownFolderPath(&FOLDERID_Recent, KF_FLAG_DEFAULT, None).map_err(|e| e.to_string())?;
        let folder = PathBuf::from(p.to_string().unwrap_or_default());
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as _));
        let mut out = Vec::new();
        for e in std::fs::read_dir(&folder).map_err(|e| e.to_string())?.flatten() {
            if e.path().extension().is_none_or(|x| !x.eq_ignore_ascii_case("lnk")) {
                continue;
            }
            let Ok(link) = CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER) else { continue };
            let Ok(file) = link.cast::<IPersistFile>() else { continue };
            if file.Load(&windows::core::HSTRING::from(e.path().as_os_str()), STGM_READ).is_err() {
                continue;
            }
            let mut buf = [0u16; 1024];
            // No Resolve call: a missing target is skipped, Windows is not asked to go looking for it.
            if link.GetPath(&mut buf, std::ptr::null_mut(), 0).is_ok() {
                let n = buf.iter().position(|&c| c == 0).unwrap_or(0);
                if n > 0 {
                    out.push(PathBuf::from(String::from_utf16_lossy(&buf[..n])));
                }
            }
        }
        Ok::<_, String>(out)
    }).map_err(ToolError::Failed)?;
    let total = targets.len();
    let mut mine: Vec<Found> = targets.into_iter()
        .filter(|t| permits.folder(t).is_some())
        .filter_map(|t| std::fs::metadata(&t).ok().map(|md| found(t, &md)))
        .collect();
    mine.sort_by_key(|f| std::cmp::Reverse(f.modified_ms));
    Ok((total, mine))
}

/// The checks before opening, kept apart so they can be tested without opening anything.
pub fn may_open(permits: &Permits, path: &Path) -> Result<(), ToolError> {
    if permits.folder(path).is_none() {
        let parent_granted = path.parent().and_then(|p| permits.folder(p)).is_some();
        return Err(if parent_granted && !path.exists() {
            ToolError::NotFound(format!("{} does not exist", path.display()))
        } else {
            ToolError::Denied("EsyPilot has not been allowed to use this folder".into())
        });
    }
    let ext = extension(path);
    if path.is_file() && runs_code(path) {
        return Err(ToolError::Denied(format!("EsyPilot does not open .{ext} files, because opening them runs a program")));
    }
    Ok(())
}

/// Opens the file or folder with its default app and waits for a new window. `None` if no new window showed up in
/// time (the app may have reused a window, so this is "done, not verified").
pub fn open(permits: &Permits, path: &Path, within: Duration) -> Result<Option<wins::WindowInfo>, ToolError> {
    may_open(permits, path)?;
    let before: Vec<isize> = wins::list().iter().map(|w| w.hwnd).collect();
    let file = path.to_path_buf();
    super::apps::sta(move || unsafe {
        use windows::core::{HSTRING, PCWSTR};
        use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW};
        let f = HSTRING::from(file.as_os_str());
        let mut info = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            // Some apps, Excel among them, are told the file after the call; this thread ends at once, so Windows must wait.
            fMask: SEE_MASK_FLAG_NO_UI | SEE_MASK_NOASYNC,
            lpVerb: windows::core::w!("open"),
            lpFile: PCWSTR(f.as_ptr()),
            nShow: windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL.0,
            ..Default::default()
        };
        ShellExecuteExW(&mut info).map_err(|e| ToolError::Failed(format!("Windows could not open it: {e}")))
    })?;
    let end = Instant::now() + within;
    while Instant::now() < end {
        if let Some(w) = wins::list().into_iter().find(|w| !before.contains(&w.hwnd)) {
            return Ok(Some(w));
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_stays_inside_and_skips_junctions() {
        let base = std::env::temp_dir().join(format!("esypilot-files-{}", std::process::id()));
        let root = base.join("granted");
        let outside = base.join("outside");
        std::fs::create_dir_all(root.join("a").join("b")).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        for p in [root.join("Q3 report.txt"), root.join("a").join("b").join("report final.docx"), root.join("notes.txt"), outside.join("report secret.txt")] {
            std::fs::write(p, "x").unwrap();
        }
        let junction = std::process::Command::new("cmd").args(["/C", "mklink", "/J"]).arg(root.join("link")).arg(&outside).output().map(|o| o.status.success()).unwrap_or(false);
        let p = Permits { apps: vec![], folders: vec![(root.clone(), false)], pointer: false };
        let s = search(&p, &root, "REPORT", &[], 50).unwrap();
        let mut names: Vec<String> = s.found.iter().map(|f| f.path.file_name().unwrap().to_string_lossy().into_owned()).collect();
        names.sort();
        assert_eq!(names, ["Q3 report.txt", "report final.docx"], "junction created: {junction}");
        assert!(s.complete);
        assert!(matches!(search(&p, &outside, "report", &[], 50), Err(ToolError::Denied(_))));
        assert!(matches!(may_open(&p, &outside.join("report secret.txt")), Err(ToolError::Denied(_))));
        assert!(matches!(may_open(&p, &root.join("missing.txt")), Err(ToolError::NotFound(_))));
        std::fs::write(root.join("run.cmd"), "echo").unwrap();
        assert!(matches!(may_open(&p, &root.join("run.cmd")), Err(ToolError::Denied(_))));
        assert!(may_open(&p, &root.join("notes.txt")).is_ok());
        // By kind, newest first, more than fit counted.
        for (i, name) in ["old.pdf", "new.PDF", "middle.pdf"].iter().enumerate() {
            let f = std::fs::File::create(root.join("a").join(name)).unwrap();
            f.set_modified(std::time::SystemTime::now() - Duration::from_secs([300, 100, 200][i])).unwrap();
        }
        let s = search(&p, &root, "", extensions("pdf"), 2).unwrap();
        let names: Vec<_> = s.found.iter().map(|f| f.path.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!((names, s.total), (vec!["new.PDF".to_string(), "middle.pdf".into()], 3));
        assert_eq!(search(&p, &root, "report", extensions("document"), 9).unwrap().total, 2);
        assert!(known_kind(&root) && known_kind(&root.join("x.PDF")) && !known_kind(&root.join("x.xlsm")) && !known_kind(&root.join("x")));
        let _ = std::fs::remove_dir(root.join("link"));
        let _ = std::fs::remove_dir_all(&base);
    }
}
