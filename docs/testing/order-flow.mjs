import {execFileSync} from 'node:child_process';
import {mkdtempSync, mkdirSync, writeFileSync, rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join, resolve} from 'node:path';
import {DatabaseSync} from 'node:sqlite';
import assert from 'node:assert/strict';

const binary = process.argv[2] ? resolve(process.argv[2]) : resolve(import.meta.dirname,'../../server/target/release/codial' + (process.platform === 'win32' ? '.exe' : ''));
const dir = mkdtempSync(join(tmpdir(), 'codial-qa-'));
const root = join(dir, '订单 QA');
const app = join(root, '订单 backend');
const env = {...process.env, CODIAL_HOME:join(dir,'home')};
delete env.CODIAL_WORKSPACE;
const cli = (...args) => execFileSync(binary,[...args,'--root',root],{encoding:'utf8',env,timeout:30000});
const put = (name,src) => writeFileSync(join(app,name+'.java'),src);
const service = arg => put('OrderService','@Service class OrderService { PaymentService payment; OrderMapper mapper; public void list(){mapper.selectAll(); payment.pay('+arg+');} public void list(String name){} static class Details { int count(){return 1;} } }');
const payment = () => put('PaymentService','@Service class PaymentService { public void pay(int n){} public void pay(String n){} }');
function check(label,type) {
  const {totals} = JSON.parse(cli('scan'));
  const db = new DatabaseSync(join(root,'.codial/state.sqlite3'),{readOnly:true});
  try {
    const rows = section => db.prepare('SELECT body FROM analysis_rows WHERE section=?').all(section).map(r=>JSON.parse(r.body));
    const edges = rows('methodEdges').map(e=>[e.from,e.to].map(s=>s.replace(/^backend:java:/,'')).join(' -> ')).sort();
    console.log(label,totals,edges);
    assert.equal(totals.routes,1);
    assert.equal(totals.units,type ? 5 : 4);
    assert.deepEqual(edges,['OrderController#list -> OrderService#list()','OrderService#list() -> OrderMapper#selectAll',...(type?['OrderService#list() -> PaymentService#pay('+type+')']:[])]);
  } finally { db.close(); }
}
try {
  mkdirSync(app,{recursive:true});
  cli('init');
  cli('project','add',app,'--id','backend','--stacks','java');
  assert.equal(JSON.parse(cli('scan')).totals.units,0);
  put('OrderController','@RestController class OrderController { OrderService service; @GetMapping("/orders") public void list(){service.list();} }');
  put('OrderMapper','@Mapper interface OrderMapper { void selectAll(); }');
  payment();
  service('1');
  check('cold','int');
  check('warm','int');
  service('"one"');
  check('changed','String');
  rmSync(join(app,'PaymentService.java'));
  check('removed',null);
  payment();
  check('restored','String');
  assert.deepEqual(JSON.parse(cli('project','remove','backend')),[]);
  console.log('PASS');
} finally { rmSync(dir,{recursive:true,force:true,maxRetries:3}); }
