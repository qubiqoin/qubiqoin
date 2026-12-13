import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { request } from 'node:http';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { once } from 'node:events';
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
  const text = 'გამარჯობა ყველას 🎉';
  const message = await call('messages', { text }, auth);
  assert.equal(message.status, 201);
  assert.deepEqual({ ...message.body.message, createdAt: null }, { id: 1, text, ...user, createdAt: null });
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
  const { sid, user } = await store.authenticate('zarazi', password, false);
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
