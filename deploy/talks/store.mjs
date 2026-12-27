// The public chat has no connection to either wallet, the node, or Q-ID.
import { createHash, randomBytes, scrypt, timingSafeEqual } from 'node:crypto';
import { DatabaseSync } from 'node:sqlite';
import { promisify } from 'node:util';

export const founder = 'zarazi';
export const sessionSeconds = 8 * 60 * 60;
export const codeSeconds = 180;
// Desktop 1.1.1 still sends one of these values. They are compatibility
// aliases only. They never partition the public feed, replies or rate limits.
const legacyAliases = new Set(['general', 'exchange', 'developers', 'mining', 'help', 'announcements']);
const lifetime = 30 * 86400000;
const pageSize = 50;
const reactions = new Set(['👍','❤️','🔥','🎉','👀']);
function checkAlias(ch) {
  if (!legacyAliases.has(ch)) throw new ApiError(400, 'Invalid conversation.');
}
function idOf(id) {
  if (!Number.isSafeInteger(id) || id < 1) throw new ApiError(400, 'Invalid message.');
  return id;
}
const alphabet = 'ABCDEFGHJKLMNPQRSTUVWXYZ23456789';
const hash = (value) => createHash('sha256').update(value).digest('hex');
// Internal lookup key only. Presence must never retain a usable cookie.
export const sessionKey = sid => sid ? hash(sid) : null;
const token = () => randomBytes(32).toString('base64url');
const passwordHash = promisify(scrypt);
const options = { N: 2 ** 17, r: 8, p: 1, maxmem: 160 * 1024 ** 2 };

export class ApiError extends Error {
  constructor(status, message) {
    super(message);
    this.status = status;
  }
}

export function usernameOf(value) {
  if (typeof value !== 'string' || !/^[A-Za-z0-9_]{3,24}$/.test(value)) {
    throw new ApiError(400, 'Use 3–24 letters A–Z, numbers or underscores.');
  }
  return value.toLowerCase();
}

function reserved(name) {
  const normalized = name.replaceAll('_', '').replaceAll('0', 'o').replace(/[1l]/g, 'i')
    .replaceAll('4', 'a').replaceAll('5', 's').replaceAll('2', 'z');
  return /zaraz|sokani|qubiqoin|founder|moderator|admin|support|official|creator/.test(normalized)
    || ['system', 'qbq', 'root', 'security'].includes(normalized);
}

function checkPassword(value) {
  if (typeof value !== 'string' || !value.isWellFormed() || [...value].length < 15
      || [...value].length > 128 || !value.trim() || /[\u0000-\u001f\u007f]/u.test(value)) {
    throw new ApiError(400, 'Use a password of 15–128 characters.');
  }
  return value.normalize('NFC');
}

export async function credential(value) {
  const password = checkPassword(value);
  if (/^(?:password|letmein|qwerty|1234567890|qubiqoin|qbq|abcdef)+[0-9!]*$/i.test(password)
      || /^(.{1,8})\1+$/su.test(password)) {
    throw new ApiError(400, 'Choose a less predictable password.');
  }
  const salt = randomBytes(16);
  return { salt, verifier: await passwordHash(password, salt, 32, options) };
}

// Keep unverified accounts wire-compatible with older clients. A verified
// badge conveys no authority and is read from the current account on each page.
function publicUser(name, verified = 0) {
  return { username: name, founder: name === founder, ...(verified === 1 ? { verified:true } : {}) };
}

function publicMessage(row) {
  return { id: row.id, ...publicUser(row.username,row.verified), text: row.text, createdAt: new Date(row.created).toISOString(),
    replyTo: row.reply_to, reactions: {}, pinned: Boolean(row.pinned) };
}

// Ignore invisible padding, compatibility forms, and punctuation inserted
// into longer repeated posts. Keep short symbol-heavy messages distinct.
function compact(value) {
  return value.normalize('NFKC').replace(/[\p{Cf}\p{Default_Ignorable_Code_Point}]/gu, '');
}
function fingerprint(value) {
  const raw = compact(value).toLowerCase().replace(/\s/gu, '');
  const words = raw.replace(/\p{P}/gu, '');
  return hash([...words].length >= 8 ? words : raw);
}

