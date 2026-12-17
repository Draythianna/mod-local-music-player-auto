//! Multi-root path discovery for Local Music Player (Auto-Bridge).
//!
//! Works under both `viper.exe` (patched game executable) and `viper.asi` inside external
//! runtimes/launchers (VODKA, VIctory, Darner, Leila, Scarlett, etc.).
//!
//! Strictly `#![no_std]` in release builds (`imports = 0`): all Win32 functions are resolved
//! dynamically from `kernel32.dll` / `kernelbase.dll` via `viper::host::resolve_proc`.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

#[cfg(not(test))]
use core::ffi::c_void;
#[cfg(not(test))]
use viper::host;

pub const DEFAULT_MOD_SUBDIR: &str = "mods\\local-music";
pub const DEFAULT_MUSIC_SUBDIR: &str = "mods\\local-music\\music";

/// Result of resolving a configured or default folder across candidate roots.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedDir {
    pub path: String,
    pub reason: &'static str,
    pub searched: Vec<String>,
}

/// Returns `true` for Windows drive-letter paths (`C:\...`, `D:/...`) and UNC paths (`\\server\...`).
pub fn is_absolute_windows_path(path: &str) -> bool {
    let b = path.as_bytes();
    if b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')
    {
        return true;
    }
    if b.len() >= 2 && ((b[0] == b'\\' && b[1] == b'\\') || (b[0] == b'/' && b[1] == b'/')) {
        return true;
    }
    false
}

/// Normalizes slashes to `\` and strips trailing separators (keeping drive roots like `C:\`).
pub fn normalize_dir(path: &str) -> String {
    let mut s: String = path
        .trim()
        .trim_matches('"')
        .chars()
        .map(|c| if c == '/' { '\\' } else { c })
        .collect();
    while s.len() > 3 && s.ends_with('\\') {
        s.pop();
    }
    s
}

/// Returns the parent directory of a file or folder path.
pub fn parent_dir(path: &str) -> Option<String> {
    let norm = normalize_dir(path);
    if norm.len() <= 3 {
        return None;
    }
    let idx = norm.rfind('\\')?;
    if idx == 0 {
        return None;
    }
    if idx == 2 && norm.as_bytes().get(1) == Some(&b':') {
        return Some(norm[..=idx].to_string());
    }
    Some(norm[..idx].to_string())
}

/// Joins a base directory and a relative subpath with normalized `\` separators.
pub fn join_path(base: &str, rel: &str) -> String {
    let base = normalize_dir(base);
    let rel: String = rel
        .trim()
        .trim_start_matches(['\\', '/'])
        .chars()
        .map(|c| if c == '/' { '\\' } else { c })
        .collect();
    if base.is_empty() {
        return rel;
    }
    if rel.is_empty() {
        return base;
    }
    if base.ends_with('\\') {
        format!("{base}{rel}")
    } else {
        format!("{base}\\{rel}")
    }
}

/// Returns `true` if `name` has an audio file extension supported by the MCI bridge.
pub fn has_supported_audio_ext(name: &str) -> bool {
    let Some((_, ext)) = name.rsplit_once('.') else {
        return false;
    };
    ext.eq_ignore_ascii_case("mp3")
        || ext.eq_ignore_ascii_case("wav")
        || ext.eq_ignore_ascii_case("wma")
}

fn ends_with_exe_like(path: &str) -> bool {
    let Some((_, ext)) = path.rsplit_once('.') else {
        return false;
    };
    ext.eq_ignore_ascii_case("exe")
        || ext.eq_ignore_ascii_case("viper")
        || ext.eq_ignore_ascii_case("xex")
}

/// Converts a raw config value (either an exe path or a folder path) into a normalized directory.
pub fn dir_from_exe_or_dir(raw: &str) -> Option<String> {
    let norm = normalize_dir(raw);
    if norm.is_empty() || !is_absolute_windows_path(&norm) {
        return None;
    }
    if ends_with_exe_like(&norm) {
        parent_dir(&norm)
    } else {
        Some(norm)
    }
}

