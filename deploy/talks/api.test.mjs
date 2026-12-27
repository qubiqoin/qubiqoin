import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { request } from 'node:http';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { once } from 'node:events';
import { DatabaseSync } from 'node:sqlite';
import test from 'node:test';
import { talksServer } from './api.mjs';
import { Store, credential } from './store.mjs';

const app = async (t, database = ':memory:') => {
  let now = Date.now();
  const server = talksServer({ database, now: () => now });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  t.after(() => new Promise(resolve => server.close(resolve)));
  function call(endpoint, body, options = {}) {
    const data = typeof body === 'string' ? body : JSON.stringify(body);
    const headers = {
      host: 'qubiqoin.com',
      'x-real-ip': '192.0.2.1',
      ...(options.native ? {} : { origin: 'https://qubiqoin.com', 'x-qbq-talks': '1', 'sec-fetch-site': 'same-origin' }),
      ...(options.cookie ? { cookie: options.cookie } : {}),
      ...(options.token ? { authorization: 'Bearer ' + options.token } : {}),
      ...(data ? { 'content-type': 'application/json', 'content-length': Buffer.byteLength(data) } : {}),
      ...options.headers,
    };
    return new Promise((resolve, reject) => {
      const req = request({
        hostname: '127.0.0.1', port: server.address().port,
        method: options.method || (data === undefined ? 'GET' : 'POST'),
        path: '/api/talks/' + endpoint, headers,
      }, async res => {
        let text = '';
        for await (const chunk of res) text += chunk;
        resolve({
          status: res.statusCode, body: JSON.parse(text), headers: res.headers,
          cookie: res.headers['set-cookie']?.[0].split(';')[0],
        });
      });
      req.on('error', reject);
      req.end(data);
    });
  }
  return { call, advance: seconds => { now += seconds * 1000; } };
};

test('auth, no secrets in responses, Unicode public messages, logout and session rotation', async t => {
  const { call } = await app(t);
  const login = { username: 'Nova', password: randomUUID() };
  const user = { username: 'nova', founder: false };
  const anon = await call('session');
  assert.equal(anon.headers['cache-control'], 'no-store');
  assert.equal(anon.cookie, undefined);
  assert.deepEqual(anon.body, { user: null });
  assert.equal((await call('messages', { text: 'Hi' })).status, 401);
  const register = await call('register', login);
  assert.deepEqual(register.body, { user });
  assert.match(register.cookie, /^__Host-qbq-talks=[A-Za-z0-9_-]{43}$/);
  const set = register.headers['set-cookie'][0];
  for (const flag of ['Path=/', 'HttpOnly', 'Secure', 'Max-Age=28800', 'SameSite=Strict']) {
    assert.ok(set.includes(flag));
  }
  assert.ok(!set.includes('Domain='));
  const auth = { cookie: register.cookie };
  assert.deepEqual((await call('session', undefined, auth)).body, { user });
  assert.equal((await call('register', { ...login, username: 'nova' })).status, 409);
  const guest = await call('login', { ...login, username: 'missing' });
  const wrong = await call('login', { ...login, password: randomUUID() });
  assert.equal(guest.status, 401);
  assert.deepEqual(guest.body, wrong.body);
  const text = 'Hello everyone 🎉';
  const message = await call('messages', { text }, auth);
  assert.equal(message.status, 201);
  assert.deepEqual({ ...message.body.message, createdAt: null }, { id: 1, text, ...user, createdAt: null, replyTo:null, reactions:{}, pinned:false });
  assert.ok(Date.parse(message.body.message.createdAt));
  assert.deepEqual((await call('messages')).body.messages, [message.body.message]);
  const rotated = await call('login', login, auth);
  assert.deepEqual(rotated.body, { user });
  assert.notEqual(rotated.cookie, auth.cookie);
  assert.equal((await call('session', undefined, auth)).body.user, null);
  const logout = await call('logout', {}, { cookie: rotated.cookie });
  assert.match(logout.headers['set-cookie'][0], /Max-Age=0/);
  assert.equal((await call('messages', { text }, { cookie: rotated.cookie })).status, 401);
});

