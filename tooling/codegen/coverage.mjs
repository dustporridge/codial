import {readFileSync} from 'node:fs';
import {createRequire} from 'node:module';
import {verify,host,inputs} from '../client-kit/artifacts.mjs';
const ts = createRequire(new URL('../../clients/package.json', import.meta.url))('typescript');

const {contract}=verify(inputs(),'release',host);
const normalize=s=>s.replace(/\{[^}]+\}/g,'{}');
const supported=new Set();
for(const [path,verbs] of Object.entries(contract.paths)){
  for(const verb of Object.keys(verbs).filter(k=>['post','get'].includes(k))){
    supported.add(verb.toUpperCase()+' '+normalize(path));
  }
}
const file=new URL('../../clients/sdk/src/sdk/index.ts',import.meta.url);
const sdk=ts.createSourceFile('sdk.ts',readFileSync(file,'utf8'),ts.ScriptTarget.Latest,true);
const routes=new Set();
function visit(n){
  if(ts.isCallExpression(n)&&ts.isPropertyAccessExpression(n.expression)){
    const name=n.expression.name.text;
    const arg=n.arguments[0];
    if(['get','post'].includes(name)&&arg){
      let path='';
      if(ts.isStringLiteral(arg)||ts.isNoSubstitutionTemplateLiteral(arg)) path=arg.text;
      if(ts.isTemplateExpression(arg)){
        path=arg.head.text;
        for(const span of arg.templateSpans){
          if(path.endsWith('/'))path+='{}';
          path+=span.literal.text;
        }
      }
      if(path.startsWith('/api/'))routes.add(name.toUpperCase()+' '+path.split('?')[0]);
    }
  }
  ts.forEachChild(n,visit);
}
visit(sdk);
const missing=[...routes].filter(r=>!supported.has(r)).sort();
console.log('SDK 请求路径与 Rust OpenAPI 匹配 '+(routes.size-missing.length)+'/'+routes.size+'，未匹配 '+missing.length);
console.log(missing.join('\n'));
if(missing.length&&process.argv.includes('--strict'))process.exitCode=1;