/// Unescapes TOML basic-string / JSON string escapes needed for Windows paths (`\\`, `\/`, `\"`).
fn unescape_quoted(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('\\') => out.push('\\'),
                Some('"') => out.push('"'),
                Some('/') => out.push('/'),
                Some('t') => out.push('\t'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Parses a `key = "value"` or `key = 'value'` entry from a TOML file (zero-panic, `no_std`).
pub fn parse_toml_path_key(text: &str, keys: &[&str]) -> Option<String> {
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('[') {
            continue;
        }
        let Some((k, v)) = trimmed.split_once('=') else {
            continue;
        };
        let key = k.trim();
        if !keys.iter().any(|wanted| key.eq_ignore_ascii_case(wanted)) {
            continue;
        }
        let v = v.trim();
        let val = if let Some(rest) = v.strip_prefix('"') {
            let mut raw = String::new();
            let mut escaped = false;
            for c in rest.chars() {
                if escaped {
                    raw.push('\\');
                    raw.push(c);
                    escaped = false;
                } else if c == '\\' {
                    escaped = true;
                } else if c == '"' {
                    break;
                } else {
                    raw.push(c);
                }
            }
            unescape_quoted(&raw)
        } else if let Some(rest) = v.strip_prefix('\'') {
            rest.split('\'').next().unwrap_or("").to_string()
        } else {
            v.split('#').next().unwrap_or("").trim().to_string()
        };
        if let Some(dir) = dir_from_exe_or_dir(&val) {
            return Some(dir);
        }
    }
    None
}

/// Parses a `"key": "value"` string entry from a JSON config file (zero-panic, `no_std`).
pub fn parse_json_path_key(text: &str, keys: &[&str]) -> Option<String> {
    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    while i < len {
        if bytes[i] != b'"' {
            i += 1;
            continue;
        }
        let key_start = i + 1;
        i += 1;
        let mut esc = false;
        while i < len {
            let b = bytes[i];
            if esc {
                esc = false;
            } else if b == b'\\' {
                esc = true;
            } else if b == b'"' {
                break;
            }
            i += 1;
        }
        if i >= len {
            break;
        }
        let key = &text[key_start..i];
        i += 1; // skip closing '"'

        let mut j = i;
        while j < len && bytes[j].is_ascii_whitespace() {
            j += 1;
        }
        if j >= len || bytes[j] != b':' {
            continue;
        }
        j += 1;
        while j < len && bytes[j].is_ascii_whitespace() {
            j += 1;
        }
        if j >= len || bytes[j] != b'"' {
            continue;
        }
        let val_start = j + 1;
        j += 1;
        let mut val_esc = false;
        while j < len {
            let b = bytes[j];
            if val_esc {
                val_esc = false;
            } else if b == b'\\' {
                val_esc = true;
            } else if b == b'"' {
                break;
            }
            j += 1;
        }
        if j >= len {
            break;
        }
        let raw_val = &text[val_start..j];
        i = j + 1;

        if keys.iter().any(|wanted| key.eq_ignore_ascii_case(wanted)) {
            let unescaped = unescape_quoted(raw_val);
            if let Some(dir) = dir_from_exe_or_dir(&unescaped) {
                return Some(dir);
            }
        }
    }
    None
}

/// Parses a plain single-line directory/exe file such as `game-dir.txt`.
pub fn parse_plain_dir_file(text: &str) -> Option<String> {
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some(dir) = dir_from_exe_or_dir(trimmed) {
            return Some(dir);
        }
    }
    None
}

/// Extracts candidate game directories from the process command line (skipping argv[0]).
///
/// External runtimes like VIctory, VODKA, Darner, or Scarlett receive the GTA VI `.exe`
/// path on the command line (e.g. `victory.exe run "D:\GTA VI\game_xsx.exe" --execute`).
pub fn parse_cmdline_game_dirs(cmdline: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    for c in cmdline.chars() {
        match c {
            '"' => {
                in_quotes = !in_quotes;
            }
            ch if ch.is_ascii_whitespace() && !in_quotes => {
                if !cur.is_empty() {
                    tokens.push(core::mem::take(&mut cur));
                }
            }
            ch => cur.push(ch),
        }
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }

    let mut out = Vec::new();
    for tok in tokens.into_iter().skip(1) {
        let candidate = tok
            .split_once('=')
            .map(|(_, rhs)| rhs)
            .unwrap_or(tok.as_str());
        let norm = normalize_dir(candidate);
        if is_absolute_windows_path(&norm) && ends_with_exe_like(&norm) {
            if let Some(parent) = parent_dir(&norm) {
                push_unique_dir(&mut out, parent);
            }
        }
    }
    out
}