test('only same-origin browser JSON writes or scoped native wallet requests', async t => {
  const { call } = await app(t);
  for (const headers of [
    { origin: 'https://example.org' }, { host: 'example.org' }, { 'sec-fetch-site': 'same-site' },
    { 'x-qbq-talks': '0' }, { origin: 'null' }, { 'x-real-ip': 'bad' },
  ]) {
    const rejected = await call('logout', {}, { headers });
    assert.equal(rejected.status, 403);
    assert.equal(rejected.headers['access-control-allow-origin'], undefined);
  }
  assert.equal((await call('logout', {}, { native: true })).status, 403);
  assert.equal((await call('register', {}, { headers: { 'content-type': 'text/plain' } })).status, 415);
  assert.equal((await call('register', 'invalid')).status, 400);
  assert.equal((await call('register', { text: 'x'.repeat(8192) })).status, 413);
  assert.equal((await call('register', { username: 'nova', password: randomUUID(), founder: true })).status, 400);
  assert.equal((await call('messages?token=ignored')).status, 404);
  assert.equal((await call('login', undefined, { method: 'OPTIONS' })).status, 404);
  assert.equal((await call('pair', { code: '' })).status, 403);
  assert.equal((await call('pair', { code: '' }, { native: true, cookie: 'a=b' })).status, 403);
});

test('registration reserves founder, rejects weak passwords, throttles accounts', async t => {
  const { call, advance } = await app(t);
  for (const username of ['Zarazi', 'ZaRaZi_S0kan1', 'support']) {
    assert.equal((await call('register', { username, password: randomUUID() })).status, 409);
  }
  for (const password of ['too short', 'password1234567890']) {
    assert.equal((await call('register', { username: 'nova', password })).status, 400);
  }
  const blocked = await call('register', { username: 'nova', password: randomUUID() });
  assert.equal(blocked.status, 429);
  assert.equal(blocked.headers['retry-after'], '3600');
  advance(3600);
  assert.equal((await call('login', { username: 'zarazi', password: randomUUID() })).status, 401);
  assert.equal((await call('register', { username: 'nova', password: randomUUID() })).status, 200);
});

test('wallet linking is single-use, chat-only, replaceable, revocable and time limited', async t => {
  const { call, advance } = await app(t);
  const reg = await call('register', { username: 'nova', password: randomUUID() });
  const auth = { cookie: reg.cookie };
  const issue = async () => (await call('code', {}, auth)).body.code;
  const pair = (code) => call('pair', { code }, { native: true });
  const expired = await issue();
  advance(180);
  assert.equal((await pair(expired)).status, 401);
  const replaced = await issue();
  const code = await issue();
  assert.equal((await pair(replaced)).status, 401);
  assert.match(code, /^[A-Z2-9]{4}(-[A-Z2-9]{4}){2}$/);
  const results = await Promise.all([pair(code.toLowerCase().replaceAll('-', ' ')), pair(code)]);
  assert.deepEqual(results.map(r => r.status).sort(), [200, 401]);
  const linked = results.find(r => r.status === 200);
  assert.deepEqual(linked.body.user, reg.body.user);
  assert.ok(Date.parse(linked.body.expiresAt));
  assert.equal(linked.cookie, undefined);
  const native = { native: true, token: linked.body.token };
  assert.equal((await call('code', {}, native)).status, 403);
  assert.equal((await call('register', {}, native)).status, 403);
  assert.equal((await call('messages', { text: 'Hello' }, { ...native, native: false })).status, 403);
  assert.equal((await call('messages', { text: 'Hello' }, native)).status, 201);
  assert.equal((await call('logout', {}, native)).status, 200);
  assert.equal((await call('messages', { text: 'Hello' }, native)).status, 401);
  const next = await pair(await issue());
  assert.equal((await call('logout', {}, auth)).status, 200);
  assert.equal((await call('messages', { text: 'Hello' }, { ...native, token: next.body.token })).status, 401);
});

