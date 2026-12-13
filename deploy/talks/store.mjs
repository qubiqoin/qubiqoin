// The public chat has no connection to either wallet, the node, or Q-ID.
import { createHash, randomBytes, scrypt, timingSafeEqual } from 'node:crypto';
import { DatabaseSync } from 'node:sqlite';
import { promisify } from 'node:util';

export const founder = 'zarazi';
export const sessionSeconds = 8 * 60 * 60;
export const codeSeconds = 180;
const alphabet = 'ABCDEFGHJKLMNPQRSTUVWXYZ23456789';
const hash = (value) => createHash('sha256').update(value).digest('hex');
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

function publicUser(name) {
  return { username: name, founder: name === founder };
}

function publicMessage(row) {
  return { id: row.id, ...publicUser(row.username), text: row.text, createdAt: new Date(row.created).toISOString() };
}

function messageOf(value) {
  if (typeof value !== 'string' || !value.isWellFormed()) throw new ApiError(400, 'Invalid text.');
  const text = value.trim().normalize('NFC');
  if (!text || [...text].length > 1000
      || /[\u0000-\u0008\u000b-\u001f\u007f-\u009f\u202a-\u202e\u2066-\u2069]/u.test(text)) {
    throw new ApiError(400, 'Write 1–1,000 characters without control codes.');
  }
  if (/(?:https?:|www\.|mailto:|javascript:|bitcoin:|qubiqoin:|\b[A-Za-z0-9_-]+\.[a-z]{2,24}\b)/i.test(text)) {
    throw new ApiError(400, 'Public chat does not accept links.');
  }
  // Catch an accidentally pasted pairing code in its displayed format.
  if (/\b[A-HJ-NP-Z2-9]{4}-[A-HJ-NP-Z2-9]{4}-[A-HJ-NP-Z2-9]{4}\b/i.test(text)) {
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
    `);
    this.prune();
  }

  close() { this.#db.close(); }

  prune() {
    const now = this.#now();
    this.#db.prepare('DELETE FROM sessions WHERE expires<=?').run(now);
    this.#db.prepare('UPDATE sessions SET code=NULL,code_expires=NULL WHERE code_expires<=?').run(now);
    this.#db.prepare('DELETE FROM messages WHERE created<=?').run(now - 30 * 86400000);
    this.#db.exec('DELETE FROM messages WHERE id <= (SELECT max(id)-50000 FROM messages)');
  }

  // Administrative operations are only reachable by the local command-line tool.
  activateFounder({ salt, verifier }) {
    const result = this.#db.prepare('UPDATE users SET salt=?,verifier=? WHERE username=? AND verifier IS NULL')
      .run(salt, verifier, founder);
    if (result.changes !== 1) throw new Error('The founder account has already been activated.');
  }

  disable(name) {
    this.#db.exec('BEGIN IMMEDIATE');
    try {
      if (!this.#db.prepare('UPDATE users SET disabled=1 WHERE username=?').run(name).changes) {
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

  async authenticate(name, value, register) {
    let verifier;
    if (register) {
      if (reserved(name)) throw new ApiError(409, 'This username is unavailable.');
      const fresh = await credential(value);
      const inserted = this.#db.prepare('INSERT OR IGNORE INTO users(username,salt,verifier) VALUES(?,?,?)')
        .run(name, fresh.salt, fresh.verifier);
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
    const created = this.#db.prepare(`INSERT INTO sessions(sid,username,expires)
      SELECT ?,username,? FROM users WHERE username=? AND verifier=? AND disabled=0`)
      .run(hash(sid), this.#now() + sessionSeconds * 1000, name, verifier);
    if (!created.changes) throw new ApiError(401, 'Incorrect username or password.');
    return { sid, user: publicUser(name) };
  }

  user({ sid, wallet }) {
    if (!sid && !wallet) return null;
    const row = this.#db.prepare(`SELECT username FROM sessions
      WHERE ${wallet ? 'wallet' : 'sid'}=? AND expires>?`).get(hash(wallet || sid), this.#now());
    return row ? publicUser(row.username) : null;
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
    return { token: wallet, user: publicUser(row.username), expiresAt: new Date(row.expires).toISOString() };
  }

  post(username, value) {
    const text = messageOf(value);
    const row = this.#db.prepare('INSERT INTO messages(username,text,created) VALUES(?,?,?) RETURNING *')
      .get(username, text, this.#now());
    return publicMessage(row);
  }

  recent() {
    return this.#db.prepare('SELECT * FROM messages WHERE created>? ORDER BY id DESC LIMIT 50')
      .all(this.#now() - 30 * 86400000).reverse().map(publicMessage);
  }
}
