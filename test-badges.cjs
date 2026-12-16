'use strict';
const fs = require('node:fs');
const assert = require('node:assert/strict');
const vm = require('node:vm');
const source = fs.readFileSync('crates/social-lite/src/badges.js', 'utf8');

function open(service, hostname, frame = false) {
    const messages = [], listeners = {}, watchers = new Map();
    let control;
    const document = {
        title: '', head: {}, readyState: 'complete',
        querySelector: () => control,
        addEventListener: (type, callback) => { listeners[type] = callback; }
    };
    const ctx = vm.createContext(vm.constants.DONT_CONTEXTIFY);
    Object.assign(ctx, {
        document, location: {hostname, protocol: 'https:'}, window: ctx, top: frame ? {} : ctx,
        chrome: {webview: {postMessage: value => messages.push(value)}},
        setTimeout: () => {}, addEventListener: document.addEventListener,
        navigator: {setAppBadge: () => assert.fail('Called native badge')},
        MutationObserver: class {
            constructor(fn) { this.fn = fn; }
            observe(node) { watchers.set(node, this.fn); }
            disconnect() {}
        }
    });
    vm.runInContext(source.replace('__SERVICE__', service), ctx);
    return {
        messages, api: ctx.navigator,
        title(text) {
            document.title = text;
            watchers.get(document.head)?.([{target: {nodeName: 'TITLE'}}]);
        },
        control(label) {
            if (!control) {
                control = {isConnected: true, querySelector: () => null};
                control.getAttribute = key => key === 'aria-label' ? control.label : null;
                listeners.visibilitychange();
            }
            control.label = label;
            watchers.get(control)();
        }
    };
}

for (const [app, domain] of [
    ['zalo', 'chat.zalo.me'], ['messenger', 'www.facebook.com'],
    ['facebook', 'www.facebook.com'], ['youtube', 'www.youtube.com'],
    ['tiktok', 'www.tiktok.com'], ['threads', 'www.threads.com'],
    ['gmail', 'mail.google.com']
]) {
    const tab = open(app, domain);
    for (const n of [1, 2, 2, 3, 1]) tab.title('(' + n + ') ' + app);
    tab.title('(99+) ' + app);
    tab.title(app);
    assert.deepEqual(tab.messages, ['unread:0', 'unread:1', 'unread:2', 'unread:3', 'unread:1', 'unread:100', 'unread:0']);
}
const gmail = open('gmail', 'mail.google.com');
gmail.title('Hộp thư đến (7) - Gmail');
gmail.title('Inbox (1,234) - Gmail');
gmail.title('Re: order (23) - Gmail');
gmail.control('Inbox, 1,234 unread');
assert.deepEqual(gmail.messages, ['unread:0', 'unread:7', 'unread:1234', 'unread:0', 'unread:1234']);
const fb = open('facebook', 'www.facebook.com');
fb.control('Thông báo, 2 thông báo chưa đọc');
fb.title('(2) Facebook');
fb.control('3 unread notifications');
fb.title('Facebook');
fb.control('Notifications');
assert.deepEqual(fb.messages, ['unread:0', 'unread:2', 'unread:3', 'unread:0']);
for (const [app, host] of [['sheets','docs.google.com'], ['spotify','open.spotify.com'], ['chatgpt','chatgpt.com']]) {
    const tab = open(app, host);
    tab.title('(2026) Project');
    tab.api.setAppBadge(1);
    tab.api.setAppBadge(2);
    tab.api.setAppBadge(3);
    tab.api.clearAppBadge();
    assert.deepEqual(tab.messages, ['unread:0', 'unread:1', 'unread:2', 'unread:3', 'unread:0']);
}
for (const tab of [open('gmail', 'accounts.google.com'), open('zalo', 'chat.zalo.me', true)]) {
    tab.title('(5) Login');
    assert.deepEqual(tab.messages, []);
}
if (process.argv[2]) {
    const exe = fs.readFileSync(process.argv[2]);
    assert(exe.includes(source));
    assert(exe.includes('--disable-notifications'));
    assert(!exe.includes('Social Lite - Tin nhắn mới'));
}
console.log('PASS: per-tab unread counts, duplicate updates, clearing, 99+, web badges, title and origin filters.');
