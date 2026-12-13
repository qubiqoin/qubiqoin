# QUBIQOIN Talks

[Talks](https://qubiqoin.com/talks/) is one full-screen public chat shared
by the website and the desktop wallet. Anyone can read recent and earlier
messages. A separate Talks account allows posting, replying and reacting.
One server stores the conversation in SQLite. It has no access to the
wallet's signing keys, blockchain database, miner or Q-ID. Readers can
copy messages. Operators can remove posts or disable accounts.

Version 1.1.2 shows retained messages from older versions together in the
same conversation. Existing accounts, replies and reactions are preserved.
Operators should back up the SQLite database before upgrading and confirm
that the oldest available posts, replies and the active pin are visible.

## Preview and tests

Use Node.js 22.18+ or 24 LTS with built-in `node:sqlite`. No npm packages.
From the repository root, build the site as usual and run

```sh
node --test deploy/talks/api.test.mjs
node deploy/talks/dev.mjs website/dist/com
```

Open `http://127.0.0.1:40921/talks/`. Preview accounts, messages and
sessions disappear when the process stops. Use test credentials only.
The preview has its own non-secure HTTP cookie and never opens the production
database. The automated tests use production cookie and host checks.

## Production

The service expects the TLS, Cloudflare authenticated origin pulls and
firewall configuration in [the Caddyfile](../caddy/Caddyfile). Only that
proxy should reach port 40921 on loopback. Caddy passes the Cloudflare
visitor address as `X-Real-IP`. Ensure Cloudflare preserves it, bypasses
the cache for `/api/talks/*` and never logs request bodies, cookies or
authorization headers. Keep the service on one host and one process.
Rate limits are in memory. Monitor resource usage and configure edge
throttling for abusive traffic.

The installer pins the official Node v24.24.0 Linux x64 binary and license.
On a trusted Linux workstation, follow the
[Node release verification instructions](https://github.com/nodejs/node#verifying-binaries).
In an empty staging directory, verify the signed digest list before extracting.

```sh
set -euo pipefail
version=v24.24.0
archive="node-$version-linux-x64.tar.xz"
url="https://nodejs.org/dist/$version"
curl -fsSLo nodejs-keyring.kbx https://raw.githubusercontent.com/nodejs/release-keys/HEAD/gpg/pubring.kbx
curl -fsSLo SHASUMS256.txt.asc "$url/SHASUMS256.txt.asc"
gpgv --keyring="$PWD/nodejs-keyring.kbx" --output SHASUMS256.txt < SHASUMS256.txt.asc
curl -fsSLo "$archive" "$url/$archive"
grep -F "  $archive" SHASUMS256.txt | sha256sum -c -
tar xf "$archive" --strip-components=2 "node-$version-linux-x64/bin/node"
tar xf "$archive" --strip-components=1 "node-$version-linux-x64/LICENSE"
./node --version
```

Copy `node`, `LICENSE` and the repository's `deploy/talks/` directory to a
root-owned staging directory outside the web root on the Ubuntu 24.04
x86_64 origin. From that directory, as root, run

```sh
bash talks/install.sh "$PWD/node"
systemctl status qubiqoin-talks
```

Install the generated websites with the updated repository Caddyfile via
the existing [web deployment script](../server/03-web.sh). Check both
anonymous responses and confirm the session is never cached.

```sh
curl -fsSi https://qubiqoin.com/api/talks/session
curl -fsSi https://qubiqoin.com/api/talks/messages
```

The session should contain `{"user":null}` without a Set-Cookie header.
Test registration, posting, linking and logout in staging. To roll back,
restore the previous Caddyfile and site archive, then disable the service
with `systemctl disable --now qubiqoin-talks`. Preserve its data directory.
For Node security updates, verify a new release, update both pinned digests,
run the tests again on Linux and rerun the installer.

## Founder and moderation

The database reserves `zarazi` for Zarazi Sokani with no usable credential.
Only an operator can activate it, once. A successful two-factor sign-in grants moderation for one hour.
Verify the founder's identity independently before importing a verifier.
Never send anyone a password or put it in an argument or environment variable.
On a trusted Linux device the founder can generate a verifier with a hidden
prompt, using a unique password saved in their own password manager.

```sh
umask 077
systemd-ask-password 'New Talks password' | node deploy/talks/admin.mjs founder-verifier > /private/path/founder.secret
```

Use an authenticated confidential channel to give that file to the operator.
Treat verifiers as sensitive because they enable offline guessing. On the
origin, as root, run

```sh
cd /opt/qubiqoin-talks
runuser -u qubiqoin-talks -- ./node admin.mjs activate-founder < /private/path/founder.secret
```

No public registration or reset route can activate that account. Members
have no self-service password reset. Two additional local commands, run from that same
directory as the service user, moderate abuse. `./node admin.mjs remove ID`
removes one public post. `./node admin.mjs disable USERNAME` disables an
account and invalidates its active sessions and linked wallets.

### Sign in as Zarazi Sokani

On the trusted operator workstation, verify the SSH host key and configure the `qbq-seed1` alias for key-based access. The helper refuses password authentication and unknown host keys.

Open [Talks moderation](https://qubiqoin.com/talks/#moderation). If you have a regular member session, sign out first. Sign in with the reserved username `zarazi` and the founder’s unique Talks password. Generate the second factor from the trusted project checkout in a private PowerShell terminal.

```powershell
.\tools\dev\talks-founder.ps1
```

Paste the single-use code into **Founder code** and select **Sign in** within two minutes. Generating a new code cancels the previous one. The server keeps only its digest. Never put a code in a post or use it as a wallet link. Sign out after moderation. Anyone with root access to the origin controls both the application and this recovery mechanism. Restrict SSH keys and protect the workstation and hosting account independently.

If the password is lost, use `.\tools\dev\talks-founder.ps1 -ResetPassword` with Node.js 22.18+ or 24 on the trusted computer. Enter a new password twice at the hidden prompts. The helper pipes a locally computed salted verifier over SSH and invalidates all founder sessions, wallet links and pending codes. Password rotation requires an already activated account. No website endpoint can reset it.

Choose **Moderation** to search by username and review bans, mutes and recent actions. A ban ends all active sessions and revokes linked wallets. A mute blocks messages and reactions for one hour. Use the message controls to pin, unpin or remove a post. The server keeps the audit log for up to 90 days. It checks the founder role and the elevated browser session on every moderation request. The URL fragment grants no privileges. The linked wallet cannot use moderation routes.

## HTTP contract

Every route lives under `/api/talks`. Responses use JSON and `no-store`.
Errors carry `{error}`. A user contains `{username,founder}`. A message
contains `{id,username,founder,text,createdAt,replyTo,reactions,pinned}`
with a UTC ISO timestamp, optional reply ID and reaction counts by emoji.
Render user content as text nodes and never auto-link it. Do not display
the founder badge based on message text.

| Method and path | Request | Success |
| --- | --- | --- |
| GET /messages | Public, optional `before` cursor | `{messages,members,online,nextBefore,pinned}`, oldest first |
| GET /session | Browser cookie if present | `{user}` or `{user:null}` |
| POST /register or /login | `{username,password}` and `founderCode` on founder login | `{user}` and fresh browser cookie |
| POST /code | Browser session and `{}` | `{code,expiresIn:180}` |
| POST /pair | Native wallet and `{code}` | `{token,user,expiresAt}` |
| POST /messages | Session or wallet token and `{text}`, optional `replyTo` ID | `{message}` |
| POST /react | Session or wallet token and `{id,emoji}` | Toggles reaction |
| GET /admin?search=&offset=0 | Elevated founder browser session | `{users,total,audit}` |
| POST /moderate | Founder session, `action` and `username` or message `id` | `{ok:true}` |
| POST /logout | Session or wallet token and `{}` | `{user:null}` |

Fetch the newest 50 messages with `GET /api/talks/messages`. To request
earlier history, pass the positive integer `nextBefore` from the response
as `?before=<id>`. The cursor excludes that ID. Stop when `nextBefore` is
`null`. The first page may include an older pin in addition to the 50
messages. Deduplicate by message ID and always use the server's cursor.
`pinned` is the active message or `null`. The member list reflects the
returned posts. `online` counts distinct authors in the last five minutes.

New clients omit `channel`. The service accepts recognized legacy values
as aliases for the same feed. The old announcements write requires founder
privileges. Public messages contain no channel field.

All POST bodies must be UTF-8 JSON, up to 8 KiB. Browser writes require the
exact site Origin, same-origin fetch metadata when sent, and `X-QBQ-Talks: 1`.
There is no CORS allowance. Native wallet requests send no cookies, Origin
or Fetch Metadata headers. After pairing, use `Authorization: Bearer TOKEN`
only for posting, reacting and unlinking. Keep the token in memory. A wallet may
neither issue codes nor access registration or password controls. Pairing
consumes the code once and replaces the previous wallet for that browser
session. Browser logout revokes the linked wallet, too.

## Data and limits

Usernames are case-insensitive ASCII letters, numbers or underscores, 3–24
characters. Passwords are NFC-normalized, 15–128 characters and hashed using
an independent 16-byte salt with scrypt (`N=131072, r=8, p=1`). At most two
password derivations run at once. See the OWASP guides to
[password storage](https://cheatsheetseries.owasp.org/cheatsheets/Password_Storage_Cheat_Sheet.html),
[sessions](https://cheatsheetseries.owasp.org/cheatsheets/Session_Management_Cheat_Sheet.html)
and [CSRF defenses](https://cheatsheetseries.owasp.org/cheatsheets/Cross-Site_Request_Forgery_Prevention_Cheat_Sheet.html).

The server stores salted verifiers and SHA-256 digests of random session,
wallet and pairing secrets. Browser sessions expire after eight hours for members and one hour for the founder.
Cookies use the `__Host-` prefix, Secure, HttpOnly and SameSite=Strict.
Messages have a 1,000-character cap. Link detection and flood controls
reduce spam but cannot prevent every scam. Never post credentials.
The database at `/var/lib/qubiqoin-talks/talks.sqlite` prunes to the last
50,000 message IDs and 30 days at startup and every minute. The public
feed filters expired rows on every read. Keep the database, WAL and any
backups private. Restoring a backup can restore deleted posts, disabled
accounts and valid sessions. Invalidate all sessions before reopening a
restored instance and reapply moderation decisions.
