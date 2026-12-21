// Local protocol fixture. Never contacts a provider.
import {createInterface} from 'node:readline';
import {existsSync,writeFileSync} from 'node:fs';
const send = message => console.log(JSON.stringify({jsonrpc:'2.0', ...message}));
let prompt;
for await (const line of createInterface({input: process.stdin})) {
  const {method,params,id} = JSON.parse(line);
  switch(method) {
    case 'initialize':
      send({id,result:{protocolVersion:1, agentCapabilities:{},authMethods:[{id:'browser',name:'Sign in'}]}});
      break;
    case 'tools/list':
      send({id,result:{tools:[{name:'fixture_read',inputSchema:{type:'object'}}]}});
      break;
    case 'session/set_mode':
      send({id,result:{}});
      break;
    case 'authenticate':
      if(params.methodId !== 'browser') throw Error('unknown method');
      writeFileSync(process.argv[2], 'ok');
      send({id,result:{}});
      break;
    case 'session/new':
      if (!existsSync(process.argv[2])) send({id,error:{code:-32000,message:'Authentication required'}});
      else {
        if(params.mcpServers?.length) writeFileSync(process.argv[2]+'.servers',JSON.stringify(params.mcpServers));
        send({id,result:{sessionId:'fixture',modes:{currentModeId:'ask',availableModes:[{id:'ask',name:'Ask'},{id:'code',name:'Code'}]}}});
      }
      break;
    case 'session/prompt':
      writeFileSync(process.argv[2]+'.prompt',JSON.stringify(params.prompt));
      if(JSON.stringify(params.prompt).includes('Codial 节点知识提案')){
        const content = JSON.stringify(params.prompt).includes('verified-note') ? '# Updated' : '# Draft';
        send({method:'session/update',params:{sessionId:'fixture',update:{sessionUpdate:'agent_message_chunk',content:{type:'text',text:content}}}});
        send({id,result:{stopReason:'end_turn'}});
        break;
      }
      if(JSON.stringify(params.prompt).includes('say-hello')){
        writeFileSync(process.argv[2]+'.hello-prompt',JSON.stringify(params.prompt));
        send({method:'session/update',params:{sessionId:'fixture',update:{sessionUpdate:'agent_message_chunk',content:{type:'text',text:'hello-codial'}}}});
        send({id,result:{stopReason:'end_turn'}});
        break;
      }
      prompt = id;
      send({id:500,method:'session/request_permission',params:{
        sessionId:'fixture',toolCall:{toolCallId:'tool',title:'codial_status'},
        options:[{optionId:'allow',kind:'allow_once',name:'Allow'}],
      }});
      break;
    case 'session/cancel':
      send({id:prompt,result:{stopReason:'cancelled'}});
      break;
  }
}
