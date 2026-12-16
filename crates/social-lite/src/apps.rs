use lite_core::adblock::{FACEBOOK_ADBLOCK_SCRIPT, YOUTUBE_ADBLOCK_SCRIPT, ZALO_ADBLOCK_SCRIPT};
use lite_core::{extract_url_host, host_matches_any};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum AppId {
    Zalo = 0,
    YouTube = 1,
    Messenger = 2,
    Facebook = 3,
    TikTok,
    Sheets,
    Spotify,
    ChatGpt,
    Gmail,
    Threads,
}

impl AppId {
    pub const COUNT: usize = 10;
    pub const ALL: [Self; Self::COUNT] = [
        Self::Zalo,
        Self::YouTube,
        Self::Messenger,
        Self::Facebook,
        Self::TikTok,
        Self::Sheets,
        Self::Spotify,
        Self::ChatGpt,
        Self::Gmail,
        Self::Threads,
    ];

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn shortcut(self) -> usize {
        (self.index() + 1) % 10
    }

    pub fn from_vk(vk: u32) -> Option<Self> {
        let digit = vk.checked_sub(0x30)?;
        Self::ALL
            .into_iter()
            .find(|app| app.shortcut() == digit as usize)
    }

    pub fn from_key(key: &str) -> Option<Self> {
        match key.trim().to_ascii_lowercase().as_str() {
            "yt" => Some(Self::YouTube),
            "msg" => Some(Self::Messenger),
            "fb" => Some(Self::Facebook),
            "google sheets" => Some(Self::Sheets),
            s if s.len() == 1 => Self::from_vk(s.as_bytes()[0] as u32),
            s => Self::ALL.into_iter().find(|app| app.key() == s),
        }
    }