pub fn push_unique_dir(list: &mut Vec<String>, dir: String) {
    let norm = normalize_dir(&dir);
    if norm.is_empty() {
        return;
    }
    if !list.iter().any(|existing| existing.eq_ignore_ascii_case(&norm)) {
        list.push(norm);
    }
}

/// Strips a leading `mods\` or `mods/` prefix (case-insensitive) from a relative path.
fn strip_mods_prefix(rel: &str) -> Option<&str> {
    let trimmed = rel.trim().trim_start_matches(['\\', '/']);
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 5
        && bytes[..4].eq_ignore_ascii_case(b"mods")
        && (bytes[4] == b'\\' || bytes[4] == b'/')
    {
        Some(&trimmed[5..])
    } else {
        None
    }
}

/// Builds the ordered, case-insensitively deduplicated list of candidate directories for `rel`.
pub fn build_candidate_dirs(
    rel: &str,
    roots: &[String],
    viper_mods_dir: Option<&str>,
) -> Vec<String> {
    let mut out = Vec::new();
    for root in roots {
        let joined = join_path(root, rel);
        push_unique_dir(&mut out, joined);
    }
    if let Some(mods_dir) = viper_mods_dir {
        if let Some(after_mods) = strip_mods_prefix(rel) {
            let joined = join_path(mods_dir, after_mods);
            push_unique_dir(&mut out, joined);
        }
    }
    out
}

/// Smart 3-tier folder resolution:
/// 1. Explicit absolute path -> use directly.
/// 2. First candidate `<root>\<rel>` containing supported content (`has_content`).
/// 3. First candidate `<root>\<rel>` that already exists as a directory (`is_dir`).
/// 4. First candidate that can be created (`create_dir`), preferring `exe_dir` then `viper_home`.
pub fn select_dir_with<FContent, FExists, FCreate>(
    configured: &str,
    default_rel: &str,
    roots: &[String],
    viper_mods_dir: Option<&str>,
    mut has_content: FContent,
    mut is_dir: FExists,
    mut create_dir: FCreate,
) -> ResolvedDir
where
    FContent: FnMut(&str) -> bool,
    FExists: FnMut(&str) -> bool,
    FCreate: FnMut(&str) -> bool,
{
    let raw = configured.trim();
    let effective = if raw.is_empty() { default_rel } else { raw };

    if is_absolute_windows_path(effective) {
        let norm = normalize_dir(effective);
        return ResolvedDir {
            searched: vec![norm.clone()],
            path: norm,
            reason: "absolute",
        };
    }

    let candidates = build_candidate_dirs(effective, roots, viper_mods_dir);

    for cand in &candidates {
        if has_content(cand) {
            return ResolvedDir {
                path: cand.clone(),
                reason: "has-tracks",
                searched: candidates,
            };
        }
    }

    for cand in &candidates {
        if is_dir(cand) {
            return ResolvedDir {
                path: cand.clone(),
                reason: "existing-dir",
                searched: candidates,
            };
        }
    }

    for cand in &candidates {
        if create_dir(cand) {
            return ResolvedDir {
                path: cand.clone(),
                reason: "created-default",
                searched: candidates,
            };
        }
    }

    let fallback = candidates
        .first()
        .cloned()
        .unwrap_or_else(|| normalize_dir(effective));
    ResolvedDir {
        path: fallback,
        reason: "fallback",
        searched: candidates,
    }
}

// =================================================================================================
// Win32 dynamic filesystem & environment queries (no_std, zero static imports)
// =================================================================================================

#[cfg(not(test))]
mod win {
    use super::*;

    type Handle = *mut c_void;
    const INVALID_HANDLE: Handle = (-1isize) as Handle;
    const INVALID_FILE_ATTRIBUTES: u32 = u32::MAX;
    const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
    const GENERIC_READ: u32 = 0x8000_0000;
    const FILE_SHARE_READ_WRITE_DELETE: u32 = 0x0000_0007;
    const OPEN_EXISTING: u32 = 3;
    const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;

