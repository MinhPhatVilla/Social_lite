//! Link and account routing for Sheets. Never persist document links, parameters or login URLs.
use std::{fs, path::Path};
use url::Url;

const FILE: &str = "social-lite.sheets.ini";

fn number(text: &str) -> Option<u8> {
    if text.len() > 2 || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

fn https(raw: &str) -> Option<Url> {
    let url = Url::parse(raw).ok()?;
    (url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none())
    .then_some(url)
}

fn sheets_path(url: &Url) -> Option<&str> {
    match url.host_str()? {
        "docs.google.com" => url.path().strip_prefix("/spreadsheets/"),
        "sheets.google.com" => url.path().strip_prefix('/'),
        _ => None,
    }
}

fn account_path(path: &str) -> Option<u8> {
    number(path.strip_prefix("u/")?.trim_end_matches('/'))
}

fn home(slot: u8) -> String {
    format!("https://docs.google.com/spreadsheets/u/{slot}/")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ZaloTarget {
    Group(String),
    Web(String),
}

/// Sheets may wrap a hyperlink in a Google /url redirect. Decode only known
/// redirectors, then validate the final destination independently.
pub fn zalo_target(raw: &str) -> Option<ZaloTarget> {
    let mut url = Url::parse(raw).ok()?;
    for _ in 0..2 {
        if !matches!(
            url.host_str()?,
            "www.google.com" | "google.com" | "www.google.com.vn" | "docs.google.com"
        ) || url.path() != "/url"
        {
            break;
        }
        https(url.as_str())?;
        let (_, value) = url
            .query_pairs()
            .find(|(k, v)| matches!(k.as_ref(), "q" | "url") && !v.is_empty())?;
        url = Url::parse(&value).ok()?;
    }
    if url.scheme() == "zalo" {
        let rest = url.as_str().strip_prefix("zalo://")?;
        let base = if rest.starts_with("g/") {
            "https://zalo.me/"
        } else {
            "https://"
        };
        url = Url::parse(&format!("{base}{rest}")).ok()?;
        if !url.path().starts_with("/g/") {
            return None;
        }
    } else if url.scheme() == "http" {
        if url.port().is_some() {
            return None;
        }
        url.set_scheme("https").ok()?;
    }
    let url = https(url.as_str())?;
    match url.host_str()? {
        "chat.zalo.me" if !url.path().starts_with("/g/") => Some(ZaloTarget::Web(url.into())),
        "zalo.me" | "www.zalo.me" | "chat.zalo.me" | "zaloapp.com" => {
            let code = url.path().strip_prefix("/g/")?.trim_end_matches('/');
            if code.is_empty()
                || !code
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
            {
                return None;
            }
            // Pass only the case-sensitive code to the signed-in chat UI.
            Some(ZaloTarget::Group(code.to_owned()))
        }
        _ => None,
    }
}

/// A separate WebView2 popup would not inherit our link handlers.
pub fn document_target(raw: &str) -> Option<String> {
    let url = https(raw)?;
    let path = sheets_path(&url)?;
    let path = if let Some(rest) = path.strip_prefix("u/") {
        let (account, rest) = rest.split_once('/')?;
        number(account)?;
        rest
    } else {
        path
    };
    (!path.strip_prefix("d/")?.split('/').next()?.is_empty()).then(|| url.into())
}

/// Google can send /u/0/?authuser=1 before redirecting to /u/1/.
/// Leave ordinary document links, unrelated popups and OAuth flows alone.
pub fn popup_target(raw: &str) -> Option<String> {
    let url = https(raw)?;
    if let Some(path) = sheets_path(&url) {
        let slot = account_path(path);
        let auth = url
            .query_pairs()
            .find(|(k, _)| k == "authuser")
            .map(|(_, v)| v);
        if path.is_empty() || slot.is_some() {
            if let Some(id) = auth.as_deref().and_then(number) {
                return Some(home(id));
            }
        }
        return (slot.is_some() || auth.is_some()).then(|| url.to_string());
    }
    if url.host_str()? != "accounts.google.com" {
        return None;
    }
    let endpoint = url.path().trim_end_matches('/').rsplit('/').next()?;
    if !matches!(
        endpoint.to_ascii_lowercase().as_str(),
        "accountchooser" | "servicelogin" | "addsession"
    ) {
        return None;
    }
    let destination = url.query_pairs().find(|(k, _)| k == "continue");
    if let Some((_, value)) = destination {
        let target = https(&value)?;
        sheets_path(&target)?;
    } else if !endpoint.eq_ignore_ascii_case("accountchooser") {
        return None;
    }
    Some(url.to_string())
}

pub fn loaded_slot(raw: &str) -> Option<u8> {
    let url = https(raw)?;
    let path = sheets_path(&url)?;
    if !path.is_empty() && account_path(path).is_none() {
        return None;
    }
    if let Some((_, auth)) = url.query_pairs().find(|(k, _)| k == "authuser") {
        return number(&auth);
    }
    account_path(path)
}

fn read(file: &Path) -> Option<u8> {
    let text = fs::read_to_string(file).ok()?;
    number(text.trim().strip_prefix("account=")?)
}

// A local per-profile setting takes precedence over the optional portable default.
pub fn start_url(data: &Path, portable: Option<&Path>) -> Option<String> {
    read(&data.join(FILE))
        .or_else(|| portable.and_then(|dir| read(&dir.join(FILE))))
        .map(home)
}

pub fn remember(data: &Path, slot: u8) -> std::io::Result<()> {
    let file = data.join(FILE);
    if read(&file) != Some(slot) {
        fs::write(file, format!("account={slot}\n"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn group_invites_and_web_chat_stay_in_zalo() {
        let invite = "https://zalo.me/g/AbC123?src=sheet#join";
        for link in [
            invite,
            "https://www.zalo.me/g/AbC123/",
            "https://chat.zalo.me/g/AbC123",
            "zalo://zalo.me/g/AbC123",
            "zalo://g/AbC123",
            "http://zalo.me/g/AbC123?src=sheet#join",
            "https://www.google.com/url?sa=t&q=https%3A%2F%2Fzalo.me%2Fg%2FAbC123%3Fsrc%3Dsheet%23join",
            "https://docs.google.com/url?url=https%3A%2F%2Fzalo.me%2Fg%2FAbC123%3Fsrc%3Dsheet%23join",
        ] {
            assert_eq!(zalo_target(link), Some(ZaloTarget::Group("AbC123".into())), "{link}");
        }
        let chat = "https://chat.zalo.me/?group=123#abc";
        assert_eq!(zalo_target(chat), Some(ZaloTarget::Web(chat.into())));
    }
    #[test]
    fn unrelated_links_do_not_switch_tabs() {
        for link in [
            "https://zalo.me/g/",
            "https://zalo.me/profile",
            "https://zalo.me/g/a/b",
            "https://zalo.me/g/ab%27cd",
            "https://zalo.me/g/abc');alert(1)",
            "zalo://other.test/g/abc",
            "https://zalo.me.evil.test/g/foo",
            "https://zalo.me@evil.test/g/foo",
            "https://user@zalo.me/g/foo",
            "https://zalo.me:8080/g/foo",
            "https://evil.test/url?q=https://zalo.me/g/foo",
            "https://www.google.com/url?q=https://evil.test/g/foo",
            "https://docs.google.com/spreadsheets/d/id/edit?q=https://zalo.me/g/foo",
            "javascript:alert(1)",
            "zalo://chat",
        ] {
            assert_eq!(zalo_target(link), None, "{link}");
        }
    }
    #[test]
    fn spreadsheet_popups_keep_link_handlers() {
        for link in [
            "https://docs.google.com/spreadsheets/d/abc/edit#gid=1",
            "https://docs.google.com/spreadsheets/u/1/d/abc/edit",
        ] {
            assert_eq!(document_target(link).as_deref(), Some(link));
        }
        assert_eq!(
            document_target("https://docs.google.com/document/d/abc/edit"),
            None
        );
        assert_eq!(
            document_target("https://docs.google.com/spreadsheets/u/1/"),
            None
        );
    }
    #[test]
    fn switch_in_place() {
        for (link, slot) in [
            ("https://docs.google.com/spreadsheets/u/0/?authuser=1", 1),
            ("https://docs.google.com/spreadsheets/u/1/?authuser=0", 0),
            ("https://docs.google.com/spreadsheets/u/1/", 1),
            ("https://docs.google.com/spreadsheets/?authuser=2", 2),
            ("https://sheets.google.com/u/12/", 12),
        ] {
            assert_eq!(loaded_slot(&popup_target(link).unwrap()), Some(slot));
        }
        let login = "https://accounts.google.com/ServiceLogin?service=wise&continue=https%3A%2F%2Fdocs.google.com%2Fspreadsheets%2Fu%2F0%2F&authuser=1";
        assert_eq!(popup_target(login).as_deref(), Some(login));
        assert_eq!(loaded_slot(login), None);
    }
    #[test]
    fn leaves_unrelated_popups_alone() {
        for raw in [
            "https://docs.google.com/spreadsheets/d/example/edit",
            "https://docs.google.com/spreadsheets/u/1/d/example/edit",
            "https://docs.google.com/document/u/1/",
            "https://docs.google.com.example.org/spreadsheets/u/1/",
            "https://docs.google.com@evil.test/spreadsheets/u/1/",
            "http://docs.google.com/spreadsheets/u/1/",
            "https://accounts.google.com/ServiceLogin?continue=https%3A%2F%2Fmail.google.com%2F",
            "https://accounts.google.com/o/oauth2/auth?authuser=1",
            "https://mail.google.com/mail/u/1/",
            "about:blank",
        ] {
            assert_eq!(popup_target(raw), None, "{raw}");
            assert_eq!(loaded_slot(raw), None, "{raw}");
        }
    }
    #[test]
    fn remembers_last_account_only() {
        let dir = std::env::temp_dir().join(format!(
            "sl-accounts-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        assert_eq!(start_url(&dir, None), None);
        remember(&dir, 1).unwrap();
        assert_eq!(start_url(&dir, None), Some(home(1)));
        assert_eq!(fs::read_to_string(dir.join(FILE)).unwrap(), "account=1\n");
        remember(&dir, 0).unwrap();
        assert_eq!(start_url(&dir, None), Some(home(0)));
        fs::write(dir.join(FILE), "account=https://example.org").unwrap();
        assert_eq!(start_url(&dir, None), None);
        fs::remove_file(dir.join(FILE)).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
