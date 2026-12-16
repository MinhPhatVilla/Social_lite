use sha2::{Digest, Sha256};
use std::env;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::FALSE;
use windows_sys::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetOption, WinHttpSetTimeouts, INTERNET_DEFAULT_HTTPS_PORT, INTERNET_DEFAULT_HTTP_PORT,
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_OPTION_REDIRECT_POLICY,
    WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_STATUS_CODE,
};

use crate::to_wide;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const RELEASES_PAGE_URL: &str = "https://github.com/MinhPhatVilla/Social_lite/releases/latest";
const LATEST_RELEASE_API_URL: &str =
    "https://api.github.com/repos/MinhPhatVilla/Social_lite/releases/latest";
const MAX_DOWNLOAD_BYTES: usize = 50 * 1024 * 1024;

#[derive(Debug, Clone, Copy)]
pub struct UpdateConfig {
    pub asset_name: &'static str,
    pub user_agent_prefix: &'static str,
    pub current_version: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub tag: String,
    pub notes: Vec<String>,
    download_url: String,
    digest: String,
    size: u64,
}

fn parse_url(url: &str) -> Result<(bool, String, u16, String), String> {
    let (https, rest) = if let Some(r) = url.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = url.strip_prefix("http://") {
        (false, r)
    } else {
        return Err("Unsupported URL scheme".to_string());
    };

    let (host_port, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };

    let default_port = if https {
        INTERNET_DEFAULT_HTTPS_PORT
    } else {
        INTERNET_DEFAULT_HTTP_PORT
    };

    let (host, port) = match host_port.rsplit_once(':') {
        Some((h, p)) => (h.to_string(), p.parse::<u16>().unwrap_or(default_port)),
        None => (host_port.to_string(), default_port),
    };

    Ok((https, host, port, path.to_string()))
}

/// Performs an HTTPS GET request using Windows native WinHTTP (zero extra TLS/HTTP crate overhead).
fn winhttp_get(url: &str, user_agent: &str, accept_json: bool) -> Result<Vec<u8>, String> {
    let (https, host, port, path) = parse_url(url)?;

    let agent = to_wide(user_agent);
    let wide_host = to_wide(&host);
    let wide_path = to_wide(&path);
    let method = to_wide("GET");
    let headers = if accept_json {
        to_wide("Accept: application/vnd.github+json\r\n")
    } else {
        to_wide("Accept: application/octet-stream\r\n")
    };

    unsafe {
        let session = WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        );
        if session.is_null() {
            return Err("WinHttpOpen failed".to_string());
        }

        WinHttpSetTimeouts(session, 8000, 10000, 15000, 30000);
        let mut redirect_policy: u32 = WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP;
        let _ = WinHttpSetOption(
            session,
            WINHTTP_OPTION_REDIRECT_POLICY,
            (&mut redirect_policy as *mut u32).cast(),
            std::mem::size_of::<u32>() as u32,
        );

        let connect = WinHttpConnect(session, wide_host.as_ptr(), port, 0);
        if connect.is_null() {
            WinHttpCloseHandle(session);
            return Err("WinHttpConnect failed".to_string());
        }

        let flags = if https { WINHTTP_FLAG_SECURE } else { 0 };
        let request = WinHttpOpenRequest(
            connect,
            method.as_ptr(),
            wide_path.as_ptr(),
            null(),
            null(),
            null(),
            flags,
        );
        if request.is_null() {
            WinHttpCloseHandle(connect);
            WinHttpCloseHandle(session);
            return Err("WinHttpOpenRequest failed".to_string());
        }

        let sent = WinHttpSendRequest(request, headers.as_ptr(), u32::MAX, null(), 0, 0, 0);
        if sent == FALSE || WinHttpReceiveResponse(request, null_mut()) == FALSE {
            WinHttpCloseHandle(request);
            WinHttpCloseHandle(connect);
            WinHttpCloseHandle(session);
            return Err("Không kết nối được tới GitHub".to_string());
        }

        let mut status_code: u32 = 0;
        let mut status_len: u32 = std::mem::size_of::<u32>() as u32;
        let ok_status = WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&mut status_code as *mut u32).cast(),
            &mut status_len,
            null_mut(),
        );
        if ok_status == FALSE || status_code != 200 {
            WinHttpCloseHandle(request);
            WinHttpCloseHandle(connect);
            WinHttpCloseHandle(session);
            return Err(format!("GitHub trả về mã HTTP {}", status_code));
        }

        let mut body = Vec::new();
        loop {
            let mut avail: u32 = 0;
            if WinHttpQueryDataAvailable(request, &mut avail) == FALSE {
                WinHttpCloseHandle(request);
                WinHttpCloseHandle(connect);
                WinHttpCloseHandle(session);
                return Err("Mất kết nối khi tải bản cập nhật.".into());
            }
            if avail == 0 {
                break;
            }
            if body.len().saturating_add(avail as usize) > MAX_DOWNLOAD_BYTES {
                WinHttpCloseHandle(request);
                WinHttpCloseHandle(connect);
                WinHttpCloseHandle(session);
                return Err("File tải về vượt quá giới hạn an toàn".to_string());
            }

            let mut chunk = vec![0u8; avail as usize];
            let mut read: u32 = 0;
            if WinHttpReadData(request, chunk.as_mut_ptr().cast(), avail, &mut read) == FALSE
                || read == 0
            {
                WinHttpCloseHandle(request);
                WinHttpCloseHandle(connect);
                WinHttpCloseHandle(session);
                return Err("Tải chưa hoàn tất. Vui lòng thử lại.".into());
            }
            chunk.truncate(read as usize);
            body.extend_from_slice(&chunk);
        }

        WinHttpCloseHandle(request);
        WinHttpCloseHandle(connect);
        WinHttpCloseHandle(session);
        Ok(body)
    }
}