    type GetModuleFileNameWFn = unsafe extern "system" fn(*mut c_void, *mut u16, u32) -> u32;
    type GetCurrentDirectoryWFn = unsafe extern "system" fn(u32, *mut u16) -> u32;
    type GetEnvironmentVariableWFn = unsafe extern "system" fn(*const u16, *mut u16, u32) -> u32;
    type GetCommandLineWFn = unsafe extern "system" fn() -> *const u16;
    type GetFileAttributesWFn = unsafe extern "system" fn(*const u16) -> u32;
    type CreateDirectoryWFn = unsafe extern "system" fn(*const u16, *mut c_void) -> i32;
    type FindFirstFileWFn = unsafe extern "system" fn(*const u16, *mut Win32FindDataW) -> Handle;
    type FindNextFileWFn = unsafe extern "system" fn(Handle, *mut Win32FindDataW) -> i32;
    type FindCloseFn = unsafe extern "system" fn(Handle) -> i32;
    type CreateFileWFn =
        unsafe extern "system" fn(*const u16, u32, u32, *mut c_void, u32, u32, Handle) -> Handle;
    type ReadFileFn =
        unsafe extern "system" fn(Handle, *mut u8, u32, *mut u32, *mut c_void) -> i32;
    type CloseHandleFn = unsafe extern "system" fn(Handle) -> i32;

    #[repr(C)]
    struct FileTime {
        low: u32,
        high: u32,
    }

    #[repr(C)]
    struct Win32FindDataW {
        file_attributes: u32,
        creation_time: FileTime,
        last_access_time: FileTime,
        last_write_time: FileTime,
        file_size_high: u32,
        file_size_low: u32,
        reserved0: u32,
        reserved1: u32,
        file_name: [u16; 260],
        alternate_file_name: [u16; 14],
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(core::iter::once(0)).collect()
    }

    unsafe fn kernel32<T: Copy>(name: &str) -> Option<T> {
        let p = host::resolve_proc("kernel32.dll", name)
            .or_else(|| host::resolve_proc("kernelbase.dll", name))?;
        Some(core::mem::transmute_copy::<*const c_void, T>(&p))
    }

    pub fn exe_dir() -> Option<String> {
        unsafe {
            let f: GetModuleFileNameWFn = kernel32("GetModuleFileNameW")?;
            let mut buf = [0u16; 1024];
            let n = f(core::ptr::null_mut(), buf.as_mut_ptr(), buf.len() as u32) as usize;
            if n == 0 || n >= buf.len() {
                return None;
            }
            let full = String::from_utf16_lossy(&buf[..n]);
            parent_dir(&full)
        }
    }

    pub fn cwd_dir() -> Option<String> {
        unsafe {
            let f: GetCurrentDirectoryWFn = kernel32("GetCurrentDirectoryW")?;
            let mut buf = [0u16; 1024];
            let n = f(buf.len() as u32, buf.as_mut_ptr()) as usize;
            if n == 0 || n >= buf.len() {
                return None;
            }
            let dir = normalize_dir(&String::from_utf16_lossy(&buf[..n]));
            if dir.is_empty() { None } else { Some(dir) }
        }
    }

