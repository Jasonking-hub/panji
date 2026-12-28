//! Only the project's latest stable GitHub release can supply an update.
use serde_json::{Value, json};
use std::{
    env, fs,
    io::{self, Read, Write},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::OpenOptionsExt,
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    ptr,
};
use windows_sys::Win32::{
    Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash},
    Storage::FileSystem::{
        FILE_SHARE_READ, GetFileVersionInfoSizeW, GetFileVersionInfoW, ReplaceFileW,
        VS_FIXEDFILEINFO, VerQueryValueW,
    },
    System::SystemInformation::GetSystemDirectoryW,
};

const CURRENT: &str = env!("CARGO_PKG_VERSION");
const API: &str = "https://api.github.com/repos/Jasonking-hub/panji/releases/latest";
const PACKAGE: &str = "Panji-windows-x64.zip";
const INVALID: &str = "更新信息不完整或无法验证，请稍后重试。";

#[derive(Clone, Debug)]
pub struct Release {
    version: String,
    url: String,
    size: u64,
    sha256: String,
}

fn version(s: &str) -> Option<[u16; 3]> {
    let mut parts = s.split('.');
    let mut number = || {
        let p = parts.next()?;
        let n = p.parse::<u16>().ok()?;
        (p == n.to_string()).then_some(n)
    };
    let v = [number()?, number()?, number()?];
    parts.next().is_none().then_some(v)
}

fn parse(data: &Value, current: &str) -> Result<Option<Release>, String> {
    let tag = data["tag_name"].as_str().ok_or(INVALID)?;
    let name = tag.strip_prefix('v').ok_or(INVALID)?;
    if data["draft"] != false || data["prerelease"] != false {
        return Err(INVALID.into());
    }
    if version(name).ok_or(INVALID)? <= version(current).ok_or(INVALID)? {
        return Ok(None);
    }
    let url = format!(
        "{}/releases/download/{tag}/{PACKAGE}",
        env!("CARGO_PKG_REPOSITORY")
    );
    let asset = data["assets"]
        .as_array()
        .ok_or(INVALID)?
        .iter()
        .find(|a| {
            a["name"] == PACKAGE && a["state"] == "uploaded" && a["browser_download_url"] == url
        })
        .ok_or(INVALID)?;
    let size = asset["size"]
        .as_u64()
        .filter(|s| (1..=32 * 1024 * 1024).contains(s))
        .ok_or(INVALID)?;
    let sha256 = asset["digest"]
        .as_str()
        .and_then(|s| s.strip_prefix("sha256:"))
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or(INVALID)?;
    Ok(Some(Release {
        version: name.into(),
        url,
        size,
        sha256: sha256.into(),
    }))
}

// Use the Windows utilities by absolute path, never a copy in the scanned directory.
fn system_tool(name: &str) -> io::Result<Command> {
    let mut buf = [0u16; 260];
    let n = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if n == 0 || n >= buf.len() {
        return Err(io::Error::last_os_error());
    }
    let dir = PathBuf::from(std::ffi::OsString::from_wide(&buf[..n]));
    let mut cmd = Command::new(dir.join(name));
    cmd.current_dir(dir)
        .creation_flags(0x08000000)
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    Ok(cmd)
}

fn output(cmd: &mut Command, limit: u64) -> io::Result<Vec<u8>> {
    let mut child = cmd.stdout(Stdio::piped()).spawn()?;
    let mut bytes = Vec::new();
    let read = child
        .stdout
        .take()
        .unwrap()
        .take(limit + 1)
        .read_to_end(&mut bytes);
    let status = child.wait()?;
    if read? > limit as usize || !status.success() {
        return Err(io::Error::other("invalid response"));
    }
    Ok(bytes)
}

fn get(url: &str, limit: u64) -> Result<Vec<u8>, String> {
    let mut cmd = system_tool("curl.exe").map_err(|_| "找不到 Windows 系统目录。")?;
    cmd.args([
        "-q",
        "-fsS",
        "--proto",
        "=https",
        "--connect-timeout",
        "8",
        "--user-agent",
        concat!("Panji/", env!("CARGO_PKG_VERSION")),
    ]);
    if url == API {
        cmd.args(["--max-time", "15"]);
    } else {
        cmd.args([
            "-L",
            "--max-redirs",
            "5",
            "--proto-redir",
            "=https",
            "--max-time",
            "90",
        ]);
    }
    output(cmd.arg(url), limit)
        .map_err(|_| "无法从 GitHub 获取更新，请检查网络和系统 curl.exe 后重试。".into())
}

