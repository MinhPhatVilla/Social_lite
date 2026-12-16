// Only numeric totals leave the top-level document. Never add counts from
// different representations of the same notification.
(() => {
    if (window !== window.top || location.protocol !== 'https:') return;
    const service = '__SERVICE__';
    const hosts = {
        zalo: ['chat.zalo.me'], youtube: ['youtube.com'],
        messenger: ['messenger.com', 'facebook.com'], facebook: ['facebook.com'],
        tiktok: ['tiktok.com'], gmail: ['mail.google.com'], sheets: ['docs.google.com'],
        chatgpt: ['chatgpt.com'], spotify: ['open.spotify.com'],
        threads: ['threads.com', 'threads.net']
    };
    if (!hosts[service].includes(location.hostname.replace(/^www\./, ''))) return;

    const number = raw => {
        const match = /^(\d{1,9}|\d{1,3}(?:[.,\s]\d{3}){1,2})(\+?)$/.exec(raw.trim());
        if (!match) return;
        const n = Number(match[1].replace(/\D/g, ''));
        return match[2] && n >= 99 ? 100 : n;
    };
    function titleCount() {
        // A leading number can be part of a sheet, track or conversation name.
        if (['sheets', 'spotify', 'chatgpt'].includes(service)) return;
        const title = document.title.trim();
        let match = /^\(([^)]{1,14})\)|^\[([^\]]{1,14})\]/.exec(title);
        if (match) return number(match[1] ?? match[2]);
        if (service === 'gmail') {
            match = /^(?:Inbox|Hộp thư đến|Primary|Chính)\s*\(([^)]{1,14})\)/i.exec(title);
        } else {
            match = /^(?:Zalo|Messenger|Facebook|TikTok|Threads|YouTube)\s*(?:[-–•]\s*)?\(([^)]{1,14})\)/i.exec(title);
        }
        if (match) return number(match[1]);
    }

    // Watch the notification control, never the messages or the entire feed.
    const bell = '[aria-label*="notification" i], [aria-label*="thông báo" i]';
    const selectors = {
        youtube: 'ytd-notification-topbar-button-renderer',
        facebook: '[role="banner"] :is(' + bell + ')',
        messenger: '[role="navigation"] :is([aria-label*="unread" i], [aria-label*="chưa đọc" i])',
        zalo: '#sidebarNav :is([data-id="div_TabMsg"], [data-id="div_TabChat"])',
        tiktok: '[data-e2e="inbox-icon"], [data-e2e="inbox-icon-container"]',
        threads: 'a[href="/activity"]',
        gmail: 'a[href$="#inbox"]',
        chatgpt: 'button:is(' + bell + ')',
        spotify: 'button:is(' + bell + ')',
        sheets: 'button:is(' + bell + ')'
    };
    let control, apiCount, previous;
    function controlCount() {
        if (!control?.isConnected) return;
        const total = control.getAttribute('data-unread-count');
        if (total !== null) return number(total);
        const label = control.getAttribute('aria-label') || control.getAttribute('title') || '';
        const match = /(\d[\d.,\s]*\+?)\s*(?:new |unread )?(?:notifications?|messages?|thông báo|tin nhắn|chưa đọc|unread)/i.exec(label)
            || /(?:notifications?|thông báo|inbox|hộp thư đến)\D{0,6}(\d(?:[\d.,\s]*\d)?\+?)/i.exec(label);
        if (match) {
            const n = number(match[1]);
            if (n !== undefined) return n;
        }
        const badge = control.querySelector('[data-unread-count], [class*="badge" i], [class*="unread" i], sup');
        return number(badge?.getAttribute('data-unread-count') ?? badge?.textContent ?? control.textContent ?? '');
    }
    function report() {
        const count = apiCount ?? controlCount() ?? titleCount() ?? 0;
        if (previous === count) return;
        previous = count;
        window.chrome.webview.postMessage('unread:' + count);
    }

    // Route the site's Badging API to this tab alone.
    navigator.setAppBadge = async (value = 1) => {
        if (!Number.isSafeInteger(value) || value < 0) return;
        apiCount = Math.min(value, 999999999);
        report();
    };
    navigator.clearAppBadge = async () => { apiCount = 0; report(); };
    const observer = new MutationObserver(() => {
        if (control?.isConnected) report();
        else bind();
    });
    function bind() {
        if (!control?.isConnected) {
            observer.disconnect();
            control = document.querySelector(selectors[service]);
            if (control) observer.observe(control.parentElement || control, {
                childList: true, characterData: true, subtree: true, attributes: true,
                attributeFilter: ['aria-label', 'title', 'data-unread-count']
            });
        }
        report();
    }
    function start() {
        if (document.head) {
            const titleObserver = new MutationObserver(changes => {
                if (changes.some(change => change.target.nodeName === 'TITLE'
                    || change.target.parentElement?.nodeName === 'TITLE'
                    || [...change.addedNodes, ...change.removedNodes].some(n => n.nodeName === 'TITLE'))) bind();
            });
            titleObserver.observe(document.head, {subtree: true, childList: true, characterData: true});
        }
        bind();
        // Some sites mount the navigation bar asynchronously after login.
        for (const delay of [500, 2000, 6000]) setTimeout(bind, delay);
    }
    if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', start, {once: true});
    else start();
    document.addEventListener('visibilitychange', bind);
    window.addEventListener('pageshow', () => { previous = undefined; bind(); });
})();