    pub fn env_var(name: &str) -> Option<String> {
        unsafe {
            let f: GetEnvironmentVariableWFn = kernel32("GetEnvironmentVariableW")?;
            let wname = wide(name);
            let mut buf = [0u16; 1024];
            let n = f(wname.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) as usize;
            if n == 0 || n >= buf.len() {
                return None;
            }
            let val = String::from_utf16_lossy(&buf[..n]);
            let trimmed = val.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
    }

    pub fn command_line() -> Option<String> {
        unsafe {
            let f: GetCommandLineWFn = kernel32("GetCommandLineW")?;
            let p = f();
            if p.is_null() {
                return None;
            }
            let mut len = 0usize;
            while len < 4096 && *p.add(len) != 0 {
                len += 1;
            }
            if len == 0 {
                return None;
            }
            Some(String::from_utf16_lossy(core::slice::from_raw_parts(p, len)))
        }
    }

    pub fn is_dir(path: &str) -> bool {
        unsafe {
            let Some(f) = kernel32::<GetFileAttributesWFn>("GetFileAttributesW") else {
                return false;
            };
            let wp = wide(path);
            let attrs = f(wp.as_ptr());
            attrs != INVALID_FILE_ATTRIBUTES && (attrs & FILE_ATTRIBUTE_DIRECTORY) != 0
        }
    }

    pub fn is_file(path: &str) -> bool {
        unsafe {
            let Some(f) = kernel32::<GetFileAttributesWFn>("GetFileAttributesW") else {
                return false;
            };
            let wp = wide(path);
            let attrs = f(wp.as_ptr());
            attrs != INVALID_FILE_ATTRIBUTES && (attrs & FILE_ATTRIBUTE_DIRECTORY) == 0
        }
    }

    pub fn ensure_dir_all(path: &str) -> bool {
        let norm = normalize_dir(path);
        if norm.is_empty() {
            return false;
        }
        if is_dir(&norm) {
            return true;
        }
        unsafe {
            let Some(mkdir) = kernel32::<CreateDirectoryWFn>("CreateDirectoryW") else {
                return false;
            };
            let bytes = norm.as_bytes();
            let start = if bytes.len() >= 3 && bytes[1] == b':' {
                3
            } else if norm.starts_with("\\\\") {
                // Skip \\server\share\
                let rest = &norm[2..];
                match rest.find('\\') {
                    Some(s1) => match rest[s1 + 1..].find('\\') {
                        Some(s2) => 2 + s1 + 1 + s2 + 1,
                        None => return is_dir(&norm),
                    },
                    None => return false,
                }
            } else {
                0
            };
            let mut idx = start;
            while idx < bytes.len() {
                if bytes[idx] == b'\\' {
                    let prefix = &norm[..idx];
                    if !prefix.is_empty() && !is_dir(prefix) {
                        let wp = wide(prefix);
                        mkdir(wp.as_ptr(), core::ptr::null_mut());
                    }
                }
                idx += 1;
            }
            let wp = wide(&norm);
            mkdir(wp.as_ptr(), core::ptr::null_mut());
            is_dir(&norm)
        }
    }

    pub fn read_text_file(path: &str, max_bytes: usize) -> Option<String> {
        unsafe {
            let create: CreateFileWFn = kernel32("CreateFileW")?;
            let read: ReadFileFn = kernel32("ReadFile")?;
            let close: CloseHandleFn = kernel32("CloseHandle")?;
            let wp = wide(path);
            let h = create(
                wp.as_ptr(),
                GENERIC_READ,
                FILE_SHARE_READ_WRITE_DELETE,
                core::ptr::null_mut(),
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                core::ptr::null_mut(),
            );
            if h.is_null() || h == INVALID_HANDLE {
                return None;
            }
            let mut out = Vec::new();
            let mut chunk = [0u8; 4096];
            while out.len() < max_bytes {
                let want = (max_bytes - out.len()).min(chunk.len()) as u32;
                let mut got: u32 = 0;
                let ok = read(h, chunk.as_mut_ptr(), want, &mut got, core::ptr::null_mut());
                if ok == 0 || got == 0 {
                    break;
                }
                out.extend_from_slice(&chunk[..got as usize]);
            }
            close(h);
            Some(String::from_utf8_lossy(&out).into_owned())
        }
    }

    pub fn dir_has_supported_audio(dir: &str) -> bool {
        if !is_dir(dir) {
            return false;
        }
        unsafe {
            let Some(find_first) = kernel32::<FindFirstFileWFn>("FindFirstFileW") else {
                return false;
            };
            let Some(find_next) = kernel32::<FindNextFileWFn>("FindNextFileW") else {
                return false;
            };
            let Some(find_close) = kernel32::<FindCloseFn>("FindClose") else {
                return false;
            };
            let pattern = wide(&join_path(dir, "*"));
            let mut data: Win32FindDataW = core::mem::zeroed();
            let h = find_first(pattern.as_ptr(), &mut data);
            if h.is_null() || h == INVALID_HANDLE {
                return false;
            }
            let mut found = false;
            loop {
                if (data.file_attributes & FILE_ATTRIBUTE_DIRECTORY) == 0 {
                    let len = data
                        .file_name
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(data.file_name.len());
                    let name = String::from_utf16_lossy(&data.file_name[..len]);
                    if has_supported_audio_ext(&name) {
                        found = true;
                        break;
                    }
                }
                if find_next(h, &mut data) == 0 {
                    break;
                }
            }
            find_close(h);
            found
        }
    }

    fn scan_config_dir_for_game_dir(cfg_dir: &str, out: &mut Vec<String>) {
        const TOML_FILES: [&str; 4] = [
            ".viper-update-state.toml",
            "config.toml",
            "settings.toml",
            "viper.toml",
        ];
        const TOML_KEYS: [&str; 4] = ["game_exe", "game_dir", "game_path", "gameDir"];
        for file in TOML_FILES {
            let path = join_path(cfg_dir, file);
            if let Some(text) = read_text_file(&path, 64 * 1024) {
                if let Some(dir) = parse_toml_path_key(&text, &TOML_KEYS) {
                    push_unique_dir(out, dir);
                }
            }
        }

        const JSON_FILES: [&str; 3] = [
            "settings.json",
            "viper-launcher.json",
            "launcher-config.json",
        ];
        const JSON_KEYS: [&str; 5] = [
            "game_exe",
            "game_dir",
            "gameDir",
            "game_path",
            "gamePath",
        ];
        for file in JSON_FILES {
            let path = join_path(cfg_dir, file);
            if let Some(text) = read_text_file(&path, 64 * 1024) {
                if let Some(dir) = parse_json_path_key(&text, &JSON_KEYS) {
                    push_unique_dir(out, dir);
                }
            }
        }

        if let Some(text) = read_text_file(&join_path(cfg_dir, "game-dir.txt"), 4096) {
            if let Some(dir) = parse_plain_dir_file(&text) {
                push_unique_dir(out, dir);
            }
        }
    }

    pub fn collect_candidate_roots() -> (Vec<String>, Option<String>) {
        let mut roots = Vec::new();

        // 1. Process executable directory (<game_dir> under viper.exe; <runtime_exe_dir> under viper.asi).
        let exe = exe_dir();
        if let Some(ref d) = exe {
            push_unique_dir(&mut roots, d.clone());
        }

        // 2. Game executable directory passed on the runtime command line (VODKA/VIctory/Darner/etc.).
        if let Some(cmdline) = command_line() {
            for d in parse_cmdline_game_dirs(&cmdline) {
                push_unique_dir(&mut roots, d);
            }
        }

        // 3. VIper Home (%VIPER_HOME% else %LOCALAPPDATA%\VIper) and configured game directory.
        let viper_home = env_var("VIPER_HOME").or_else(|| {
            env_var("LOCALAPPDATA").map(|la| join_path(&la, "VIper"))
        });

        let mut configured_game_dirs = Vec::new();
        if let Some(ref vh) = viper_home {
            scan_config_dir_for_game_dir(vh, &mut configured_game_dirs);
        }
        if let Some(ref ed) = exe {
            scan_config_dir_for_game_dir(ed, &mut configured_game_dirs);
        }
        if let Some(appdata) = env_var("APPDATA") {
            let vodka_cfg = join_path(&appdata, "com.larp.launcher");
            scan_config_dir_for_game_dir(&vodka_cfg, &mut configured_game_dirs);
        }
        if let Some(larp_dir) = env_var("LARP_GAME_DIR") {
            if let Some(d) = dir_from_exe_or_dir(&larp_dir) {
                push_unique_dir(&mut configured_game_dirs, d);
            }
        }
        for d in configured_game_dirs {
            push_unique_dir(&mut roots, d);
        }

        // 4. VIper Home itself (%VIPER_HOME% or %LOCALAPPDATA%\VIper).
        if let Some(vh) = viper_home {
            push_unique_dir(&mut roots, vh);
        }

        // 5. VIPER_MODS_DIR parent (and raw mods dir returned separately for direct mods\ joining).
        let viper_mods_dir = env_var("VIPER_MODS_DIR").map(|d| normalize_dir(&d));
        if let Some(ref md) = viper_mods_dir {
            if let Some(parent) = parent_dir(md) {
                push_unique_dir(&mut roots, parent);
            }
        }

        // 6. Current working directory.
        if let Some(cwd) = cwd_dir() {
            push_unique_dir(&mut roots, cwd);
        }

        (roots, viper_mods_dir)
    }

    pub fn resolve_music_dir(configured: &str) -> ResolvedDir {
        let (roots, viper_mods_dir) = collect_candidate_roots();
        select_dir_with(
            configured,
            DEFAULT_MUSIC_SUBDIR,
            &roots,
            viper_mods_dir.as_deref(),
            dir_has_supported_audio,
            is_dir,
            ensure_dir_all,
        )
    }

    /// Finds the exact `mods\local-music` directory where `g.write_mod_file` extracted
    /// `run_bridge.bat` and `game.pid`, so the launched Python bridge shares the same IPC folder.
    pub fn resolve_mod_dir_for_bridge(expected_pid: Option<u32>) -> (Option<String>, Vec<String>) {
        let (roots, viper_mods_dir) = collect_candidate_roots();
        let candidates =
            build_candidate_dirs(DEFAULT_MOD_SUBDIR, &roots, viper_mods_dir.as_deref());

        if let Some(pid) = expected_pid {
            let pid_str = format!("{pid}");
            for cand in &candidates {
                let bat = join_path(cand, "run_bridge.bat");
                let pid_file = join_path(cand, "game.pid");
                if is_file(&bat) {
                    if let Some(txt) = read_text_file(&pid_file, 64) {
                        if txt.trim() == pid_str {
                            return (Some(cand.clone()), candidates);
                        }
                    }
                }
            }
        }

        for cand in &candidates {
            if is_file(&join_path(cand, "run_bridge.bat")) {
                return (Some(cand.clone()), candidates);
            }
        }

        (None, candidates)
    }
}

#[cfg(not(test))]
pub use win::{resolve_mod_dir_for_bridge, resolve_music_dir};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn absolute_windows_paths_detected() {
        assert!(is_absolute_windows_path("C:\\Music"));
        assert!(is_absolute_windows_path("d:/GTA/tracks"));
        assert!(is_absolute_windows_path("\\\\NAS\\Music"));
        assert!(!is_absolute_windows_path("mods\\local-music\\music"));
        assert!(!is_absolute_windows_path("music"));
        assert!(!is_absolute_windows_path(""));
    }

