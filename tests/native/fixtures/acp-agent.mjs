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
    case 'authenticate':
      if(params.methodId !== 'browser') throw Error('unknown method');
      writeFileSync(process.argv[2], 'ok');
      send({id,result:{}});
      break;
    case 'session/new':
      if (!existsSync(process.argv[2])) send({id,error:{code:-32000,message:'Authentication required'}});
      else send({id,result:{sessionId:'fixture'}});
      break;
    case 'session/prompt':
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