pub fn check() -> Result<Option<Release>, String> {
    let bytes = get(API, 1024 * 1024)?;
    parse(
        &serde_json::from_slice(&bytes).map_err(|_| INVALID)?,
        CURRENT,
    )
}

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}

fn file_version(path: &Path) -> Option<[u16; 3]> {
    let path = wide(path);
    // The fixed file information lives in the buffer until we copy the version numbers.
    unsafe {
        let len = GetFileVersionInfoSizeW(path.as_ptr(), ptr::null_mut());
        if len == 0 || len > 1024 * 1024 {
            return None;
        }
        let mut buf = vec![0u8; len as usize];
        if GetFileVersionInfoW(path.as_ptr(), 0, len, buf.as_mut_ptr().cast()) == 0 {
            return None;
        }
        let mut info = ptr::null_mut();
        let mut size = 0;
        if VerQueryValueW(
            buf.as_ptr().cast(),
            windows_sys::w!("\\"),
            &mut info,
            &mut size,
        ) == 0
            || info.is_null()
            || (size as usize) < size_of::<VS_FIXEDFILEINFO>()
        {
            return None;
        }
        let v = info.cast::<VS_FIXEDFILEINFO>().read_unaligned();
        Some([
            (v.dwFileVersionMS >> 16) as u16,
            v.dwFileVersionMS as u16,
            (v.dwFileVersionLS >> 16) as u16,
        ])
    }
}