    #[test]
    fn parse_toml_game_exe_extracts_parent_dir() {
        let toml = r#"
# VIper launcher state
beta = true
game_exe = "D:\\Games\\GTA VI\\game_xsx.exe"
"#;
        assert_eq!(
            parse_toml_path_key(toml, &["game_exe", "game_dir"]).as_deref(),
            Some("D:\\Games\\GTA VI")
        );

        let literal = "game_exe = 'E:\\GTA6\\game_xsx.exe'\n";
        assert_eq!(
            parse_toml_path_key(literal, &["game_exe"]).as_deref(),
            Some("E:\\GTA6")
        );
    }

    #[test]
    fn parse_json_game_dir_handles_escapes() {
        let json = r#"{"paths": {"gameDir": "F:\\VODKA\\GTA VI", "cacheDir": "C:\\temp"}}"#;
        assert_eq!(
            parse_json_path_key(json, &["game_dir", "gameDir"]).as_deref(),
            Some("F:\\VODKA\\GTA VI")
        );

        let json_exe = r#"{"gamePath": "G:\\Games\\GTA6\\game_xsx.exe"}"#;
        assert_eq!(
            parse_json_path_key(json_exe, &["gamePath"]).as_deref(),
            Some("G:\\Games\\GTA6")
        );
    }