function messageOf(value) {
  if (typeof value !== 'string' || !value.isWellFormed()) throw new ApiError(400, 'Invalid text.');
  const text = value.trim().normalize('NFC');
  if (!text || [...text].length > 1000
      || /[\u0000-\u0008\u000b-\u001f\u007f-\u009f\u202a-\u202e\u2066-\u2069]/u.test(text)) {
    throw new ApiError(400, 'Write 1–1,000 characters without control codes.');
  }
  const checked = compact(text).replace(/[。｡]/gu,'.');
  if (!checked.trim() || /(\S)\1{14}|@(?:everyone|here)\b/iu.test(checked)
      || checked.split('\n').length > 10 || (checked.match(/@\w+/g)||[]).length > 4) {
    throw new ApiError(400, 'Reduce repeated characters, mentions or line breaks.');
  }
  if (/\bQBQ-\d+-[a-f0-9]{32}\b|\b(?:[a-z]+-\d{2}\s+){3}[a-z]+-\d{2}\b|\bFDR-[a-f0-9]{32}\b/i.test(checked)) {
    throw new ApiError(400, 'Keep passwords, recovery words and codes private.');
  }
  if (/(?:https?:|www\.|mailto:|javascript:|bitcoin:|qubiqoin:|\b[A-Za-z0-9_-]+\.[a-z]{2,24}\b)/i.test(checked)) {
    throw new ApiError(400, 'Public chat does not accept links.');
  }
  // Catch an accidentally pasted pairing code in its displayed format.
  if (/\b[A-HJ-NP-Z2-9]{4}-[A-HJ-NP-Z2-9]{4}-[A-HJ-NP-Z2-9]{4}\b/i.test(checked)) {
    throw new ApiError(400, 'Keep wallet linking codes private.');
  }
  return text;
}

export class Store {
  #db;
  #now;
  #dummy = { salt: randomBytes(16), verifier: randomBytes(32) };