    // Stable key, display name, and default address share one entry per service.
    const fn metadata(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Zalo => ("zalo", "Zalo", "https://chat.zalo.me/"),
            Self::YouTube => ("youtube", "YouTube", "https://www.youtube.com/"),
            Self::Messenger => (
                "messenger",
                "Messenger",
                "https://www.facebook.com/messages/t/",
            ),
            Self::Facebook => ("facebook", "Facebook", "https://www.facebook.com/"),
            Self::TikTok => ("tiktok", "TikTok", "https://www.tiktok.com/"),
            Self::Sheets => (
                "sheets",
                "Google Sheets",
                "https://docs.google.com/spreadsheets/",
            ),
            Self::Spotify => ("spotify", "Spotify", "https://open.spotify.com/"),
            Self::ChatGpt => ("chatgpt", "ChatGPT", "https://chatgpt.com/"),
            Self::Gmail => ("gmail", "Gmail", "https://mail.google.com/"),
            Self::Threads => ("threads", "Threads", "https://www.threads.com/"),
        }
    }

    pub const fn key(self) -> &'static str {
        self.metadata().0
    }
    pub const fn name(self) -> &'static str {
        self.metadata().1
    }
    pub const fn url(self) -> &'static str {
        self.metadata().2
    }

    pub const fn keep_work_open(self, threads_read_only: bool) -> bool {
        matches!(self, Self::Sheets | Self::ChatGpt | Self::Gmail)
            || (matches!(self, Self::Threads) && !threads_read_only)
    }

    pub const fn uses_trusted_permissions(self) -> bool {
        matches!(
            self,
            Self::Zalo | Self::Messenger | Self::Facebook | Self::YouTube
        )
    }

    pub const fn background_player(self) -> bool {
        matches!(self, Self::YouTube | Self::Spotify)
    }

    /// Show Windows tray balloon popups only for realtime messaging apps (Zalo & Messenger)
    /// to avoid noisy YouTube/Facebook notification spam.
    pub const fn notify_balloon(self) -> bool {
        matches!(self, Self::Zalo | Self::Messenger)
    }

    pub const fn auto_sleep_after_secs(self) -> Option<u64> {
        match self {
            Self::Zalo | Self::Messenger | Self::Sheets | Self::ChatGpt | Self::Gmail => None,
            _ => Some(120),
        }
    }

    pub const fn auto_unload_after_secs(self) -> Option<u64> {
        if self.auto_sleep_after_secs().is_some() {
            Some(300)
        } else {
            None
        }
    }

    /// Returns whether `url` is safe to save and restore after auto-unloading a tab
    /// (avoids saving transient OAuth/login/checkpoint redirects or blank pages).
    pub fn is_restorable_url(self, url: &str) -> bool {
        let lower = url.trim().to_ascii_lowercase();
        let Some(host) = extract_url_host(&lower) else {
            return false;
        };
        if !lower.starts_with("https://")
            || lower[8..]
                .split(['/', '?', '#'])
                .next()
                .unwrap_or("")
                .contains(['@', '\\'])
            || lower.contains("/oauth")
            || lower.contains("/auth/")
            || lower.contains("/callback")
            || lower.contains("/redirect")
            || lower.contains("/login")
            || lower.contains("/checkpoint")
            || lower.contains("/recover")
            || lower.contains("/two_step")
            || lower.contains("/signin")
            || lower.contains("/accounts/")
            || lower.contains("consent.")
        {
            return false;
        }
        match self {
            Self::TikTok => matches!(host.as_str(), "www.tiktok.com" | "tiktok.com"),
            Self::Sheets => {
                host == "docs.google.com"
                    && lower.starts_with("https://docs.google.com/spreadsheets/")
            }
            Self::Spotify => host == "open.spotify.com",
            Self::ChatGpt => host == "chatgpt.com",
            Self::Gmail => host == "mail.google.com",
            Self::Threads => matches!(host.as_str(), "threads.com" | "www.threads.com"),
            Self::Zalo => host_matches_any(&host, &["chat.zalo.me"]),
            Self::YouTube => host_matches_any(&host, &["youtube.com"]),
            Self::Messenger => {
                host_matches_any(&host, &["messenger.com"])
                    || (host_matches_any(&host, &["facebook.com"]) && lower.contains("/messages"))
            }
            Self::Facebook => {
                host_matches_any(&host, &["facebook.com"]) && !lower.contains("/messages")
            }
        }
    }

    /// Pause `<video>/<audio>` elements automatically when switching away or hiding the window.
    pub const fn pause_media_on_leave(self) -> bool {
        matches!(self, Self::Facebook | Self::TikTok | Self::Threads)
    }

    /// Returns whether a popup/new-window URL should remain inside WebView2 (platform / OAuth /
    /// 2FA / CDN) or be delegated to the user's default browser (third-party external links).
    pub fn is_allowed_in_app_url(self, url: &str) -> bool {
        let lower = url.trim().to_ascii_lowercase();
        if lower.starts_with("about:") || lower.starts_with("blob:") {
            return true;
        }
        let Some(host) = extract_url_host(&lower) else {
            return false;
        };
        if lower.split_once("://").is_some_and(|(_, rest)| {
            rest.split(['/', '?', '#'])
                .next()
                .unwrap_or("")
                .contains(['@', '\\'])
        }) {
            return false;
        }

        // Always open Facebook & YouTube outbound link redirectors in the default browser
        if matches!(
            host.as_str(),
            "l.facebook.com" | "lm.facebook.com" | "l.instagram.com" | "l.threads.com"
        ) {
            return false;
        }
        if host_matches_any(&host, &["youtube.com"]) && lower.contains("/redirect") {
            return false;
        }

        match self {
            Self::Zalo => host_matches_any(
                &host,
                &["zalo.me", "zaloapp.com", "zadn.vn", "zdn.vn", "zing.vn"],
            ),
            Self::YouTube => {
                if host_matches_any(
                    &host,
                    &[
                        "youtube.com",
                        "youtu.be",
                        "googlevideo.com",
                        "ytimg.com",
                        "accounts.google.com",
                        "accounts.youtube.com",
                        "myaccount.google.com",
                        "consent.google.com",
                        "consent.youtube.com",
                        "gstatic.com",
                        "googleusercontent.com",
                        "ogs.google.com",
                        "apis.google.com",
                    ],
                ) {
                    return true;
                }
                // Allow Google auth/recaptcha subpaths while sending normal web searches outside
                host == "www.google.com"
                    && (lower.contains("/recaptcha")
                        || lower.contains("/signin")
                        || lower.contains("/accounts"))
            }
            Self::TikTok => host_matches_any(
                &host,
                &[
                    "tiktok.com",
                    "accounts.google.com",
                    "appleid.apple.com",
                    "facebook.com",
                ],
            ),
            Self::Sheets | Self::Gmail => {
                matches!(
                    host.as_str(),
                    "accounts.google.com" | "consent.google.com" | "myaccount.google.com"
                ) || (self == Self::Sheets
                    && matches!(
                        host.as_str(),
                        "docs.google.com" | "sheets.google.com" | "drive.google.com"
                    ))
                    || (self == Self::Gmail
                        && matches!(
                            host.as_str(),
                            "mail.google.com" | "mail-attachment.googleusercontent.com"
                        ))
            }
            Self::Spotify => host_matches_any(
                &host,
                &[
                    "spotify.com",
                    "accounts.google.com",
                    "appleid.apple.com",
                    "facebook.com",
                ],
            ),
            Self::ChatGpt => host_matches_any(
                &host,
                &[
                    "chatgpt.com",
                    "auth.openai.com",
                    "auth0.openai.com",
                    "accounts.google.com",
                    "login.live.com",
                    "login.microsoftonline.com",
                    "appleid.apple.com",
                ],
            ),
            Self::Threads => host_matches_any(
                &host,
                &[
                    "threads.com",
                    "threads.net",
                    "instagram.com",
                    "facebook.com",
                ],
            ),
            Self::Messenger | Self::Facebook => host_matches_any(
                &host,
                &[
                    "facebook.com",
                    "messenger.com",
                    "fb.com",
                    "fbcdn.net",
                    "fbsbx.com",
                    "meta.com",
                ],
            ),
        }
    }

    /// Scoped initialization scripts per app:
    /// - Adds Ctrl+digit tab-switching hotkeys via IPC
    /// - Provides `window.__slPauseAllMedia()` for clean media pausing
    /// - Applies platform-specific AdBlock scripts strictly scoped by hostname
    pub const fn init_scripts(self) -> &'static [&'static str] {
        match self {
            Self::Threads => &[SHARED_CONTENT_SCRIPT, THREADS_EDITOR_SCRIPT],
            Self::TikTok | Self::Sheets | Self::Spotify | Self::ChatGpt | Self::Gmail => {
                &[SHARED_CONTENT_SCRIPT]
            }
            Self::Zalo => &[SHARED_CONTENT_SCRIPT, ZALO_ADBLOCK_SCRIPT],
            Self::YouTube => &[SHARED_CONTENT_SCRIPT, YOUTUBE_ADBLOCK_SCRIPT],
            Self::Messenger | Self::Facebook => &[SHARED_CONTENT_SCRIPT, FACEBOOK_ADBLOCK_SCRIPT],
        }
    }
}

