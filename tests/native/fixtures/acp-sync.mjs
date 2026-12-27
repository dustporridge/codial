import {createInterface} from 'node:readline';
import {appendFileSync, existsSync, readFileSync} from 'node:fs';
import {execFileSync} from 'node:child_process';
import {randomUUID} from 'node:crypto';
import assert from 'node:assert/strict';

const log = process.argv[2];
const send = data => console.log(JSON.stringify({jsonrpc:'2.0', ...data}));
let server;
function call(name, args={}, fail=false) {
  const env = {...process.env,...Object.fromEntries(server.env.map(e=>[e.name,e.value]))};
  const input = JSON.stringify({jsonrpc:'2.0',id:1,method:'tools/call',params:{name,arguments:args}})+'\n';
  const {result} = JSON.parse(execFileSync(server.command,server.args,{env,input,encoding:'utf8'}));
  assert.equal(result.isError,fail,JSON.stringify(result));
  if (!fail) return JSON.parse(result.content[0].text);
}
for await (const line of createInterface({input: process.stdin})) {
  const {method,params,id}=JSON.parse(line);
  if (method==='initialize') {
    send({id,result:{protocolVersion:1,agentCapabilities:{
      loadSession:true,
      ...(log.endsWith('beta')?{sessionCapabilities:{list:{}}}:{})
    }}});
  } else if(method==='session/list'){
    const native=JSON.parse(readFileSync(log,'utf8').split('\n')[0]).sessionId;
    send({id,result:params.cursor
      ? {sessions:[{sessionId:'unbound',cwd:process.cwd(),title:'Native only'}]}
      : {sessions:[{sessionId:native,cwd:process.cwd(),title:'Current'}],nextCursor:'next'}});
  } else if (method==='session/new'||method==='session/load') {
    server=params.mcpServers.find(s=>s.name==='codial');
    if(method==='session/load' && existsSync(log+'.lost')) send({id,error:{code:-32602,message:'missing'}});
    else send({id,result:method==='session/new'?{sessionId:randomUUID()}:{}});
  } else if (method==='session/prompt') {
    const sessionId=params.sessionId;
    const sync=JSON.stringify(params.prompt).includes('[Codial internal history sync]');
    const event={sessionId,sync};
    if(sync && existsSync(log+'.hold')){
      call('codial_chat_context');
      appendFileSync(log+'.started','ready');
      continue;
    }
    if(sync && !existsSync(log+'.skip')){
      const ctx=call('codial_chat_context');
      event.strategy=ctx.strategy;
      event.from=ctx.requiredHistory.fromSeq;
      event.through=ctx.memory?.coveredThroughSeq;
      const summary={goals:['continue'],constraints:[],decisions:[],completed:[],pending:[],affectedFiles:[]};
      const payload={summary,syncId:ctx.syncId};
      call('codial_chat_context',{chatId:'another'},true);
      call('codial_status',{},true);
      if(event.from<=ctx.targetSeq) call('codial_chat_sync_complete',payload,true);
      for(let fromSeq=event.from;fromSeq<=ctx.targetSeq;){
        const page=call('codial_chat_history',{fromSeq,limit:1});
        assert.equal(page.messages[0].seq,fromSeq);
        fromSeq=page.nextSeq;
      }
      call('codial_chat_sync_complete',payload);
    }
    appendFileSync(log,JSON.stringify(event)+'\n');
    send({method:'session/update',params:{sessionId,update:{sessionUpdate:'agent_message_chunk',content:{type:'text',text:sync?'hidden':'reply'}}}});
    send({id,result:{stopReason:'end_turn'}});
  } else if(id!=null) send({id,result:{}});
}