pub fn parse_semver(version: &str) -> Option<(u32, u32, u32)> {
    let clean = version
        .trim()
        .trim_start_matches(['v', 'V'])
        .split(['-', '+'])
        .next()?;
    let mut parts = clean.split('.');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u32>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u32>().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer_version(latest_tag: &str, current: &str) -> bool {
    match (parse_semver(latest_tag), parse_semver(current)) {
        (Some(latest), Some(curr)) => latest > curr,
        _ => false,
    }
}

// Only display short, plain-text changelog items, not the install instructions.
pub fn release_notes(body: &str) -> Vec<String> {
    let mut notes = Vec::new();
    for line in body.lines().map(str::trim) {
        let Some(item) = ["- ", "* ", "• "]
            .iter()
            .find_map(|prefix| line.strip_prefix(prefix))
        else {
            continue;
        };
        let text: String = item
            .chars()
            .filter(|c| !c.is_control() && !matches!(c, '*' | '`'))
            .take(160)
            .collect();
        if !text.trim().is_empty() {
            notes.push(text.trim().to_string());
        }
        if notes.len() == 3 {
            break;
        }
    }
    notes
}

pub fn parse_release_json(json: &str, asset_name: &str) -> Result<Option<ReleaseInfo>, String> {
    let data: serde_json::Value =
        serde_json::from_str(json).map_err(|_| "Phản hồi GitHub không hợp lệ.")?;
    if data["draft"] == true || data["prerelease"] == true {
        return Ok(None);
    }
    let tag = data["tag_name"]
        .as_str()
        .ok_or("Thiếu phiên bản phát hành.")?;
    let clean = tag.strip_prefix('v').unwrap_or(tag);
    if clean.len() > 32
        || clean.split('.').count() != 3
        || !clean
            .split('.')
            .all(|p| p.bytes().all(|b| b.is_ascii_digit()) && p.parse::<u32>().is_ok())
    {
        return Err("Số phiên bản không hợp lệ.".into());
    }
    let Some(asset) = data["assets"]
        .as_array()
        .and_then(|assets| assets.iter().find(|a| a["name"] == asset_name))
    else {
        return Ok(None);
    };
    let download_url = format!(
        "https://github.com/MinhPhatVilla/Social_lite/releases/download/{tag}/{asset_name}"
    );
    if asset["browser_download_url"] != download_url {
        return Err("Đường dẫn tải bản cập nhật không đúng.".into());
    }
    let digest = asset["digest"]
        .as_str()
        .and_then(|s| s.strip_prefix("sha256:"))
        .filter(|s| s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit()))
        .ok_or("Không có mã SHA-256 hợp lệ cho bản cập nhật.")?;
    let size = asset["size"]
        .as_u64()
        .filter(|n| (100_000..=MAX_DOWNLOAD_BYTES as u64).contains(n))
        .ok_or("Kích thước bản cập nhật không hợp lệ.")?;
    Ok(Some(ReleaseInfo {
        tag: tag.to_string(),
        notes: release_notes(data["body"].as_str().unwrap_or_default()),
        download_url,
        digest: digest.to_ascii_lowercase(),
        size,
    }))
}

pub fn check_latest_release(cfg: &UpdateConfig) -> Result<Option<ReleaseInfo>, String> {
    let ua = format!("{}/{}", cfg.user_agent_prefix, cfg.current_version);
    let bytes = winhttp_get(LATEST_RELEASE_API_URL, &ua, true)?;
    let json = std::str::from_utf8(&bytes).map_err(|_| "Phản hồi GitHub không hợp lệ.")?;
    Ok(parse_release_json(json, cfg.asset_name)?
        .filter(|info| is_newer_version(&info.tag, cfg.current_version)))
}

fn verify_download(info: &ReleaseInfo, bytes: &[u8]) -> Result<(), String> {
    if bytes.len() as u64 != info.size
        || !bytes.starts_with(b"MZ")
        || format!("{:x}", Sha256::digest(bytes)) != info.digest
    {
        return Err(
            "Tệp tải xuống không khớp với bản phát hành. Bản hiện tại vẫn được giữ nguyên.".into(),
        );
    }
    Ok(())
}