/// Allowed `IndexedDB` domain substrings preserved during startup & Safe Clean.
/// Crucially preserves `facebook.com` / `messenger.com` so Messenger E2EE keys/PIN cache remain intact.
pub const ALLOWED_ALL_IDB_DOMAINS: &[&str] = &[
    "zalo.me",
    "zaloapp.com",
    "facebook.com",
    "messenger.com",
    "youtube.com",
    "tiktok.com",
    "docs.google.com",
    "sheets.google.com",
    "mail.google.com",
    "spotify.com",
    "chatgpt.com",
    "threads.com",
];

/// Trusted origins auto-granted Microphone/Camera/Notification/Clipboard permissions inside Social Lite.
pub const TRUSTED_PERMISSION_DOMAINS: &[&str] = &[
    "zalo.me",
    "zaloapp.com",
    "facebook.com",
    "messenger.com",
    "youtube.com",
];

// Report only editor state, never the text. Once editing starts keep the document
// until an explicit close or navigation, even if Threads hides its composer.
const THREADS_EDITOR_SCRIPT: &str = r#"
(() => {
    if (window !== window.top || !['threads.com','www.threads.com'].includes(location.hostname)) return;
    let edited = false, previous;
    function report() {
        const reading = !edited && !document.querySelector(
            'textarea, [contenteditable]:not([contenteditable="false"]), [role="textbox"], [role="dialog"]'
        );
        if (reading !== previous) {
            window.chrome.webview.postMessage(reading ? 'threads:reading' : 'threads:editing');
            previous = reading;
        }
    }
    function protect() { edited = true; report(); }
    for (const name of ['beforeinput', 'input', 'paste', 'drop']) {
        document.addEventListener(name, protect, true);
    }
    document.addEventListener('DOMContentLoaded', () => {
        const observer = new MutationObserver(() => {
            if (edited) observer.disconnect();
            else report();
        });
        observer.observe(document.body, {
            childList: true, subtree: true, attributes: true, attributeFilter: ['contenteditable', 'role']
        });
        report();
    });
})();
"#;