    #[test]
    fn parse_cmdline_extracts_game_dir_and_skips_runtime_exe() {
        let cmd = "\"C:\\Runtimes\\VODKA\\vodka.exe\" run \"D:\\GTA VI\\game_xsx.exe\" --execute";
        assert_eq!(parse_cmdline_game_dirs(cmd), vec!["D:\\GTA VI".to_string()]);

        let cmd_viper = "victory.exe E:\\GTAVI\\game_xsx.viper --fullscreen";
        assert_eq!(
            parse_cmdline_game_dirs(cmd_viper),
            vec!["E:\\GTAVI".to_string()]
        );
    }

    #[test]
    fn parse_plain_dir_file_trims_and_handles_exe() {
        assert_eq!(
            parse_plain_dir_file("# comment\n  D:\\GTA VI\\game_xsx.exe \n").as_deref(),
            Some("D:\\GTA VI")
        );
        assert_eq!(
            parse_plain_dir_file("D:\\GTA VI\\\n").as_deref(),
            Some("D:\\GTA VI")
        );
    }

    #[test]
    fn candidate_dirs_deduplicate_case_insensitively_and_support_viper_mods_dir() {
        let roots = vec![
            "C:\\VODKA\\".to_string(),
            "c:/vodka".to_string(),
            "D:\\GTA VI".to_string(),
            "D:\\ViperHome\\AppData\\Local\\VIper".to_string(),
        ];
        let cands = build_candidate_dirs(
            DEFAULT_MUSIC_SUBDIR,
            &roots,
            Some("X:\\CustomMods"),
        );
        assert_eq!(
            cands,
            vec![
                "C:\\VODKA\\mods\\local-music\\music",
                "D:\\GTA VI\\mods\\local-music\\music",
                "D:\\ViperHome\\AppData\\Local\\VIper\\mods\\local-music\\music",
                "X:\\CustomMods\\local-music\\music",
            ]
        );
    }