pub fn download_update(cfg: &UpdateConfig, info: &ReleaseInfo) -> Result<Vec<u8>, String> {
    let ua = format!("{}/{}", cfg.user_agent_prefix, cfg.current_version);
    let bytes = winhttp_get(&info.download_url, &ua, false)?;
    verify_download(info, &bytes)?;
    Ok(bytes)
}

// Run on the UI thread only after the user has had a chance to save work.
pub fn install_update(info: &ReleaseInfo, bytes: &[u8]) -> Result<(), String> {
    let exe = env::current_exe().map_err(|e| e.to_string())?;
    verify_download(info, bytes)?;
    replace_and_launch(&exe, bytes, |path| {
        Command::new(path)
            .args(["--updated-to", &info.tag])
            .spawn()
            .map(|_| ())
    })
}

fn replace_and_launch(
    exe: &Path,
    bytes: &[u8],
    launch: impl FnOnce(&Path) -> std::io::Result<()>,
) -> Result<(), String> {
    use std::io::Write;
    let new = exe.with_extension("exe.new");
    let old = exe.with_extension("exe.old");
    if old.exists() {
        return Err("Còn bản sao lưu từ lần cập nhật trước. Hãy mở lại Social Lite.".into());
    }
    let mut file = fs::File::create_new(&new).map_err(|e| format!("Không thể ghi tệp mới. {e}"))?;
    let write = file.write_all(bytes).and_then(|_| file.sync_all());
    drop(file);
    if let Err(e) = write.and_then(|_| fs::rename(exe, &old)) {
        let _ = fs::remove_file(&new);
        return Err(format!("Không thể lưu bản cập nhật. {e}"));
    }
    let result = fs::rename(&new, exe).and_then(|_| {
        launch(exe).inspect_err(|_| {
            let _ = fs::rename(exe, &new);
        })
    });
    if let Err(e) = result {
        fs::rename(&old, exe).map_err(|_| format!("Bản cũ được giữ tại {}", old.display()))?;
        let _ = fs::remove_file(&new);
        return Err(format!("Đã khôi phục bản cũ. {e}"));
    }
    Ok(())
}

/// Cleans up leftover `.exe.old` / `.exe.new` files from a previous self-update.
pub fn cleanup_old_update_files() {
    if let Ok(current_exe) = env::current_exe() {
        let _ = fs::remove_file(current_exe.with_extension("exe.old"));
        let _ = fs::remove_file(current_exe.with_extension("exe.new"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_semver_comparison() {
        assert!(is_newer_version("v2.0.0", "1.2.1"));
        assert!(is_newer_version("v1.10.0", "1.2.0"));
        assert!(!is_newer_version("v2.0.0", "2.0.0"));
        assert!(!is_newer_version("v1.2.1", "2.0.0"));
    }

    #[test]
    fn release_integrity_and_notes() {
        let bytes = b"MZ".repeat(50000);
        let mut data = serde_json::json!({
            "tag_name":"v2.1.0",
            "body":"Intro\r\n- **Tin mới**\r\n- Tải nhanh\n- Dòng 3\n- Dòng 4",
            "assets":[{"name":"other.exe"}, {
                "name":"social-lite.exe", "size":bytes.len(),
                "digest":format!("sha256:{:x}",Sha256::digest(&bytes)),
                "browser_download_url":"https://github.com/MinhPhatVilla/Social_lite/releases/download/v2.1.0/social-lite.exe"
            }]
        });
        let parse =
            |data: &serde_json::Value| parse_release_json(&data.to_string(), "social-lite.exe");
        let info = parse(&data).unwrap().unwrap();
        assert_eq!(info.notes, ["Tin mới", "Tải nhanh", "Dòng 3"]);
        assert!(verify_download(&info, &bytes).is_ok());
        assert!(verify_download(&info, &bytes[..50000]).is_err());
        let mut corrupt = bytes.clone();
        corrupt[99] ^= 1;
        assert!(verify_download(&info, &corrupt).is_err());
        assert!(parse_release_json(&data.to_string(), "missing.exe")
            .unwrap()
            .is_none());
        data["prerelease"] = true.into();
        assert!(parse(&data).unwrap().is_none());
        data["prerelease"] = false.into();
        data["assets"][1]["browser_download_url"] = "https://example.com/social-lite.exe".into();
        assert!(parse(&data).is_err());
    }

    #[test]
    fn failed_launch_restores_previous_binary() {
        let dir = env::temp_dir().join(format!("sl-replace-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let exe = dir.join("app.exe");
        fs::write(&exe, b"previous").unwrap();
        assert!(
            replace_and_launch(&exe, b"update", |_| Err(std::io::Error::other("test"))).is_err()
        );
        assert_eq!(fs::read(&exe).unwrap(), b"previous");
        replace_and_launch(&exe, b"update", |p| {
            assert_eq!(fs::read(p)?, b"update");
            Ok(())
        })
        .unwrap();
        assert_eq!(
            fs::read(exe.with_extension("exe.old")).unwrap(),
            b"previous"
        );
        fs::remove_file(exe.with_extension("exe.old")).unwrap();
        fs::remove_file(exe).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