const SHARED_CONTENT_SCRIPT: &str = r#"
(function() {
    if (window.__slInitialized) return;
    window.__slInitialized = true;

    window.__slPauseAllMedia = function() {
        try {
            document.querySelectorAll('video, audio').forEach(function(m) {
                try { if (!m.paused) m.pause(); } catch (_) {}
            });
        } catch (_) {}
    };

    window.addEventListener('keydown', function(e) {
        if (!e.altKey && !e.shiftKey && !e.metaKey) {
            if (e.key === 'F5' || (e.ctrlKey && e.key.toLowerCase() === 'r'
                && location.hostname !== 'docs.google.com' && location.hostname !== 'mail.google.com')) {
                e.preventDefault();
                window.chrome.webview.postMessage('reload');
            } else if (e.ctrlKey && /^[1-9]$/.test(e.key)) {
                e.preventDefault();
                if (window.chrome.webview && window.chrome.webview.postMessage) {
                    window.chrome.webview.postMessage('switch:' + e.key);
                }
            }
        }
    }, true);
})();
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_matches_shortcuts_and_entry_points() {
        for (index, app) in AppId::ALL.into_iter().enumerate() {
            assert_eq!(app.index(), index);
            let digit = (index + 1) % 10;
            assert_eq!(AppId::from_key(&digit.to_string()), Some(app));
            assert_eq!(AppId::from_vk(0x30 + digit as u32), Some(app));
            assert_eq!(AppId::from_key(app.key()), Some(app));
            assert!(app.is_allowed_in_app_url(app.url()));
            assert!(app.is_restorable_url(app.url()));
            assert!(!app.is_allowed_in_app_url("https://example.org/"));
            assert!(!app.is_restorable_url("https://accounts.google.com/login/"));
            if index >= 4 {
                assert!(!app.uses_trusted_permissions());
                assert!(!app.notify_balloon());
            }
        }
        assert_eq!(AppId::from_key("10"), None);
        assert_eq!(AppId::from_vk(0x3a), None);
    }

    #[test]
    fn new_services_keep_authentication_out_of_restored_links() {
        for (app, url) in [
            (AppId::TikTok, "https://www.tiktok.com/login/"),
            (AppId::Sheets, "https://accounts.google.com/v3/signin"),
            (AppId::Spotify, "https://accounts.spotify.com/authorize"),
            (AppId::ChatGpt, "https://auth.openai.com/"),
            (AppId::Gmail, "https://accounts.google.com/"),
            (AppId::Threads, "https://www.instagram.com/accounts/login/"),
        ] {
            assert!(app.is_allowed_in_app_url(url));
            assert!(!app.is_restorable_url(url));
        }
        assert!(!AppId::Sheets.is_restorable_url("https://docs.google.com/document/d/xyz"));
        assert!(!AppId::Spotify.is_restorable_url("https://open.spotify.com:443@example.org/"));
        assert!(!AppId::Threads.is_restorable_url("https://threads.com.example.org/"));
        assert!(!AppId::Threads.is_allowed_in_app_url("https://l.threads.com/?u=example"));
        assert!(!AppId::ChatGpt.is_allowed_in_app_url("https://chatgpt.com:443@example.org/"));
        assert!(AppId::Threads.is_restorable_url("https://www.threads.com/@foo/post/abc"));
        assert!(AppId::TikTok.is_restorable_url("https://www.tiktok.com/@foo/video/123"));
        assert!(AppId::Spotify.is_restorable_url("https://open.spotify.com/track/123"));
    }

    #[test]
    fn work_and_media_have_distinct_idle_policies() {
        for app in [AppId::Sheets, AppId::Gmail, AppId::ChatGpt] {
            assert!(app.keep_work_open(true));
            assert_eq!(app.auto_sleep_after_secs(), None);
            assert_eq!(app.auto_unload_after_secs(), None);
        }
        for app in [AppId::TikTok, AppId::Spotify, AppId::Threads] {
            assert_eq!(app.auto_sleep_after_secs(), Some(120));
            assert_eq!(app.auto_unload_after_secs(), Some(300));
            assert_eq!(app.pause_media_on_leave(), app != AppId::Spotify);
            assert_eq!(app.background_player(), app == AppId::Spotify);
        }
        assert!(AppId::Threads.keep_work_open(false));
        assert!(!AppId::Threads.keep_work_open(true));
    }

    #[test]
    fn test_app_routing_and_oauth_domains() {
        // Zalo
        assert!(AppId::Zalo.is_allowed_in_app_url("https://chat.zalo.me/"));
        assert!(AppId::Zalo.is_allowed_in_app_url("https://id.zalo.me/account"));
        assert!(!AppId::Zalo.is_allowed_in_app_url("https://shopee.vn/item"));

        // YouTube & Google Auth
        assert!(AppId::YouTube.is_allowed_in_app_url("https://www.youtube.com/watch?v=123"));
        assert!(AppId::YouTube.is_allowed_in_app_url("https://accounts.google.com/v3/signin"));
        assert!(
            AppId::YouTube.is_allowed_in_app_url("https://accounts.youtube.com/accounts/SetSID")
        );
        assert!(!AppId::YouTube
            .is_allowed_in_app_url("https://www.youtube.com/redirect?q=https://example.com"));
        assert!(!AppId::YouTube.is_allowed_in_app_url("https://example.com"));

        // Facebook & Messenger (including 2026 facebook.com/messages + outbound l.facebook.com redirect)
        assert!(AppId::Messenger.is_allowed_in_app_url("https://www.facebook.com/messages/t/12345"));
        assert!(AppId::Messenger.is_allowed_in_app_url("https://accountscenter.facebook.com/"));
        assert!(AppId::Facebook.is_allowed_in_app_url("https://www.facebook.com/watch"));
        assert!(!AppId::Facebook
            .is_allowed_in_app_url("https://l.facebook.com/l.php?u=https%3A%2F%2Fvnexpress.net"));
        assert!(!AppId::Messenger
            .is_allowed_in_app_url("https://lm.facebook.com/l.php?u=https%3A%2F%2Fshopee.vn"));
    }

    #[test]
    fn test_sleep_and_notification_policies() {
        assert!(AppId::Zalo.notify_balloon());
        assert!(AppId::Messenger.notify_balloon());
        assert!(!AppId::YouTube.notify_balloon());
        assert!(!AppId::Facebook.notify_balloon());

        assert_eq!(AppId::Zalo.auto_sleep_after_secs(), None);
        assert_eq!(AppId::Messenger.auto_sleep_after_secs(), None);
        assert_eq!(AppId::Facebook.auto_sleep_after_secs(), Some(120));
        assert_eq!(AppId::YouTube.auto_sleep_after_secs(), Some(120));

        assert_eq!(AppId::Zalo.auto_unload_after_secs(), None);
        assert_eq!(AppId::Messenger.auto_unload_after_secs(), None);
        assert_eq!(AppId::Facebook.auto_unload_after_secs(), Some(300));
        assert_eq!(AppId::YouTube.auto_unload_after_secs(), Some(300));

        assert!(AppId::YouTube.is_restorable_url("https://www.youtube.com/watch?v=abc123"));
        assert!(!AppId::YouTube.is_restorable_url("https://accounts.google.com/v3/signin"));
        assert!(AppId::Facebook.is_restorable_url("https://www.facebook.com/groups/rust"));
        assert!(!AppId::Facebook.is_restorable_url("https://www.facebook.com/login/"));
        assert!(!AppId::Facebook.is_restorable_url("https://www.facebook.com/messages/t/123"));
        assert!(AppId::Messenger.is_restorable_url("https://www.facebook.com/messages/t/123"));
    }
}