fn replace(current: &Path, next: &Path, backup: &Path) -> io::Result<()> {
    // ReplaceFile keeps the previous binary on the same volume until restart succeeds.
    if unsafe {
        ReplaceFileW(
            wide(current).as_ptr(),
            wide(next).as_ptr(),
            wide(backup).as_ptr(),
            0,
            ptr::null(),
            ptr::null(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

impl Release {
    pub fn notice(&self, error: Option<&str>) -> Value {
        json!({"state":"available","version":self.version,"size":self.size,"error":error})
    }
    fn verify(&self, zip: &[u8]) -> Result<(), String> {
        let mut digest = [0u8; 32];
        if zip.len() as u64 != self.size
            || unsafe {
                BCryptHash(
                    BCRYPT_SHA256_ALG_HANDLE,
                    ptr::null(),
                    0,
                    zip.as_ptr(),
                    zip.len() as u32,
                    digest.as_mut_ptr(),
                    32,
                )
            } != 0
            || !self.sha256.eq_ignore_ascii_case(
                &digest
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect::<String>(),
            )
        {
            return Err("更新包大小或 SHA-256 校验失败，已停止更新。".into());
        }
        Ok(())
    }

    fn extract(&self, zip: &[u8], dir: &Path) -> Result<PathBuf, String> {
        self.verify(zip)?;
        let archive = dir.join("update.zip");
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .share_mode(FILE_SHARE_READ)
            .open(&archive)
            .map_err(|e| e.to_string())?;
        file.write_all(zip).map_err(|e| e.to_string())?;
        // Only stream the program to stdout. No archive-controlled paths are written.
        let exe = system_tool("tar.exe")
            .and_then(|mut tar| {
                output(
                    tar.args(["-xOf"]).arg(&archive).arg("盘迹.exe"),
                    64 * 1024 * 1024,
                )
            })
            .map_err(|_| "无法解压更新包，请检查系统 tar.exe。")?;
        let next = dir.join("panji.exe");
        fs::File::create_new(&next)
            .and_then(|mut f| f.write_all(&exe))
            .map_err(|e| e.to_string())?;
        if file_version(&next) != version(&self.version) {
            return Err("程序版本与发布版本不一致，已停止更新。".into());
        }
        Ok(next)
    }

    pub fn install(&self) -> Result<(), String> {
        let current = env::current_exe().map_err(|e| e.to_string())?;
        let zip = get(&self.url, self.size)?;
        self.apply(&current, &zip, |path| {
            Command::new(path).spawn().map(|_| ())
        })
    }

    fn apply(
        &self,
        current: &Path,
        zip: &[u8],
        start: impl FnOnce(&Path) -> io::Result<()>,
    ) -> Result<(), String> {
        let old = file_version(current).ok_or("无法确认当前程序版本。")?;
        if old != version(CURRENT).unwrap() || Some(old) >= version(&self.version) {
            return Err("程序版本已变化，请重启后再试。".into());
        }
        let dir = current.with_extension(format!("update-{}", std::process::id()));
        fs::create_dir(&dir).map_err(|_| "无法在程序目录创建临时文件，请确认已解压且目录可写。")?;
        let backup = current.with_extension(format!("v{CURRENT}.bak"));
        let result = (|| {
            let next = self.extract(zip, &dir)?;
            if backup.symlink_metadata().is_ok() {
                return Err(format!("备份已存在，请先移走 {}", backup.display()));
            }
            if let Err(e) = replace(current, &next, &backup) {
                if matches!(current.try_exists(), Ok(false)) && backup.is_file() {
                    fs::rename(&backup, current)
                        .map_err(|_| format!("替换失败，请从 {} 还原。", backup.display()))?;
                }
                return Err(format!("无法替换程序，请关闭其他盘迹窗口后重试。{e}"));
            }
            if start(current).is_err() {
                // The backup is our running image, so restore it with a rename (no write access).
                fs::rename(&backup, current)
                    .map_err(|_| format!("无法重启，请从 {} 还原。", backup.display()))?;
                return Err("新版无法启动，已恢复原版本。".into());
            }
            Ok(())
        })();
        let _ = fs::remove_file(dir.join("update.zip"));
        let _ = fs::remove_file(dir.join("panji.exe"));
        let _ = fs::remove_dir(&dir);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const HASH: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    fn metadata() -> Value {
        json!({
            "tag_name":"v1.10.0","draft":false,"prerelease":false,
            "assets":[{"name":PACKAGE,"size":3,"state":"uploaded",
            "browser_download_url":format!("{}/releases/download/v1.10.0/{PACKAGE}",env!("CARGO_PKG_REPOSITORY")),
            "digest":format!("sha256:{HASH}")}]
        })
    }

    #[test]
    fn only_newer_stable_official_packages() {
        let data = metadata();
        for current in ["1.10.0", "2.0.0"] {
            assert!(parse(&data, current).unwrap().is_none());
        }
        let r = parse(&data, "1.9.9").unwrap().unwrap();
        r.verify(b"abc").unwrap();
        assert!(r.verify(b"abd").is_err());
        assert!(r.verify(b"a").is_err());
        for key in ["digest", "state", "size", "name", "browser_download_url"] {
            let mut bad = data.clone();
            bad["assets"][0][key] = json!("https://other.invalid/file.zip");
            assert!(parse(&bad, "1.0.0").is_err());
        }
        for key in ["draft", "prerelease"] {
            let mut bad = data.clone();
            bad[key] = json!(true);
            assert!(parse(&bad, "1.0.0").is_err());
        }
        for tag in ["v1.2", "v1.3.0-rc", "v1.2.3.4", "v1.2.3/..", "v+1.2.3"] {
            assert_eq!(version(&tag[1..]), None);
        }
    }

    #[test]
    fn replace_and_rollback_preserve_old_bytes() {
        let tmp = tempfile::tempdir().unwrap();
        let current = tmp.path().join("盘迹.exe");
        let next = tmp.path().join("新版本.exe");
        let backup = tmp.path().join("盘迹.bak");
        fs::write(&current, "old").unwrap();
        fs::write(&next, "new").unwrap();
        replace(&current, &next, &backup).unwrap();
        assert_eq!(fs::read(&current).unwrap(), b"new");
        assert_eq!(fs::read(&backup).unwrap(), b"old");
        fs::rename(&backup, &current).unwrap();
        assert_eq!(fs::read(&current).unwrap(), b"old");
    }

    #[test]
    #[ignore = "fetches the public release, verifies and extracts it without running it"]
    fn github_release() {
        let data: Value = serde_json::from_slice(&get(API, 1024 * 1024).unwrap()).unwrap();
        let r = parse(&data, "0.0.0").unwrap().unwrap();
        let zip = get(&r.url, r.size).unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let file = r.extract(&zip, tmp.path()).unwrap();
        assert_eq!(file_version(&file), version(&r.version));
        println!("Verified {} ({} bytes)", r.version, r.size);
    }
}
