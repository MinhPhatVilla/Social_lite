// WebView2 mute and Spotify's own player volume are independent. Only restore
// the player's sound on an explicit click on the Social Lite speaker.
(() => {
    if (window !== window.top || location.origin !== 'https://open.spotify.com') return;
    const button = () => document.querySelector('button[data-testid="volume-bar-toggle-mute-button"], [data-testid="volume-bar"] button');
    const slider = () => document.querySelector('[data-testid="volume-bar"] input[type="range"]');
    function muted() {
        const toggle = button();
        if (!toggle || toggle.disabled) return false;
        const label = toggle.getAttribute('aria-label') || toggle.title || '';
        if (/^(unmute|bật tiếng|bật âm thanh|bỏ tắt tiếng)\b/i.test(label.trim())) return true;
        return slider()?.valueAsNumber === 0;
    }
    let previous;
    function report() {
        const next = muted();
        if (previous === next) return;
        previous = next;
        window.chrome.webview.postMessage(next ? 'spotify:muted' : 'spotify:audible');
    }
    window.__slSpotifyUnmute = () => {
        if (muted()) button().click();
        setTimeout(report, 100);
    };
    // Rebind if Spotify replaces its player after a login or a route change.
    let control;
    const observer = new MutationObserver(report);
    function bind() {
        if (control?.isConnected) return report();
        observer.disconnect();
        control = button();
        if (control) observer.observe(control.parentElement || control, {
            subtree: true, attributes: true, attributeFilter: ['aria-label', 'title', 'value', 'disabled']
        });
        report();
    }
    document.addEventListener('DOMContentLoaded', bind);
    document.addEventListener('visibilitychange', bind);
    window.addEventListener('pageshow', bind);
    setInterval(bind, 2000);
})();
