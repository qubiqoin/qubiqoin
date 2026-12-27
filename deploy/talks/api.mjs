import { createServer } from 'node:http';
import { isIP } from 'node:net';
import { ApiError, Store, sessionKey, sessionSeconds, usernameOf } from './store.mjs';

const routes = new Set(['GET /session', 'GET /messages', 'POST /messages', 'POST /register',
  'POST /login', 'POST /logout', 'POST /pair', 'POST /code', 'POST /react', 'GET /admin', 'POST /moderate']);
const prefix = '/api/talks';
const browserOrigin = 'https://qubiqoin.com';
export const devOrigin = 'http://127.0.0.1:40921';
const maxBytes = 8192;

// In-memory, bounded, single-process budgets. No client addresses in SQLite.
class Budgets {
  #buckets = new Map();
  #now;
  constructor(now) { this.#now = now; }
  prune() {
    const now = this.#now();
    for (const [key, row] of this.#buckets) {
      if (row.until <= now) this.#buckets.delete(key);
    }
  }
  take(key, limit, seconds = 60) {
    const now = this.#now();
    let row = this.#buckets.get(key);
    if (!row || row.until <= now) {
      if (this.#buckets.size >= 30000) throw new ApiError(503, 'Busy. Try again later.');
      row = { until: now + seconds * 1000, used: 0 };
      this.#buckets.set(key, row);
    }
    if (++row.used > limit) {
      const error = new ApiError(429, 'Too many requests. Try again later.');
      error.retryAfter = Math.ceil((row.until - now) / 1000);
      throw error;
    }
  }
}

// Approximate active readers from visible browser tabs. Each page creates
// a random identifier in memory. No IP, user agent, cookie value, persistent
// visitor ID or page history enters this counter, the database or a response.
class Presence {
  #tabs = new Map();
  #members = new Map();
  #sessions = new Map();
  #guests = 0;
  #buckets = new Map();
  #window = 75000;
  #step = 300000;

  #drop(id, username) {
    const key = this.#tabs.get(id).key;
    this.#tabs.delete(id);
    if (!username) { this.#guests--; return; }
    const tabs = this.#sessions.get(key) - 1;
    if (tabs) this.#sessions.set(key, tabs);
    else this.#sessions.delete(key);
    const remaining = this.#members.get(username) - 1;
    if (remaining) this.#members.set(username, remaining);
    else this.#members.delete(username);
  }
  forget({username, sid}) {
    const key = sessionKey(sid);
    if (!username && !this.#sessions.has(key)) return;
    for (const [id, tab] of this.#tabs) {
      if (username ? tab.username === username : tab.key === key) this.#drop(id, tab.username);
    }
  }
  prune(now) {
    // Refreshes move a tab to the end, so pruning is normally constant time.
    for (const [id, tab] of this.#tabs) {
      if (tab.until > now) break;
      this.#drop(id, tab.username);
    }
    const oldest = Math.floor(now / this.#step) - 11;
    for (const slot of this.#buckets.keys()) if (slot < oldest) this.#buckets.delete(slot);
  }
  touch(id, user, sid, now) {
    if (!id) return;
    this.prune(now);
    const previous = this.#tabs.get(id);
    if (previous) this.#drop(id, previous.username);
    if (this.#tabs.size >= 8192) return;
    const username = user?.username;
    const key = user ? sessionKey(sid) : null;
    this.#tabs.set(id, {username, key, until:now + this.#window});
    if (username) {
      this.#sessions.set(key, (this.#sessions.get(key) || 0) + 1);
      this.#members.set(username, (this.#members.get(username) || 0) + 1);
    }
    else this.#guests++;
    const slot = Math.floor(now / this.#step);
    const peak = this.#buckets.get(slot) ?? {guests:0, members:0};
    peak.guests = Math.max(peak.guests, this.#guests);
    peak.members = Math.max(peak.members, this.#members.size);
    this.#buckets.set(slot, peak);
  }
  roster(db, viewer, now) {
    this.prune(now);
    return {windowSeconds:this.#window / 1000, ...db.onlineMembers([...this.#sessions.keys()], viewer)};
  }
  snapshot(now) {
    this.prune(now);
    const current = Math.floor(now / this.#step);
    const peaks = Array.from({length:12}, (_, index) => {
      const slot = current - 11 + index;
      const peak = this.#buckets.get(slot);
      return {start:new Date(slot*this.#step).toISOString(), guests:peak?.guests ?? null, members:peak?.members ?? null};
    });
    return {guests:this.#guests, members:this.#members.size, windowSeconds:this.#window / 1000, peaks};
  }
}

async function bodyOf(req) {
  if (req.headers['content-encoding'] ||
      !/^application\/json(?:\s*;\s*charset=utf-8)?$/i.test(req.headers['content-type'] || '')) {
    throw new ApiError(415, 'Send UTF-8 JSON.');
  }
  if (+req.headers['content-length'] > maxBytes) throw new ApiError(413, 'Request too large.');
  const chunks = [];
  let size = 0;
  for await (const chunk of req.iterator({ destroyOnReturn: false })) {
    size += chunk.byteLength;
    if (size > maxBytes) throw new ApiError(413, 'Request too large.');
    chunks.push(chunk);
  }
  try {
    const body = JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(Buffer.concat(chunks)));
    if (body && typeof body === 'object' && !Array.isArray(body)) return body;
  } catch { /* Return one error for invalid encoding, JSON or shape. */ }
  throw new ApiError(400, 'Expected a JSON object.');
}

function fields(body, ...names) {
  if (Object.keys(body).length !== names.length || names.some(name => !Object.hasOwn(body, name))) {
    throw new ApiError(400, 'Unexpected request fields.');
  }
}

function sessionCookie(header, name) {
  const hits = (header || '').split(';').map(part => part.trim()).filter(part => part.startsWith(name + '='));
  const value = hits[0]?.slice(name.length + 1);
  return hits.length === 1 && /^[A-Za-z0-9_-]{43}$/.test(value) ? value : null;
}

function send(res, status, body) {
  res.writeHead(status, {
    'Content-Type': 'application/json; charset=utf-8',
    'Cache-Control': 'no-store',
    'X-Content-Type-Options': 'nosniff',
    'Cross-Origin-Resource-Policy': 'same-origin',
    'Referrer-Policy': 'no-referrer',
  });
  res.end(JSON.stringify(body));
}

// Production is only reachable on loopback through the Caddy snippet. The separate
// local preview always uses an in-memory database, a loopback origin and a different cookie.
export function talksServer({ database, preview = null, now = Date.now }) {
  const origin = preview ? devOrigin : browserOrigin;
  const host = new URL(origin).host;
  const db = new Store(preview ? ':memory:' : database, now);
  const budgets = new Budgets(now);
  const presence = new Presence();
  let hashing = 0;
  const cleanup = setInterval(() => {
    budgets.prune();
    presence.prune(now());
    db.prune();
  }, 60_000).unref();
  const cookie = preview ? 'qbq-dev-talks' : '__Host-qbq-talks';
  const setCookie = (res, sid = '', seconds = sessionSeconds) => res.setHeader('Set-Cookie',
    `${cookie}=${sid}; Path=/; HttpOnly; SameSite=Strict; Max-Age=${sid ? seconds : 0}${preview ? '' : '; Secure'}`);

  async function serve(req, res) {
    const h = req.headers;
    if (h.host !== host) throw new ApiError(403, 'Invalid host.');
    if (preview && !req.url.startsWith('/api/')) return preview(req, res);
    // Caddy replaces this header with the authenticated edge's visitor address.
    const client = preview ? req.socket.remoteAddress : h['x-real-ip'];
    if (!isIP(client)) throw new ApiError(403, 'Missing proxy address.');
    budgets.take('global', 6000);
    budgets.take('ip:' + client, 120);
    const [pathname, query] = req.url.split('?', 2);
    const args = new URLSearchParams(query);
    const route = `${req.method} ${pathname.slice(prefix.length)}`;
    const keys = route === 'GET /admin' ? ['search','offset','status'] : route === 'GET /messages' ? ['channel','before'] : [];
    if (req.url.indexOf('?')!==req.url.lastIndexOf('?') ||
        [...args.keys()].some(key=>!keys.includes(key) || args.getAll(key).length!==1)) {
      throw new ApiError(404,'Unknown endpoint.');
    }
    if (query && !['GET /admin','GET /messages'].includes(route)) throw new ApiError(400,'Unexpected parameters.');
    if (!req.url.startsWith(prefix + '/') || !routes.has(route)) {
      throw new ApiError(404, 'Unknown endpoint.');
    }
    const native = route === 'POST /pair' || h.authorization !== undefined;
    const auth = {};
    if (native) {
      // Only these methods accept a wallet capability. Cookies and browser fetches
      // must never fall through to these routes, including a cross-origin preflight.
      if (h.cookie !== undefined || h.origin !== undefined || h['sec-fetch-site'] !== undefined
          || !['POST /pair', 'POST /messages', 'POST /react', 'POST /logout'].includes(route)) {
        throw new ApiError(403, 'A wallet cannot use this endpoint.');
      }
      if (route !== 'POST /pair') {
        auth.wallet = /^Bearer ([A-Za-z0-9_-]{43})$/.exec(h.authorization || '')?.[1];
        if (!auth.wallet) throw new ApiError(401, 'Link your wallet again.');
      } else if (h.authorization !== undefined) {
        throw new ApiError(403, 'Send only the linking code.');
      }
    } else {
      if ((h.origin !== undefined && h.origin !== origin) ||
          (h['sec-fetch-site'] !== undefined && h['sec-fetch-site'] !== 'same-origin') ||
          (req.method === 'POST' && (h.origin !== origin || h['x-qbq-talks'] !== '1'))) {
        throw new ApiError(403, 'Use Talks on this site.');
      }
      auth.sid = sessionCookie(h.cookie, cookie);
    }

    const view = h['sec-fetch-site'] === 'same-origin' && /^[a-f0-9]{32}$/.test(h['x-qbq-talks-view'] || '')
      ? h['x-qbq-talks-view'] : null;
    const checkIn = (user, sid = auth.sid) => {
      presence.touch(view, user, sid, now());
    };
    if (route === 'GET /messages') {
      const raw = args.get('before');
      if (raw !== null && (!/^[1-9]\d{0,15}$/.test(raw) || !Number.isSafeInteger(Number(raw)))) {
        throw new ApiError(400, 'Invalid message cursor.');
      }
      return send(res, 200, db.room(args.get('channel') ?? 'general', raw === null ? null : Number(raw)));
    }
    if (route === 'GET /admin') {
      budgets.take('admin:' + client, 40);
      const raw = args.get('offset') ?? '0';
      if (!/^(?:0|[1-9][0-9]{0,9})$/.test(raw)) throw new ApiError(400,'Invalid member offset.');
      const admin = db.admin(auth, args.get('search') ?? '', Number(raw), args.get('status') ?? 'all');
      return send(res, 200, {...admin, presence:presence.snapshot(now())});
    }
    if (route === 'GET /session') {
      const user = db.user(auth);
      checkIn(user);
      const roster = view ? presence.roster(db, user, now()) : undefined;
      return send(res, 200, {user, roster});
    }
    const body = await bodyOf(req);
    if (route === 'POST /pair') {
      budgets.take('pair:' + client, 10);
      fields(body, 'code');
      return send(res, 200, db.pair(body.code));
    }
    if (route === 'POST /login' || route === 'POST /register') {
      const register = route === 'POST /register';
      if (!register && Object.hasOwn(body, 'founderCode')) fields(body, 'username', 'password', 'founderCode');
      else fields(body, 'username', 'password');
      const name = usernameOf(body.username);
      budgets.take('auth:' + client, 12);
      if (register) budgets.take('signup:' + client, 5, 3600);
      else budgets.take('login:' + name, 10);
      if (hashing >= 2) throw new ApiError(503, 'Busy. Try again in a moment.');
      hashing++;
      try {
        const { sid, user } = await db.authenticate(name, body.password, register, body.founderCode);
        db.logout(auth);
        presence.forget(auth);
        checkIn(user, sid);
        setCookie(res, sid, user.founder ? 3600 : sessionSeconds);
        return send(res, 200, { user });
      } finally { hashing--; }
    }
    if (route === 'POST /logout') {
      fields(body);
      db.logout(auth);
      if (!native) { presence.forget(auth); checkIn(null); setCookie(res); }
      return send(res, 200, { user: null });
    }
    const user = db.user(auth);
    if (!user) throw new ApiError(401, native ? 'Link your wallet again.' : 'Sign in to Talks first.');
    if (route === 'POST /code') {
      fields(body);
      budgets.take('codes:' + user.username, 5);
      return send(res, 200, db.issueCode(auth.sid));
    }
    if (route === 'POST /moderate') {
      fields(body, 'action', Object.hasOwn(body, 'username') ? 'username' : 'id');
      budgets.take('mod:' + client, 30);
      db.moderate(auth, body);
      if (['ban','signout'].includes(body.action)) presence.forget({username:usernameOf(body.username)});
      return send(res, 200, {ok:true});
    }
    if (route === 'POST /react') {
      fields(body,'id','emoji');
      budgets.take('reaction:' + user.username, 30);
      budgets.take('reaction-burst:' + user.username, 6, 5);
      db.react(user.username,body.id,body.emoji);
      return send(res, 200, {ok:true});
    }
    fields(body, 'text', ...['channel','replyTo'].filter(key=>Object.hasOwn(body,key)));
    budgets.take('posting:' + client, 40);
    budgets.take('chat:' + user.username, 15);
    budgets.take('burst:' + user.username, 3, 5);
    return send(res, 201, { message: db.post(user.username, body.text,body.channel,body.replyTo) });
  }

  const server = createServer({
    requestTimeout: 15_000, headersTimeout: 10_000, keepAliveTimeout: 5000, maxHeaderSize: 8192,
  }, (req, res) => {
    serve(req, res).catch(err => {
      if (!req.complete) res.setHeader('Connection', 'close');
      if (err instanceof ApiError) {
        if (err.retryAfter) res.setHeader('Retry-After', String(err.retryAfter));
        send(res, err.status, { error: err.message });
      } else {
        // No request bodies, addresses, passwords, cookies or bearer tokens in logs.
        console.error('Talks request failed.');
        send(res, 500, { error: 'Service unavailable.' });
      }
    });
  });
  server.maxConnections = 256;
  server.once('close', () => { clearInterval(cleanup); db.close(); });
  return server;
}
