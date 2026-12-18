// Use the same preview as a group link clicked in chat. Zalo decides whether
// to open an existing conversation or ask the user to join.
(() => {
    if (window !== window.top || location.origin !== 'https://chat.zalo.me') return;
    const report = message => window.chrome.webview.postMessage(message);
    let openGroup;
    function findGroupAction() {
        // The module ID varies across builds. Match only the group preview UI.
        const chunks = window.webpackJsonp;
        if (!Array.isArray(chunks) || chunks.push === Array.prototype.push) return;
        const key = 'socialLiteGroupPreview';
        chunks.push([[], {
            [key](_module, _exports, load) {
                for (const [id, factory] of Object.entries(load.m)) {
                    if (id === key || typeof factory !== 'function') continue;
                    const source = Function.prototype.toString.call(factory);
                    if (!source.includes('autoSelectGroupByLink') || !source.includes('GROUP_PREVIEW')) continue;
                    const ui = Object.values(load(id)).find(value =>
                        typeof value?.autoSelectGroupByLink === 'function');
                    if (ui) {
                        openGroup = link => ui.autoSelectGroupByLink(link);
                        return;
                    }
                }
            }
        }, [[key]]]);
    }
    window.__slOpenZaloGroup = code => {
        if (typeof code !== 'string' || !/^[A-Za-z0-9_-]+$/.test(code)) return;
        try {
            if (!openGroup) findGroupAction();
            if (openGroup) {
                openGroup('https://zalo.me/g/' + code);
                return;
            }
        } catch (_) {}
        report('zalo:group-unavailable');
    };
    // Login can finish in the same document or after a redirect.
    function ready() {
        if (!document.querySelector('#sidebarNav, #contact-search-input')) return false;
        report('zalo:ready');
        return true;
    }
    if (!ready()) {
        const observer = new MutationObserver(() => {
            if (ready()) observer.disconnect();
        });
        observer.observe(document, {childList: true, subtree: true});
    }
})();
