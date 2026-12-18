'use strict';
// Run with Node 22+ from the source root, optionally passing the release executable.
const vm = require('node:vm');
const fs = require('node:fs');
const assert = require('node:assert/strict');
const read = file => fs.readFileSync(file, 'utf8');
const apps = read('crates/social-lite/src/apps.rs');
const backend = read('vendor/wry/src/webview2/mod.rs');
assert(!/Object\.defineProperty\(window, ['"]ipc['"]/.test(backend));
assert(!apps.includes('window.ipc'));
assert(backend.includes('webview.add_WebMessageReceived'));
const shared = apps.split('const SHARED_CONTENT_SCRIPT: &str = r#"')[1].split('"#;')[0];
const threads = apps.split('const THREADS_EDITOR_SCRIPT: &str = r#"')[1].split('"#;')[0];
const spotify = read('crates/social-lite/src/spotify.js');
const invite = read('crates/social-lite/src/zalo-group.js');
const oldBridge="Object.defineProperty(window, 'ipc', { value: Object.freeze({ postMessage: s=> window.chrome.webview.postMessage(s) }) });";
const mockSheets='function ipc(a,c,e,f,g,h,k,l,q){return 123;}';
function env(hostname){
 const ctx = vm.createContext(vm.constants.DONT_CONTEXTIFY);
 const messages=[], handlers={};
 ctx.window=ctx;
 ctx.top=ctx;
 ctx.location={hostname};
 ctx.chrome={webview:{postMessage: m=>messages.push(m)}};
 ctx.addEventListener=(name,fn)=>{handlers[name]=fn};
 ctx.document={addEventListener:ctx.addEventListener,querySelector:()=>null,body:{}};
 ctx.MutationObserver=class {observe(){} disconnect(){}};
 return {ctx,handlers,messages};
}
const old=env('docs.google.com');
vm.runInContext(oldBridge,old.ctx);
assert.throws(()=>vm.runInContext(mockSheets,old.ctx),/Identifier 'ipc' has already been declared/);
for (const host of ['docs.google.com','mail.google.com','chat.zalo.me','threads.com']){
 const {ctx,handlers,messages}=env(host);
 vm.runInContext(shared,ctx);
 assert(!('ipc' in ctx));
 vm.runInContext(mockSheets,ctx);
 assert.equal(ctx.ipc(),123);
 const key=(key,ctrlKey=false)=>handlers.keydown({key,ctrlKey,preventDefault(){}});
 key('F5');key('6',true);key('r',true);
 assert.deepEqual(messages,host.endsWith('google.com')?['reload','switch:6']:['reload','switch:6','reload']);
 if(host==='threads.com'){
   vm.runInContext(threads,ctx);handlers.DOMContentLoaded();handlers.input();
   assert.deepEqual(messages.slice(-2),['threads:reading','threads:editing']);
 }
}
{
 const {ctx,handlers,messages}=env('open.spotify.com');
 ctx.location.origin='https://open.spotify.com';
 let label='Bật tiếng',volume=0,clicks=0;
 const button={
   isConnected:true, getAttribute:()=>label,
   click(){clicks++;label='Tắt tiếng';volume=0.6;}
 };
 ctx.document.querySelector=selector=>selector.includes('button')?button:{valueAsNumber:volume};
 ctx.setInterval=fn=>{handlers.poll=fn};
 ctx.setTimeout=fn=>fn();
 vm.runInContext(spotify,ctx);
 handlers.DOMContentLoaded();
 assert.equal(clicks,0);
 assert.deepEqual(messages,['spotify:muted']);
 ctx.__slSpotifyUnmute();
 ctx.__slSpotifyUnmute();
 assert.equal(clicks,1);
 assert.deepEqual(messages,['spotify:muted','spotify:audible']);
 label='Unmute';
 handlers.poll();
 assert.equal(messages.at(-1),'spotify:muted');
 label='Mute';volume=0;
 handlers.poll();
 assert.equal(messages.at(-1),'spotify:muted');
 button.disabled=true;
 ctx.__slSpotifyUnmute();
 assert.equal(clicks,1);
 const login=env('accounts.spotify.com');
 login.ctx.location.origin='https://accounts.spotify.com';
 vm.runInContext(spotify,login.ctx);
 assert.equal(login.ctx.__slSpotifyUnmute,undefined);
}
for (const origin of ['https://zalo.me','https://id.zalo.me','https://chat.zalo.me.example.org']) {
 const {ctx,messages}=env(new URL(origin).hostname);
 ctx.location.origin=origin;
 vm.runInContext(invite,ctx);
 assert.equal(ctx.__slOpenZaloGroup,undefined);
 assert.deepEqual(messages,[]);
}
{
 const {ctx,messages}=env('chat.zalo.me');
 ctx.location.origin='https://chat.zalo.me';
 let mounted=false, changed, disconnected=false;
 ctx.document.querySelector=()=>mounted?{}:null;
 ctx.MutationObserver=class {
   constructor(cb){changed=cb}
   observe(){}
   disconnect(){disconnected=true}
 };
 // Model Zalo Web's chunk loader and public UI behavior with a different module ID.
 const opened=[];
 const load=id=>{
   assert.equal(id,'mock-ui');
   return {action:{autoSelectGroupByLink:link=>opened.push(link)}};
 };
 load.m={
   'other':function(){},
   'mock-ui':function(){return {autoSelectGroupByLink:'GROUP_PREVIEW'}}
 };
 ctx.webpackJsonp=[];
 ctx.webpackJsonp.push=([,modules,[[key]]])=>modules[key]({}, {}, load);
 vm.runInContext(invite,ctx);
 assert.deepEqual(messages,[]);
 mounted=true;
 changed();
 assert.equal(disconnected,true);
 assert.deepEqual(messages,['zalo:ready']);
 ctx.__slOpenZaloGroup('aBc123');
 ctx.__slOpenZaloGroup('Other-2');
 ctx.__slOpenZaloGroup('bad/redirect');
 ctx.__slOpenZaloGroup('bad?url=example.com');
 assert.deepEqual(opened,['https://zalo.me/g/aBc123','https://zalo.me/g/Other-2']);
 assert.equal(ctx.location.href,undefined);
}
{
 const {ctx,messages}=env('chat.zalo.me');
 ctx.location.origin='https://chat.zalo.me';
 ctx.document.querySelector=()=>({});
 vm.runInContext(invite,ctx);
 ctx.__slOpenZaloGroup('valid');
 assert.deepEqual(messages,['zalo:ready','zalo:group-unavailable']);
 assert.equal(ctx.location.href,undefined);
}
{
 const {ctx,handlers,messages}=env('docs.google.com');
 vm.runInContext(shared,ctx);
 for(const key of ['0','+','=','-']){
   handlers.keydown({key,ctrlKey:true,preventDefault:()=>assert.fail('zoom key intercepted')});
 }
 assert.deepEqual(messages,[]);
 assert(read('crates/social-lite/src/main.rs').includes('.with_hotkeys_zoom(app == AppId::Sheets)'));
}
if(process.argv[2]){
 const binary=fs.readFileSync(process.argv[2]);
 assert(!binary.includes("Object.defineProperty(window, 'ipc'"));
 assert(!binary.includes("window.ipc"));
 assert(binary.includes(shared));assert(binary.includes(threads));
 assert(binary.includes(spotify));assert(binary.includes(invite));
 assert(binary.includes('--autoplay-policy=no-user-gesture-required'));
 assert(!binary.includes("sheets:load-error"));
}
console.log('PASS: Sheets IPC and zoom keys, Threads events, Spotify mute and Zalo group forwarding.');