  constructor(path, now = Date.now) {
    this.#now = now;
    this.#db = new DatabaseSync(path);
    this.#db.exec(`
      PRAGMA trusted_schema=OFF;
      PRAGMA busy_timeout=2000;
      PRAGMA foreign_keys=ON;
      PRAGMA secure_delete=ON;
      PRAGMA journal_mode=WAL;
      CREATE TABLE IF NOT EXISTS users (
        username TEXT PRIMARY KEY, salt BLOB, verifier BLOB,
        disabled INTEGER NOT NULL DEFAULT 0 CHECK(disabled IN (0, 1)),
        CHECK((salt IS NULL AND verifier IS NULL AND username='zarazi')
           OR (salt IS NOT NULL AND length(salt)=16 AND verifier IS NOT NULL AND length(verifier)=32))
      ) STRICT;
      INSERT OR IGNORE INTO users(username) VALUES ('zarazi');
      CREATE TABLE IF NOT EXISTS sessions (
        sid TEXT PRIMARY KEY, username TEXT NOT NULL REFERENCES users,
        expires INTEGER NOT NULL, code TEXT UNIQUE, code_expires INTEGER, wallet TEXT UNIQUE
      ) STRICT;
      CREATE INDEX IF NOT EXISTS session_expiry ON sessions(expires);
      CREATE TABLE IF NOT EXISTS messages (
        id INTEGER PRIMARY KEY AUTOINCREMENT, username TEXT NOT NULL REFERENCES users,
        created INTEGER NOT NULL, text TEXT NOT NULL
      ) STRICT;
      CREATE INDEX IF NOT EXISTS message_date ON messages(created);
      CREATE TABLE IF NOT EXISTS founder_codes (
        slot INTEGER PRIMARY KEY CHECK(slot=1), digest TEXT NOT NULL, expires INTEGER NOT NULL
      ) STRICT;
      CREATE TABLE IF NOT EXISTS audit (
        id INTEGER PRIMARY KEY, action TEXT NOT NULL, target TEXT NOT NULL, created INTEGER NOT NULL
      ) STRICT;
      CREATE TABLE IF NOT EXISTS reactions (
        message INTEGER NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
        username TEXT NOT NULL REFERENCES users, emoji TEXT NOT NULL, PRIMARY KEY(message,username,emoji)
      ) STRICT;
    `);
    this.#transaction(() => {
      const add = (table, name, spec) => {
        if (this.#db.prepare('PRAGMA table_info('+table+')').all().some(r=>r.name===name)) return false;
        this.#db.exec('ALTER TABLE '+table+' ADD COLUMN '+name+' '+spec);
        return true;
      };
      add('users','verified','INTEGER NOT NULL DEFAULT 0 CHECK(verified IN (0,1))');
      add('users','joined_at','INTEGER');
      this.#db.exec(`CREATE TABLE IF NOT EXISTS badge_state (
        slot INTEGER PRIMARY KEY CHECK(slot=1), revision TEXT NOT NULL
      ) STRICT;
      INSERT OR IGNORE INTO badge_state VALUES(1,hex(randomblob(8)));
      CREATE TRIGGER IF NOT EXISTS badge_changed AFTER UPDATE OF verified ON users
        WHEN old.verified <> new.verified BEGIN
        UPDATE badge_state SET revision=hex(randomblob(8)) WHERE slot=1;
      END;`);
      add('users','muted_until','INTEGER NOT NULL DEFAULT 0');
      add('messages','channel',"TEXT NOT NULL DEFAULT 'general'");
      add('messages','reply_to','INTEGER REFERENCES messages(id) ON DELETE SET NULL');
      add('messages','pinned','INTEGER NOT NULL DEFAULT 0');
      add('messages','fingerprint','TEXT');
      if (add('sessions','elevated','INTEGER NOT NULL DEFAULT 0')) {
        this.#db.prepare('DELETE FROM sessions WHERE username=?').run(founder);
      }
      this.#db.exec('CREATE INDEX IF NOT EXISTS msg_pinned ON messages(id) WHERE pinned=1; CREATE INDEX IF NOT EXISTS msg_author ON messages(username,created); CREATE INDEX IF NOT EXISTS msg_thread ON messages(reply_to)');
    });
    this.prune();
    // Keep the original channel metadata for compatibility and preserve all
    // posts, reply links and reactions. Resolve multiple surviving pins once
    // using the founder's most recent pin action, or newest ID for old data.
    this.#transaction(() => {
      const latest = this.#db.prepare(
        "SELECT m.id FROM messages m WHERE pinned=1 ORDER BY " +
        "(SELECT max(a.id) FROM audit a WHERE a.action='pin' AND a.target=CAST(m.id AS TEXT)) DESC, m.id DESC LIMIT 1"
      ).get();
      if (latest) this.#db.prepare('UPDATE messages SET pinned=0 WHERE pinned=1 AND id<>?').run(latest.id);
    });
  }

  #transaction(fn) {
    this.#db.exec('BEGIN IMMEDIATE');
    try {
      const result = fn();
      this.#db.exec('COMMIT');
      return result;
    } catch (error) {
      this.#db.exec('ROLLBACK');
      throw error;
    }
  }

  close() { this.#db.close(); }

  prune() {
    const now = this.#now();
    this.#db.prepare('DELETE FROM founder_codes WHERE expires<=?').run(now);
    this.#db.prepare('DELETE FROM audit WHERE created<=?').run(now - 90 * 86400000);
    this.#db.prepare('DELETE FROM sessions WHERE expires<=?').run(now);
    this.#db.prepare('UPDATE sessions SET code=NULL,code_expires=NULL WHERE code_expires<=?').run(now);
    this.#db.prepare('DELETE FROM messages WHERE created<=?').run(now - lifetime);
    this.#db.exec('DELETE FROM messages WHERE id <= (SELECT max(id)-50000 FROM messages)');
  }

  // Founder factors are provisioned by the host operator, never through HTTP.
  founderCode() {
    const code = 'FDR-' + randomBytes(16).toString('hex');
    this.#db.prepare('INSERT OR REPLACE INTO founder_codes VALUES(1,?,?)').run(hash(code), this.#now()+120000);
    return code;
  }

  rotateFounder({ salt, verifier }) {
    this.#transaction(() => {
      if (!this.#db.prepare('UPDATE users SET salt=?,verifier=? WHERE username=? AND disabled=0')
        .run(salt, verifier, founder).changes) throw new Error('Founder disabled.');
      this.#db.prepare('DELETE FROM sessions WHERE username=?').run(founder);
      this.#db.exec('DELETE FROM founder_codes');
    });
  }

  activateFounder({ salt, verifier }) {
    const result = this.#db.prepare('UPDATE users SET salt=?,verifier=? WHERE username=? AND verifier IS NULL')
      .run(salt, verifier, founder);
    if (result.changes !== 1) throw new Error('The founder account has already been activated.');
  }

  disable(name) {
    this.#db.exec('BEGIN IMMEDIATE');
    try {
      if (!this.#db.prepare('UPDATE users SET disabled=1,verified=0 WHERE username=?').run(name).changes) {
        throw new Error('Unknown account.');
      }
      this.#db.prepare('DELETE FROM sessions WHERE username=?').run(name);
      this.#db.exec('COMMIT');
    } catch (error) {
      this.#db.exec('ROLLBACK');
      throw error;
    }
  }

  removeMessage(id) {
    if (!this.#db.prepare('DELETE FROM messages WHERE id=?').run(id).changes) {
      throw new Error('Unknown message.');
    }
  }

  async authenticate(name, value, register, founderCode = '') {
    let verifier;
    if (register) {
      if (reserved(name)) throw new ApiError(409, 'This username is unavailable.');
      const fresh = await credential(value);
      const inserted = this.#db.prepare('INSERT OR IGNORE INTO users(username,salt,verifier,joined_at) VALUES(?,?,?,?)')
        .run(name, fresh.salt, fresh.verifier, this.#now());
      if (!inserted.changes) throw new ApiError(409, 'This username is unavailable.');
      verifier = fresh.verifier;
    } else {
      const pass = checkPassword(value);
      const row = this.#db.prepare('SELECT salt,verifier FROM users WHERE username=? AND disabled=0 AND verifier IS NOT NULL')
        .get(name);
      const actual = row ?? this.#dummy;
      verifier = await passwordHash(pass, actual.salt, 32, options);
      if (!timingSafeEqual(actual.verifier, verifier) || !row) {
        throw new ApiError(401, 'Incorrect username or password.');
      }
    }
    const sid = token();
    // Recheck the account after the async hash. No plaintext tokens in SQLite.
    this.#transaction(() => {
      if (name === founder && (typeof founderCode !== 'string' ||
          !this.#db.prepare('DELETE FROM founder_codes WHERE digest=? AND expires>?')
            .run(hash(founderCode.trim()),this.#now()).changes)) {
        throw new ApiError(401, 'Enter a fresh founder code from the server.');
      }
      const created = this.#db.prepare(`INSERT INTO sessions(sid,username,expires,elevated)
        SELECT ?,username,?,? FROM users WHERE username=? AND verifier=? AND disabled=0`)
        .run(hash(sid), this.#now() + (name===founder ? 3600 : sessionSeconds)*1000, Number(name===founder), name, verifier);
      if (!created.changes) throw new ApiError(401, 'Incorrect username or password.');
    });
    return { sid, user: this.user({sid}) };
  }

  user({ sid, wallet }) {
    if (!sid && !wallet) return null;
    const row = this.#db.prepare(`SELECT username,verified FROM sessions JOIN users USING(username)
      WHERE disabled=0 AND ${wallet ? 'wallet' : 'sid'}=? AND expires>?`).get(hash(wallet || sid), this.#now());
    return row ? publicUser(row.username,row.verified) : null;
  }

  // Match recent browser check-ins to sessions that are still valid, including
  // after expiry, operator revocation or a badge change in another process.
  // Bound the response independently of the number of tabs in memory.
  onlineMembers(keys, viewer) {
    if (!keys.length) return viewer ? {total:0, members:[]} : {total:0};
    const rows = this.#db.prepare(`SELECT username,verified,count(*) OVER () AS total
      FROM sessions JOIN users USING(username)
      WHERE sid IN (SELECT value FROM json_each(?)) AND disabled=0 AND expires>?
      GROUP BY username ORDER BY username=? DESC,username=? DESC,username LIMIT ?`)
      .all(JSON.stringify(keys), this.#now(), viewer?.username ?? '', founder, viewer ? 100 : 1);
    const total = rows[0]?.total ?? 0;
    return viewer ? {total, members:rows.map(row => publicUser(row.username,row.verified))} : {total};
  }

  logout({ sid, wallet }) {
    if (wallet) this.#db.prepare('UPDATE sessions SET wallet=NULL WHERE wallet=?').run(hash(wallet));
    if (sid) this.#db.prepare('DELETE FROM sessions WHERE sid=?').run(hash(sid));
  }

  issueCode(sid) {
    const bytes = randomBytes(12);
    const raw = Array.from(bytes, (byte) => alphabet[byte & 31]).join('');
    const now = this.#now();
    const result = this.#db.prepare('UPDATE sessions SET code=?,code_expires=? WHERE sid=? AND expires>?')
      .run(hash(raw), now + codeSeconds * 1000, hash(sid), now + codeSeconds * 1000);
    if (!result.changes) throw new ApiError(401, 'Sign in again before linking your wallet.');
    return { code: raw.match(/.{4}/g).join('-'), expiresIn: codeSeconds };
  }

  pair(code) {
    const raw = typeof code === 'string' ? code.replace(/[ -]/g, '').toUpperCase() : '';
    const wallet = token();
    const now = this.#now();
    // One atomic statement consumes the code and supersedes any earlier linked wallet.
    const row = this.#db.prepare(`UPDATE sessions SET code=NULL,code_expires=NULL,wallet=?
      WHERE code=? AND code_expires>? AND expires>? RETURNING username,expires`)
      .get(hash(wallet), hash(raw), now, now);
    if (!row) throw new ApiError(401, 'Invalid or expired linking code.');
    return { token: wallet, user: this.user({wallet}), expiresAt: new Date(row.expires).toISOString() };
  }

  #speaker(username) {
    const row = this.#db.prepare('SELECT muted_until,verified FROM users WHERE username=? AND disabled=0').get(username);
    if (!row || row.muted_until > this.#now()) throw new ApiError(403, 'This account cannot post right now.');
    return row;
  }

  post(username, value, channel = 'general', replyTo = null) {
    checkAlias(channel);
    if (channel==='announcements' && username!==founder) throw new ApiError(403,'Only the founder can post announcements.');
    return this.#transaction(() => {
      const speaker=this.#speaker(username);
      const text = messageOf(value);
      const now = this.#now();
      if (replyTo !== null && !this.#db.prepare('SELECT id FROM messages WHERE id=? AND created>?')
        .get(idOf(replyTo),now-lifetime)) throw new ApiError(400,'Reply to an available message.');
      const fp = fingerprint(text);
      // The rolling checks also cover different sessions, IPs and restarts.
      const recent = this.#db.prepare('SELECT fingerprint,created FROM messages WHERE username=? AND created>?')
        .all(username,now-60000);
      if (recent.some(m => m.fingerprint === fp)) throw new ApiError(429,'Wait a minute before repeating a message.');
      if (username!==founder && (recent.length >= 15 || recent.filter(m => m.created > now-5000).length >= 3)) {
        throw new ApiError(429,'Slow down and try again in a moment.');
      }
      const row = this.#db.prepare('INSERT INTO messages(username,text,created,reply_to,fingerprint) VALUES(?,?,?,?,?) RETURNING *')
        .get(username, text, now, replyTo, fp);
      return publicMessage({...row,verified:speaker.verified});
    });
  }

  react(username,id,emoji) {
    this.#transaction(() => {
      this.#speaker(username);
      if (!reactions.has(emoji)) throw new ApiError(400,'Unsupported reaction.');
      if (!this.#db.prepare('SELECT id FROM messages WHERE id=? AND created>?').get(idOf(id),this.#now()-lifetime)) {
        throw new ApiError(404,'Message unavailable.');
      }
      if(!this.#db.prepare('DELETE FROM reactions WHERE message=? AND username=? AND emoji=?').run(id,username,emoji).changes) {
        this.#db.prepare('INSERT INTO reactions VALUES(?,?,?)').run(id,username,emoji);
      }
    });
  }

  recent(channel='general') {
    return this.room(channel).messages;
  }

  room(channel='general', before=null) {
    checkAlias(channel);
    const now = this.#now();
    const through = before === null ? Number.MAX_SAFE_INTEGER : idOf(before) - 1;
    // The feed cursor is based only on the chronological page. An older pin
    // must never skip intervening messages or shrink the newest page.
    const messages = this.#db.prepare('SELECT messages.*,users.verified FROM messages JOIN users USING(username) WHERE id<=? AND created>? ORDER BY id DESC LIMIT ?')
      .all(through, now-lifetime, pageSize+1).map(publicMessage);
    const more = messages.length > pageSize;
    if (more) messages.pop();
    messages.reverse();
    const nextBefore = more ? messages[0].id : null;
    const map = new Map(messages.map(m=>[m.id,m]));
    const pin = this.#db.prepare('SELECT messages.*,users.verified FROM messages JOIN users USING(username) WHERE pinned=1 AND created>? LIMIT 1').get(now-lifetime);
    const pinned = pin ? map.get(pin.id) ?? publicMessage(pin) : null;
    if (pinned && !map.has(pinned.id)) {
      map.set(pinned.id, pinned);
      if (before===null) messages.unshift(pinned);
    }
    if (map.size) {
      const list = Array(map.size).fill('?').join(',');
      for(const r of this.#db.prepare('SELECT message,emoji,count(*) AS n FROM reactions WHERE message IN ('+list+') GROUP BY message,emoji').all(...map.keys())) {
        if(reactions.has(r.emoji)) map.get(r.message).reactions[r.emoji]=r.n;
      }
    }
    const members=[...new Map(messages.map(m=>[m.username,publicUser(m.username,Number(m.verified))])).values()];
    const revision=messages.length ? this.#db.prepare('SELECT revision AS badgeRevision FROM badge_state WHERE slot=1').get() : {};
    const online=this.#db.prepare('SELECT count(distinct username) AS n FROM messages WHERE created>?')
      .get(now-300000).n;
    return {messages,members,online,nextBefore,pinned,...revision};
  }

  #founder(auth) {
    if (auth.wallet || !auth.sid || !this.#db.prepare('SELECT 1 FROM sessions JOIN users USING(username) WHERE username=? AND sid=? AND elevated=1 AND expires>? AND disabled=0')
      .get(founder,hash(auth.sid),this.#now())) throw new ApiError(403,'Founder sign-in required.');
  }

  admin(auth, search='', offset=0, status='all') {
    this.#founder(auth);
    const filters = {
      all:'1', verified:'verified=1', muted:'disabled=0 AND muted_until>$now',
      banned:'disabled=1', eligible:'disabled=0 AND verified=0 AND username<>$founder',
    };
    if (typeof search!=='string' || !/^[a-z0-9_]{0,24}$/i.test(search) ||
        !Number.isSafeInteger(offset) || offset<0 || !Object.hasOwn(filters,status)) {
      throw new ApiError(400,'Invalid member search.');
    }
    const now = this.#now();
    const args = {$search:search.toLowerCase()};
    if(status==='muted') args.$now=now;
    if(status==='eligible') args.$founder=founder;
    // Only the fixed predicates above become SQL. All user values are bound.
    const where = ' WHERE instr(username,$search)>0 AND ' + filters[status];
    const users = this.#db.prepare(`SELECT username,disabled,verified,muted_until,joined_at,
        (SELECT count(*) FROM messages WHERE username=users.username AND created>$since) AS posts,
        (SELECT max(created) FROM messages WHERE username=users.username AND created>$since) AS last_post
      FROM users`+where+' ORDER BY username LIMIT 50 OFFSET $offset')
      .all({...args,$offset:offset,$since:now-lifetime}).map(row=>({
        ...publicUser(row.username,row.verified),banned:Boolean(row.disabled),posts:row.posts,
        joinedAt:row.joined_at===null?null:new Date(row.joined_at).toISOString(),
        lastPost:row.last_post===null?null:new Date(row.last_post).toISOString(),
        mutedUntil:row.muted_until>now ? new Date(row.muted_until).toISOString():null,
      }));
    const total=this.#db.prepare('SELECT count(*) AS n FROM users'+where).get(args).n;
    const stats={
      ...this.#db.prepare(`SELECT count(*) AS members,
          count(*) FILTER (WHERE disabled=1) AS banned,
          count(*) FILTER (WHERE disabled=0 AND muted_until>?) AS muted,
          count(*) FILTER (WHERE verified=1) AS verified,
          count(*) FILTER (WHERE joined_at>?) AS joined24h FROM users`).get(now,now-86400000),
      ...this.#db.prepare(`SELECT count(*) AS messages24h,count(DISTINCT username) AS authors24h
          FROM messages WHERE created>?`).get(now-86400000)
    };
    const audit=this.#db.prepare('SELECT * FROM audit ORDER BY id DESC LIMIT 30').all()
      .map(row=>({action:row.action,target:row.target,createdAt:new Date(row.created).toISOString()}));
    return {users,total,audit,stats};
  }

  moderate(auth, {action,id,username}) {
    this.#transaction(()=>{
      this.#founder(auth);
      let target;
      if (['ban','unban','mute','unmute','verify','unverify','signout'].includes(action)) {
        target=usernameOf(username);
        if (target===founder) throw new ApiError(403,'Cannot moderate the founder.');
        const member=this.#db.prepare('SELECT disabled,verified FROM users WHERE username=?').get(target);
        if (!member) throw new ApiError(404,'Member unavailable.');
        if (action==='verify' || action==='unverify') {
          const desired=Number(action==='verify');
          if (desired && member.disabled) throw new ApiError(409,'Unban the member before granting a badge.');
          if (member.verified===desired) throw new ApiError(409,'Badge already changed. Refresh the member list.');
          this.#db.prepare('UPDATE users SET verified=? WHERE username=?').run(desired,target);
        } else if (action==='ban') {
          this.#db.prepare('UPDATE users SET disabled=1,verified=0,muted_until=0 WHERE username=?').run(target);
        } else if (action==='unban') {
          this.#db.prepare('UPDATE users SET disabled=0 WHERE username=?').run(target);
        } else if (action!=='signout') {
          if (member.disabled) throw new ApiError(409,'Unban this member first.');
          this.#db.prepare('UPDATE users SET muted_until=? WHERE username=?').run(action==='mute'?this.#now()+3600000:0,target);
        }
        if(action==='ban' || action==='signout') this.#db.prepare('DELETE FROM sessions WHERE username=?').run(target);
      } else if (['remove','pin','unpin'].includes(action)) {
        target=String(idOf(id));
        const row=this.#db.prepare('SELECT id FROM messages WHERE id=? AND created>?').get(id,this.#now()-lifetime);
        if(!row) throw new ApiError(404,'Message unavailable.');
        if(action==='remove') this.removeMessage(id);
        else {
          if(action==='pin') this.#db.exec('UPDATE messages SET pinned=0 WHERE pinned=1');
          this.#db.prepare('UPDATE messages SET pinned=? WHERE id=?').run(Number(action==='pin'),id);
        }
      } else throw new ApiError(400,'Unknown moderation action.');
      this.#db.prepare('INSERT INTO audit(action,target,created) VALUES(?,?,?)').run(action,target,this.#now());
    });
  }
}