test('content bounds, rate limits, feed expiry, session expiry and token expiry', async t => {
  const { call, advance } = await app(t);
  const reg = await call('register', { username: 'nova', password: randomUUID() });
  const auth = { cookie: reg.cookie };
  const { code } = (await call('code', {}, auth)).body;
  const { token } = (await call('pair', { code }, { native: true })).body;
  const post = (text) => call('messages', { text }, auth);
  for (const text of ['\u202eabc', ' '.repeat(10), 'a'.repeat(1001), code, 'https://example.org', 'a\u0000b']) {
    assert.equal((await post(text)).status, 400);
    advance(5);
  }
  assert.equal((await call('messages', { text: 'hi', username: 'zarazi' }, auth)).status, 400);
  for (let i = 0; i < 3; i++) assert.equal((await post(String(i))).status, 201);
  assert.equal((await post('too many')).status, 429);
  advance(8 * 3600);
  assert.equal((await post('expired')).status, 401);
  assert.equal((await call('messages', { text: 'expired' }, { native: true, token })).status, 401);
  assert.equal((await call('messages')).body.messages.length, 3);
  advance(30 * 86400);
  assert.deepEqual((await call('messages')).body.messages, []);
});

test('operator-only founder activation, durability, capped feed, moderation, no plaintext credentials', async t => {
  const dir = mkdtempSync(join(tmpdir(), 'qbq-talks-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const file = join(dir, 'test.sqlite');
  const store = new Store(file);
  const password = randomUUID();
  const verifier = await credential(password);
  store.activateFounder(verifier);
  assert.throws(() => store.activateFounder(verifier));
  await assert.rejects(store.authenticate('zarazi',password,false), {status:401});
  const { sid, user } = await store.authenticate('zarazi', password, false,store.founderCode());
  assert.deepEqual(user, { username: 'zarazi', founder: true });
  const { code } = store.issueCode(sid);
  const { token } = store.pair(code);
  for (let i = 0; i < 53; i++) store.post(user.username, 'test ' + i);
  store.close();
  const data = readFileSync(file);
  for (const secret of [password, sid, token, code]) assert.equal(data.includes(secret), false);
  const reopened = new Store(file);
  assert.deepEqual(reopened.user({ wallet: token }), user);
  assert.equal(reopened.recent().length, 50);
  assert.equal(reopened.recent()[0].text, 'test 3');
  assert.equal(reopened.recent()[0].founder, true);
  reopened.removeMessage(53);
  assert.equal(reopened.recent().at(-1).id, 52);
  reopened.disable('zarazi');
  assert.equal(reopened.user({ sid }), null);
  assert.equal(reopened.user({ wallet: token }), null);
  await assert.rejects(reopened.authenticate('zarazi', password, false), { status: 401 });
  reopened.close();
});

test('one public conversation, expiry, anti-spam, revocation and founder-only moderation',async t=>{
  const dir=mkdtempSync(join(tmpdir(),'qbq-admin-'));
  const file=join(dir,'room.db');
  const {call,advance}=await app(t,file);
  const operator=new Store(file);
  t.after(()=>operator.close());
  t.after(()=>rmSync(dir,{recursive:true,force:true}));
  const password=randomUUID(),username='zarazi';
  operator.activateFounder(await credential(password));
  const founderCode=operator.founderCode();
  const admin=await call('login',{username,password,founderCode});
  assert.equal(admin.status,200);
  assert.equal((await call('login',{username,password,founderCode})).status,401);
  const manager={cookie:admin.cookie};
  const {cookie}=await call('register',{username:'user_007',password:randomUUID()});
  const member={cookie};
  assert.equal((await call('admin',undefined,member)).status,403);
  const code=(await call('code',{},manager)).body.code;
  const native={native:true, token:(await call('pair',{code},{native:true})).body.token};
  const action=(op,auth=manager)=>call('moderate',{action:op,username:'user_007'},auth);
  assert.equal((await action('ban',native)).status,403);
  assert.equal((await action('ban',member)).status,403);
  const post=(text,channel='mining',replyTo=null,auth=member)=>call('messages',{text,channel,replyTo},auth);
  const message=(await post('Mining update')).body.message;
  assert.equal((await post('Mining  UPDATE','help')).status,429);
  assert.equal((await post('reply','help',message.id)).status,201);
  advance(6);
  assert.equal((await post('news','announcements')).status,403);
  assert.equal((await post('FDR-'+'b'.repeat(32))).status,400);
  assert.equal((await post('news','announcements',null,manager)).status,201);
  const reply=await post('Good work','mining',message.id,manager);
  assert.equal(reply.body.message.replyTo,message.id);
  assert.equal((await call('react',{id:message.id,emoji:'👍'},member)).status,200);
  assert.equal((await call('moderate',{id:message.id,action:'pin'},manager)).status,200);
  const room=(await call('messages?channel=mining')).body;
  assert.equal(room.messages[0].pinned,true);
  assert.deepEqual(room.messages[0].reactions,{'👍':1});
  assert.equal(room.messages.length,4);
  assert.deepEqual(room,(await call('messages')).body);
  assert.equal(room.online,2);
  assert.deepEqual(room.pinned,room.messages[0]);
  assert.equal((await call('moderate',{id:reply.body.message.id,action:'pin'},member)).status,403);
  assert.equal((await call('moderate',{id:reply.body.message.id,action:'pin'},manager)).status,200);
  const repinned=(await call('messages?channel=general')).body;
  assert.deepEqual(repinned.messages.filter(m=>m.pinned).map(m=>m.id),[reply.body.message.id]);
  assert.equal((await call('moderate',{id:reply.body.message.id,action:'unpin'},manager)).status,200);
  assert.equal((await call('messages')).body.pinned,null);
  assert.equal((await call('moderate',{id:message.id,action:'remove'},manager)).status,200);
  assert.equal((await call('messages?channel=mining')).body.messages[0].replyTo,null);
  advance(6);
  assert.equal((await action('mute')).status,200);
  assert.equal((await post('muted')).status,403);
  assert.equal((await action('unmute')).status,200);
  assert.equal((await post('returned')).status,201);
  const grant=(await call('code',{},member)).body.code;
  const linked={native:true,token:(await call('pair',{code:grant},{native:true})).body.token};
  assert.equal((await action('ban')).status,200);
  assert.equal((await post('blocked')).status,401);
  assert.equal((await post('blocked','help',null,linked)).status,401);
  const list=(await call('admin?search=user_',undefined,manager)).body;
  assert.equal(list.users[0].banned,true);
  assert.equal(list.audit[0].action,'ban');
  assert.equal((await action('unban')).status,200);
  assert.equal((await post('old session')).status,401);
  assert.equal((await call('moderate',{action:'ban',username:'zarazi'},manager)).status,403);
  advance(3601);
  assert.equal((await call('admin',undefined,manager)).status,403);
  const stale=operator.founderCode();
  assert.equal((await call('login',{username,password,founderCode:stale})).status,401);
});

test('history keeps legacy posts, replies and reactions while resolving old pins without gaps', async t => {
  const dir = mkdtempSync(join(tmpdir(), 'qbq-history-'));
  const path = join(dir, 'talks.db');
  // Populate the old schema exactly as a multi-room installation would.
  new Store(path).close();
  const db = new DatabaseSync(path);
  const now = Date.now();
  const aliases = ['general','mining','exchange','developers','help','announcements'];
  const insert = db.prepare("INSERT INTO messages(username,text,created,channel,pinned,reply_to) VALUES ('zarazi',?,?,?,?,?)");
  for (let id=1; id<=123; id++) {
    insert.run('Message '+id, now, aliases[id%aliases.length], Number(id===1 || id===54), id===73 ? 1 : null);
  }
  db.prepare("INSERT INTO reactions VALUES(1,'zarazi','🔥')").run();
  db.prepare("INSERT INTO audit(action,target,created) VALUES('pin','54',?),('pin','1',?)").run(now,now);
  db.close();
  const { call, advance } = await app(t, path);
  t.after(() => rmSync(dir,{recursive:true,force:true}));
  const first = (await call('messages')).body;
  assert.equal(first.pinned.id, 1);
  assert.deepEqual(first.pinned.reactions, {'🔥':1});
  assert.equal(first.messages.length, 51);
  assert.equal(first.nextBefore, 74);
  for (const alias of aliases) {
    assert.deepEqual((await call('messages?channel='+alias)).body, first);
  }
  const second = (await call('messages?before='+first.nextBefore)).body;
  assert.equal(second.nextBefore,24);
  assert.equal(second.messages.at(-1).replyTo,1);
  assert.deepEqual(second.pinned, first.pinned);
  assert.ok(second.messages.every(m=>!m.pinned));
  const third = (await call('messages?channel=general&before='+second.nextBefore)).body;
  assert.equal(third.nextBefore,null);
  const all = [...third.messages,...second.messages,...first.messages.slice(1)];
  assert.deepEqual(all.map(m=>m.id), Array.from({length:123},(_,i)=>i+1));
  assert.deepEqual(all.filter(m=>m.pinned),[first.pinned]);
  assert.ok(all.every(m=>!Object.hasOwn(m,'channel')));
  const check = new DatabaseSync(path, {readOnly:true});
  assert.equal(check.prepare('SELECT count(distinct channel) n FROM messages').get().n,6);
  assert.equal(check.prepare('SELECT count(*) n FROM messages').get().n,123);
  check.close();
  for (const before of ['0','-1','1e2','01','1.2','9007199254740992','']) {
    assert.equal((await call('messages?before='+before)).status,400);
  }
  assert.equal((await call('messages?before=1&before=2')).status,404);
  assert.equal((await call('messages?channel=unknown')).status,400);
  advance(30*86400);
  assert.deepEqual((await call('messages')).body,{messages:[],members:[],online:0,nextBefore:null,pinned:null});
});

test('modern and 1.1.1 wallet clients share the same replies, reactions and anti-spam budget', async t => {
  const { call, advance } = await app(t);
  const { cookie } = await call('register',{username:'orbit', password:randomUUID()});
  const { code } = (await call('code',{}, {cookie})).body;
  const { token } = (await call('pair',{code},{native:true})).body;
  const native = {native:true,token};
  const wallet = await call('messages',{channel:'general',text:'First wallet post',replyTo:null},native);
  assert.equal(wallet.status,201);
  const reply = await call('messages',{text:'Reply from web',replyTo:wallet.body.message.id},{cookie});
  assert.equal(reply.status,201);
  const again = await call('messages',{text:'FIRST\u200b wallet... post!!',channel:'developers'},native);
  assert.equal(again.status,429);
  assert.equal((await call('messages',{text:'Slow down'},{cookie})).status,429);
  advance(6);
  assert.equal((await call('messages',{text:'\u200b\ufe0f'},native)).status,400);
  assert.equal((await call('messages',{text:'Reply to missing',replyTo:1000},native)).status,400);
  assert.equal((await call('messages',{text:'New wallet message'},native)).status,201);
  assert.equal((await call('react',{id:reply.body.message.id,emoji:'🎉'},native)).status,200);
  const current = (await call('messages')).body;
  assert.deepEqual(current,(await call('messages?channel=general')).body);
  assert.equal(current.messages.length,3);
  assert.equal(current.messages[1].replyTo,wallet.body.message.id);
  assert.deepEqual(current.messages[1].reactions,{'🎉':1});
  assert.equal((await call('moderate',{action:'pin',id:1},native)).status,403);
});

test('rolling duplicate and burst limits persist across restarts', async t => {
  const dir = mkdtempSync(join(tmpdir(),'qbq-burst-'));
  t.after(()=>rmSync(dir,{recursive:true,force:true}));
  const path = join(dir,'talks.db');
  let now = Date.now();
  const initial = new Store(path,()=>now);
  await initial.authenticate('reader',randomUUID(),true);
  initial.post('reader','Welcome to Talks');
  initial.post('reader','Here is my question','developers');
  initial.post('reader','What does this mean?','help');
  initial.close();
  const reopened = new Store(path,()=>now);
  try {
    assert.throws(()=>reopened.post('reader','Another one','mining'),{status:429});
    now+=5000;
    assert.throws(()=>reopened.post('reader','WELCOME to TALKS!!!'),{status:429});
    now+=55000;
    assert.equal(reopened.post('reader','Welcome to Talks').id,4);
  } finally { reopened.close(); }
});

test('founder badges persist, affect history and never confer administrative access', async t => {
  const dir = mkdtempSync(join(tmpdir(),'talks-badges-'));
  const file = join(dir,'room.db');
  const {call,advance}=await app(t,file);
  const operator=new Store(file);
  t.after(()=>operator.close());
  t.after(()=>rmSync(dir,{recursive:true,force:true}));
  const password=randomUUID();
  operator.activateFounder(await credential(password));
  const manager={cookie:(await call('login',{username:'zarazi',password,founderCode:operator.founderCode()})).cookie};
  const username='comet';
  const member={cookie:(await call('register',{username,password:randomUUID()})).cookie};
  const code=(await call('code',{},manager)).body.code;
  const wallet={native:true,token:(await call('pair',{code},{native:true})).body.token};
  const mod=(action,auth=manager,name=username)=>call('moderate',{action,username:name},auth);
  const original=(await call('messages',{text:'Hello!'},member)).body.message;
  await call('moderate',{action:'pin',id:original.id},manager);
  const before=(await call('messages')).body;
  assert.equal(before.messages[0].verified,undefined);
  assert.equal((await call('register',{username:'fake',password:randomUUID(),verified:true})).status,400);
  assert.equal((await call('messages',{text:'Hi',verified:true},member)).status,400);
  assert.equal((await mod('verify',{})).status,401);
  assert.equal((await mod('verify',member)).status,403);
  assert.equal((await mod('verify',wallet)).status,403);
  assert.equal((await mod('verify',manager,'ZARAZI')).status,403);
  assert.equal((await mod('verify',manager,'nobody')).status,404);
  assert.equal((await mod('verify')).status,200);
  assert.equal((await mod('verify')).status,409);
  assert.equal((await call('session',undefined,member)).body.user.verified,true);
  assert.equal((await call('admin',undefined,member)).status,403);
  assert.equal((await call('admin',undefined,wallet)).status,403);
  assert.equal((await mod('unverify',member)).status,403);
  const feed=(await call('messages')).body;
  assert.notEqual(before.badgeRevision,feed.badgeRevision);
  assert.equal(feed.pinned.verified,true);
  assert.equal(feed.members[0].verified,true);
  assert.equal(feed.messages[0].verified,true);
  assert.equal(feed.messages[0].founder,false);
  const post=await call('messages',{text:'Another post'},member);
  assert.equal(post.body.message.verified,true);
  const reopened=new Store(file);
  assert.equal(reopened.room().messages[0].verified,true);
  reopened.close();
  const list=await call('admin?search=com&status=verified',undefined,manager);
  assert.equal(list.status,200);
  assert.equal(list.body.total,1);
  assert.equal(list.body.stats.verified,1);
  assert.equal(list.body.stats.messages24h,2);
  assert.equal(list.body.users[0].posts,2);
  assert.equal(list.body.audit[0].action,'verify');
  assert.equal((await call('admin?status=all&status=banned',undefined,manager)).status,404);
  assert.equal((await call('admin?status=__proto__',undefined,manager)).status,400);
  assert.equal((await call('admin?offset=1e2',undefined,manager)).status,400);
  assert.equal((await mod('unverify')).status,200);
  assert.equal((await call('messages')).body.pinned.verified,undefined);
  assert.equal((await mod('verify')).status,200);
  assert.equal((await mod('ban')).status,200);
  assert.equal((await call('messages')).body.messages[0].verified,undefined);
  assert.equal((await mod('verify')).status,409);
  assert.equal((await mod('unban')).status,200);
  assert.equal((await call('admin?status=eligible',undefined,manager)).body.total,1);
  advance(3601);
  assert.equal((await call('admin',undefined,manager)).status,403);
  assert.equal((await mod('verify')).status,401);
});

test('private visitor totals separate guest tabs and unique accounts, expire and expose no identifiers',async t=>{
  const dir=mkdtempSync(join(tmpdir(),'talks-presence-'));
  const file=join(dir,'room.db');
  const {call,advance}=await app(t,file);
  const isolated=await app(t,file);
  const operator=new Store(file);
  t.after(()=>operator.close());
  t.after(()=>rmSync(dir,{recursive:true,force:true}));
  const password=randomUUID();
  operator.activateFounder(await credential(password));
  const manager={cookie:(await call('login',{username:'zarazi',password,founderCode:operator.founderCode()})).cookie};
  const member={cookie:(await call('register',{username:'aurora',password:randomUUID()})).cookie};
  const inspect=async()=> (await call('admin',undefined,manager)).body.presence;
  const view=(id,cookie)=>call('session',undefined,{headers:{'x-qbq-talks-view':id},cookie});
  const [a,b,c]=['a','b','c'].map(x=>x.repeat(32));
  assert.equal((await call('admin')).status,403);
  await view(a);
  await view(a);
  await view('invalid');
  await view(b);
  assert.equal((await inspect()).guests,2);
  assert.equal((await view(a)).body.presence,undefined);
  assert.equal((await call('messages')).body.presence,undefined);
  await view(a,member.cookie);
  await view(c,member.cookie);
  const online=await inspect();
  assert.equal(online.members,1);
  assert.equal(online.guests,1);
  assert.equal(online.peaks.length,12);
  assert.equal(online.peaks.at(-1).guests,2);
  for(const secret of [a,b,c,'aurora','192.0.2.1',member.cookie]) assert(!JSON.stringify(online).includes(secret));
  assert.equal((await call('moderate',{action:'signout',username:'aurora'},manager)).status,200);
  assert.equal((await inspect()).members,0);
  assert.equal((await call('session',undefined,member)).body.user,null);
  advance(76);
  assert.equal((await inspect()).guests,0);
  assert.equal((await isolated.call('admin',undefined,manager)).body.presence.guests,0);
  const raw=new DatabaseSync(file,{readOnly:true});
  for(const row of raw.prepare('SELECT name FROM sqlite_schema WHERE type=\'table\'').all()){
    if(row.name.startsWith('sqlite_'))continue;
    const data=JSON.stringify(raw.prepare('SELECT * FROM '+row.name).all());
    assert(!data.includes(a) && !data.includes(b) && !data.includes(c));
  }
  raw.close();
});

test('online names require a signed-in visible tab and current session, independent of posts', async t => {
  const dir = mkdtempSync(join(tmpdir(),'talks-members-'));
  const file = join(dir,'room.db');
  const {call,advance} = await app(t,file);
  const operator = new Store(file);
  t.after(() => operator.close());
  t.after(() => rmSync(dir,{recursive:true,force:true}));
  const password = randomUUID();
  operator.activateFounder(await credential(password));
  const manager = {cookie:(await call('login',{username:'zarazi',password,founderCode:operator.founderCode()})).cookie};
  const login = {username:'nova',password:randomUUID()};
  const member = await call('register', login);
  const other = await call('register',{username:'alex',password:randomUUID()});
  const view = async (id, auth) => (await call('session',undefined,{
    headers:{'x-qbq-talks-view':id.repeat(32)},cookie:auth?.cookie,
  })).body.roster;
  const mod = action => call('moderate',{username:login.username,action},manager);
  await call('messages',{text:'A recent author can be offline.'},{cookie:member.cookie});
  assert.equal((await call('session',undefined,{cookie:member.cookie})).body.roster,undefined);
  assert.equal(await view('z',member),undefined);
  assert.deepEqual(await view('a'),{total:0,windowSeconds:75});
  await view('b',member);
  await view('c',member);
  assert.deepEqual(await view('a'),{total:1,windowSeconds:75});
  assert.deepEqual(await view('d',other),{total:2,windowSeconds:75,members:[other.body.user,member.body.user]});
  await mod('verify');
  assert.equal((await view('d',other)).members[1].verified,true);
  await call('logout',{},{cookie:member.cookie});
  assert.deepEqual((await view('d',other)).members,[other.body.user]);
  const again = await call('login',login);
  const second = await call('login',login);
  await view('b',again);
  await view('c',second);
  await call('logout',{},{cookie:again.cookie});
  assert.equal((await view('d',other)).total,2);
  await mod('ban');
  assert.equal((await view('d',other)).total,1);
  assert.deepEqual(await view('c',second),{total:1,windowSeconds:75});
  advance(75);
  assert.deepEqual(await view('a'),{total:0,windowSeconds:75});
  advance(8*3600-76);
  assert.equal((await view('d',other)).total,1);
  advance(1);
  assert.deepEqual(await view('a'),{total:0,windowSeconds:75});
});

test('additive migration leaves historical members unverified and preserves posts, pins and reactions',t=>{
  const dir=mkdtempSync(join(tmpdir(),'talks-upgrade-'));
  const file=join(dir,'room.db');
  t.after(()=>rmSync(dir,{recursive:true,force:true}));
  const legacy=new DatabaseSync(file);
  legacy.exec(`CREATE TABLE users(username TEXT PRIMARY KEY,salt BLOB,verifier BLOB,
    disabled INTEGER NOT NULL DEFAULT 0,muted_until INTEGER NOT NULL DEFAULT 0) STRICT;
    INSERT INTO users VALUES('early',randomblob(16),randomblob(32),0,0);
    CREATE TABLE messages(id INTEGER PRIMARY KEY AUTOINCREMENT,username TEXT NOT NULL REFERENCES users,
      created INTEGER NOT NULL,text TEXT NOT NULL,pinned INTEGER NOT NULL DEFAULT 0) STRICT;
    CREATE TABLE reactions(message INTEGER NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
      username TEXT NOT NULL REFERENCES users,emoji TEXT NOT NULL,PRIMARY KEY(message,username,emoji)) STRICT;`);
  legacy.prepare("INSERT INTO messages VALUES(5,'early',?,'Old post',1)").run(Date.now());
  legacy.exec("INSERT INTO reactions VALUES(5,'early','👍')");
  legacy.close();
  for(let i=0;i<2;i++){
    const store=new Store(file);
    try {
      const data=store.room();
      assert.equal(data.pinned.id,5);
      assert.equal(data.pinned.text,'Old post');
      assert.equal(data.pinned.verified,undefined);
      assert.deepEqual(data.pinned.reactions,{'👍':1});
    }finally{store.close();}
  }
});
