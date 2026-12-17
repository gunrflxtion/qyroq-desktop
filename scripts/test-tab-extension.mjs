// Chrome API simulation. No account, browser profile, or external network.
import fs from "node:fs";
import vm from "node:vm";
import assert from "node:assert/strict";
import {spawn} from "node:child_process";
import {createHash} from "node:crypto";
const ext = new URL("../browser-extension/", import.meta.url);
const manifest = JSON.parse(fs.readFileSync(new URL("manifest.json",ext)));
const id=createHash("sha256").update(Buffer.from(manifest.key,"base64")).digest("hex")
  .slice(0,32).replace(/./g,c=>String.fromCharCode(97+parseInt(c,16)));
assert.deepEqual(manifest.permissions,["activeTab","scripting","nativeMessaging"]);
const event=()=>({addListener(fn){this.fire=fn;}});
const tab={id:12,active:true,url:"http://127.0.0.1:18552/work"};
let badge="",closed=false,reply,secret=false,doc="fixture-document";
const live=process.argv[2];
const port={onMessage:event(),onDisconnect:event(),disconnect(){closed=true; child?.stdin.end();},postMessage(data){
  reply=data;
  if(!child)return;
  const bytes=Buffer.from(JSON.stringify(data)),header=Buffer.alloc(4);
  header.writeUInt32LE(bytes.length);
  child.stdin.write(Buffer.concat([header,bytes]));
}};
const child=live?spawn(live,["chrome-extension://"+id+"/"]):null;
if(child){
  let buf=Buffer.alloc(0);
  child.stdout.on("data",bytes=>{
    buf=Buffer.concat([buf,bytes]);
    while(buf.length>=4 && buf.length>=4+buf.readUInt32LE()){
      const end=buf.readUInt32LE()+4;
      port.onMessage.fire(JSON.parse(buf.subarray(4,end)));
      buf=buf.subarray(end);
    }
  });
  child.on("exit",()=>{port.onDisconnect.fire();console.log("Native host closed")});
  setTimeout(()=>port.disconnect(),120000).unref();
}
const chrome={
 action:{onClicked:event(),setBadgeText({text}){badge=text;console.log("Badge",text)}},
 tabs:{onRemoved:event(),onUpdated:event(),onActivated:event(),get:async()=>tab},
 runtime:{connectNative(name){assert.equal(name,"io.qyroq.tab");return port}},
 scripting:{async executeScript({target,func,args=[]}){
   assert.equal(target.tabId,tab.id);
   if(args.length)assert.equal(target.documentIds[0],"fixture-document");
   return [{documentId:doc,result:func(...args)}];
 }}
};
const context={chrome,URL,location:new URL(tab.url),document:{visibilityState:"visible",querySelector:()=>secret,body:{innerText:"Synthetic workspace · unsaved draft 42"}},window:{getSelection:()=>""},performance:{getEntriesByType:()=>[]}};
vm.runInNewContext(fs.readFileSync(new URL("worker.js",ext),"utf8"),context);
await chrome.action.onClicked.fire(tab);
assert.equal(reply.origin,"http://127.0.0.1:18552");
if(!live){
 port.onMessage.fire({paired:true}); assert.equal(badge,"ON");
 const send=async op=>{port.onMessage.fire({id:1,op});await new Promise(r=>setImmediate(r));};
 await send("text");assert.equal(reply.text,context.document.body.innerText);
 secret=true;await send("text");assert.ok(reply.error);
 secret=false;doc="changed";await send("text");assert.ok(closed);
 doc="fixture-document";closed=false;await chrome.action.onClicked.fire(tab);
 chrome.tabs.onActivated.fire({tabId:22});assert.ok(closed);
 closed=false;await chrome.action.onClicked.fire(tab);
 await send("arbitrary");assert.ok(closed);
 console.log("Extension fixture checks passed");
}