    #[test]
    fn select_dir_prefers_absolute_then_content_then_existing_then_writable() {
        let roots = vec![
            "C:\\VODKA".to_string(),
            "D:\\GTA VI".to_string(),
            "D:\\ViperHome\\AppData\\Local\\VIper".to_string(),
        ];

        // 1. Absolute path always wins unchanged
        let abs = select_dir_with(
            "E:\\My MP3s\\",
            DEFAULT_MUSIC_SUBDIR,
            &roots,
            None,
            |_| false,
            |_| false,
            |_| false,
        );
        assert_eq!(abs.path, "E:\\My MP3s");
        assert_eq!(abs.reason, "absolute");

        // 2. Folder with actual tracks wins over empty existing folder in exe_dir
        let with_tracks = select_dir_with(
            "",
            DEFAULT_MUSIC_SUBDIR,
            &roots,
            None,
            |p| p.eq_ignore_ascii_case("D:\\GTA VI\\mods\\local-music\\music"),
            |p| p.eq_ignore_ascii_case("C:\\VODKA\\mods\\local-music\\music"),
            |_| true,
        );
        assert_eq!(with_tracks.path, "D:\\GTA VI\\mods\\local-music\\music");
        assert_eq!(with_tracks.reason, "has-tracks");

        // 3. When no folder has tracks yet, first existing directory wins
        let existing = select_dir_with(
            "",
            DEFAULT_MUSIC_SUBDIR,
            &roots,
            None,
            |_| false,
            |p| p.eq_ignore_ascii_case("D:\\ViperHome\\AppData\\Local\\VIper\\mods\\local-music\\music"),
            |_| true,
        );
        assert_eq!(
            existing.path,
            "D:\\ViperHome\\AppData\\Local\\VIper\\mods\\local-music\\music"
        );
        assert_eq!(existing.reason, "existing-dir");

        // 4. Read-only exe_dir falls back to writable viper_home when creating default
        let created = select_dir_with(
            "",
            DEFAULT_MUSIC_SUBDIR,
            &roots,
            None,
            |_| false,
            |_| false,
            |p| p.contains("VIper"),
        );
        assert_eq!(
            created.path,
            "D:\\ViperHome\\AppData\\Local\\VIper\\mods\\local-music\\music"
        );
        assert_eq!(created.reason, "created-default");
    }

    #[test]
    fn supported_audio_extensions_case_insensitive() {
        assert!(has_supported_audio_ext("ViceCity.MP3"));
        assert!(has_supported_audio_ext("track.wav"));
        assert!(has_supported_audio_ext("song.Wma"));
        assert!(!has_supported_audio_ext("readme.txt"));
        assert!(!has_supported_audio_ext("noext"));
    }
}
