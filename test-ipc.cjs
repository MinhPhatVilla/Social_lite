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
if(process.argv[2]){
 const binary=fs.readFileSync(process.argv[2]);
 assert(!binary.includes("Object.defineProperty(window, 'ipc'"));
 assert(!binary.includes("window.ipc"));
 assert(binary.includes(shared));assert(binary.includes(threads));
 assert(!binary.includes("sheets:load-error"));
}
console.log('PASS: IPC collision reproduced on old bridge, Sheets declaration works on new bridge, F5, Ctrl+6, Ctrl+R and Threads events passed.');

