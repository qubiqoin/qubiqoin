# Supply-chain audit, 2026-12-04

Independent review of how QUBIQOIN software reaches users and how the project's
infrastructure is configured. The network has not launched. Nothing was fixed;
this document and the new test files listed in section 3 are the only changes.

## 1. Scope and commit

Commit (SHA-256 repository): `3025586c3c7ebcd5e3befab69f34c212399726bd651d195497184a7c32e58266`.

The audited code is the committed tree. Two facts about the working tree matter
for reading this report:

- `Cargo.lock` in the working tree differs from the committed one (it also
  resolves the uncommitted `apps/qubiqoin-wallet`). Both lock files were
  examined; where results differ it is said.
- While the audit ran, another engineer started editing `website/shared/*.js`
  and `website/build.py` in the working tree (at one point
  `website/shared/explorer.js` imported a `spec.js` that does not exist). The
  website review, the local build and every website test result below are for
  the committed files: they were exported with `git archive HEAD` into
  `.local/audit-web-head` and built into `.local/audit-site-supply` before those
  edits began.

In scope:

- `crates/qubiqoin-update`, `apps/qubiqoin-release`, `apps/qubiqoin-setup`,
  `docs/spec/releases-and-upgrades.md`, `docs/operations/release-signing.md`.
- `.github/workflows/ci.yml`, `.githooks/*`, `tools/secret-scan.sh`,
  `tools/dev/stage-lock.ps1`, `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`,
  `docs/third-party-licenses.md`.
- `deploy/server/*.sh`, `deploy/caddy/Caddyfile`.
- `website/` and the two live sites `https://qubiqoin.com` and
  `https://qubiqoin.org` (read-only GET and HEAD requests).

Out of scope by instruction: `deploy/docker`, `deploy/packaging`,
`deploy/systemd`, `integrations`.

## 2. Method

- Read the code and configuration listed in section 3.1.
- For every suspected defect: a test, a crafted input, or a command sequence
  with its observed output. Rust tests were built and run in release mode with
  a private target directory (`--target-dir .local\audit-target-supply -j 6`,
  `--locked`), Rust 1.98.0.
- Dependency review with `cargo-audit 0.23.0` and `cargo-deny 0.22.3`, installed
  with `cargo install --locked --root .local\audit-tools`, plus an analysis of
  `cargo metadata --locked` (sources, licences, build scripts, native code,
  duplicates).
- The website was built with `python website\build.py --out .local\audit-site-supply`
  and its output inspected with a script. It was not served locally; the
  explorer was driven in Node against a stand-in for the browser objects it
  uses and a table of crafted API answers.
- Live sites: 11 HEAD or GET requests in total to `qubiqoin.com`,
  `qubiqoin.org` and `www.qubiqoin.org`; DNS lookups of four names; two GET
  requests to `api.github.com` to see whether the hard-coded update source
  `qubiqoin/qubiqoin` exists. No scanning tool, no SSH, no request to the origin.
- The scanner, the deploy archive check and the installer's DLL search order
  were exercised in throwaway directories under `%TEMP%` that were deleted
  afterwards. The installer was never run in a mode that installs or removes
  anything: only a developer build without payload, with `--help`.

## 3. What was and was not reviewed

### 3.1 Reviewed

Read in full unless a note says otherwise:

| Area | Files |
|---|---|
| Updater | `crates/qubiqoin-update`: `Cargo.toml`, `build.rs`, `src/lib.rs`, `check.rs`, `download.rs`, `fetch.rs`, `http.rs`, `manifest.rs`, `source.rs`, `state.rs`, `trust.rs`, `url.rs`, `policy.rs`, `digest.rs`, `transport.rs`, `testkit.rs`, `version.rs` (lines 1 to 215: parsing and ordering; its unit tests not read), `tests/test_trust_root.rs`. `src/tests.rs`: first 260 lines and the list of test names. |
| Release tool | `apps/qubiqoin-release`: `Cargo.toml`, `src/main.rs`, `cli.rs`, `commands.rs`, `secure_file.rs`; `tests/cli.rs` first 75 lines and test names. |
| Installer | `apps/qubiqoin-setup`: `Cargo.toml`, `build.rs`, `src/main.rs`, `args.rs`, `install.rs`, `windows.rs`, `extract.rs` (lines 1 to 490), `tests/cli.rs`. The PE import table of the built `qubiqoin-setup.exe`. |
| Crypto used by the above | `crates/qubiqoin-crypto/src/pqdual.rs` lines 80 to 316 (key bundle, release signing and verification) only. |
| Build and CI | `.github/workflows/ci.yml`, `.githooks/pre-commit`, `.githooks/pre-push`, `tools/secret-scan.sh`, `tools/dev/stage-lock.ps1`, `Cargo.toml`, `rust-toolchain.toml`, `.gitignore`, `.gitattributes`, `docs/third-party-licenses.md`. `Cargo.lock` through the tools and `cargo metadata`, not line by line. |
| Server | `deploy/server/01-harden.sh`, `02-build-env.sh`, `03-web.sh`, `deploy/caddy/Caddyfile`. |
| Website | `website/build.py` (lines 1 to 260 and 545 to 700), `release.py`, `templates/base.html`, `config.js`, `pages/org/download.html`; `shared/api.js`, `explorer.js`, `charts.js`, `network.js`, `site.js`, `theme-carry.js`, `docs.js`, `price.js`, `price-state.js`, `market.js`, `qid.js`, `calc.js`, `calc-ui.js`. The 390 files of the built sites, by script. |
| Specification | `docs/spec/releases-and-upgrades.md`, `docs/operations/release-signing.md`. |

### 3.2 Not reviewed

- `apps/qubiqoin-setup/src/ui.rs` and `theme.rs` (the setup window): only
  searched for process, file and install calls. `extract.rs` lines 490 to 831
  (its unit tests).
- `apps/qubiqoin-wallet` is not committed. Its `src/update.rs` was read to learn
  how the updater is called; nothing else of it was looked at, and no finding is
  raised against it.
- Everything in `crates/qubiqoin-crypto` except the lines named above, and the
  `fips204`/`fips205` crates themselves. The signature scheme is taken as given.
- `website/docsite.py`, `docsmap.py`, `md.py`, `seo.py`, `pages.py`, `faq.py`,
  `diagrams.py`, `htmltext.py`, `icons.py`, `specdata.py`, `website/dev/*`,
  `website/docs/*.md`, the page fragments other than `download.html`, and
  `shared/nav.js`, `depth.js`, `gl.js`, `coin3d.js`, `emission3d.js`,
  `netmap3d.js`, `worldmap.js`, `site.css`, `docs.css`. Their output was checked
  in the built site (no inline script or style, no external resource), their
  source was not read.
- `design/assets/*.js` (shipped to the sites as `/assets`): searched for DOM
  sinks and network calls only.
- `tools/design`, `tools/devnet`, `tools/exchange-sim`, `tools/pq-bench`,
  `tools/refimpl`, `tools/sim`.
- The server itself, the Cloudflare zone settings, the GitHub organisation and
  repository settings (branch protection, who can publish a release). Only what
  the files say and what the public sites answer.
- A packaged installer with a payload, on a clean Windows machine. A real
  install, upgrade and uninstall were not run.
- The real HTTPS transport against a hostile TLS server (only its code and the
  `reqwest` source were read).

## 4. Findings

Severity counts: critical 0, high 2, medium 7, low 13, informational 5.

| Id | Severity | Title |
|---|---|---|
| QBQ-S-1 | high | The public sites answer over plain HTTP and never redirect to HTTPS |
| QBQ-S-2 | high | The release secret key is stored as an unencrypted file |
| QBQ-S-3 | medium | No expiry or freshness rule: a manifest of any age is accepted (freeze) |
| QBQ-S-4 | medium | The hop from Cloudflare to the origin is not authenticated |
| QBQ-S-5 | medium | One key, no threshold, no rotation, no revocation |
| QBQ-S-6 | medium | The installer loads DLLs from its own folder before its protection runs |
| QBQ-S-7 | medium | The secret scanner misses the project's own key format, UTF-16 files and merges |
| QBQ-S-8 | medium | An interrupted upgrade leaves mixed versions; there is no rollback |
| QBQ-S-27 | medium | Linux release binaries are built on the internet-facing web and seed host |
| QBQ-S-9 | low | The request deadline is per redirect hop, not per fetch |
| QBQ-S-10 | low | A higher sequence number that is seen but not usable withdraws nothing |
| QBQ-S-11 | low | Downloads accumulate; the library never removes one |
| QBQ-S-12 | low | The version is matched as a substring of the asset name |
| QBQ-S-13 | low | The uninstaller deletes through a junction inside the install folder |
| QBQ-S-14 | low | 404 responses carry none of the security headers |
| QBQ-S-15 | low | A stalled or malformed API answer leaves explorer views loading for ever |
| QBQ-S-16 | low | CI does not gate dependencies, pins the tested commit in one job only, never runs the trust-root tests |
| QBQ-S-17 | low | The website's second manifest parser disagrees with the updater |
| QBQ-S-18 | low | `docs/third-party-licenses.md` lists no Rust crate |
| QBQ-S-19 | low | Server hardening: root over SSH from anywhere, no automatic updates |
| QBQ-S-20 | low | The site deploy accepts symbolic links and is not atomic |
| QBQ-S-21 | low | The signing tool does not enforce the sequence rule |
| QBQ-S-22 | informational | Specification and code disagree about what exists |
| QBQ-S-23 | informational | What an update check reveals |
| QBQ-S-24 | informational | Dead cache rule, HSTS scope, missing document |
| QBQ-S-25 | informational | `tools/dev/stage-lock.ps1` |
| QBQ-S-26 | informational | No reproducible build, no Authenticode, dynamic C runtime |

### QBQ-S-1. The public sites answer over plain HTTP and never redirect to HTTPS

- Severity: high. An attacker on the visitor's network can rewrite the page
  that lists the downloads, their checksums and the release key fingerprint.
- Affected: `deploy/caddy/Caddyfile:13` (`auto_https disable_redirects`), lines
  49, 55, 60, 66 (every site also listens on `http://`), and the Cloudflare zone
  setting the file leaves the decision to ("Cloudflare decides the public
  scheme", line 12).
- Description: both domains return the full site with status 200 on port 80.
  Nothing on the way redirects to HTTPS: the origin is configured not to, and
  the edge does not either. The `Strict-Transport-Security` header is sent, but
  a browser ignores it on an HTTP response and learns it only after a first
  HTTPS visit; the header has no `preload` directive.
- Reproduce:

  ```text
  > curl.exe -s -I http://qubiqoin.org/
  HTTP/1.1 200 OK
  Content-Type: text/html; charset=utf-8
  Cache-Control: public, max-age=300
  Strict-Transport-Security: max-age=31536000
  Server: cloudflare

  > curl.exe -s -I http://qubiqoin.com/
  HTTP/1.1 200 OK
  Strict-Transport-Security: max-age=31536000
  ```

- Impact: anyone who reaches the site through an `http://` link or a typed
  address on a hostile network (public Wi-Fi, a compromised router, an ISP)
  receives whatever the attacker serves: a download link to another file with
  a matching checksum next to it, another fingerprint, another script. The
  download page tells users that the checksum on the page "is how you know the
  file is the right one" (`website/pages/org/download.html:35`).
- Fix: turn on "Always Use HTTPS" at Cloudflare and let the origin redirect as
  well (remove `disable_redirects` once QBQ-S-4 is done, or add an explicit
  `redir` in the `http://` blocks). Add `includeSubDomains; preload` to HSTS and
  submit both domains for preloading before launch.

### QBQ-S-2. The release secret key is stored as an unencrypted file

- Severity: high. The key that can run code on every updating wallet is
  protected by nothing but the access list of one file.
- Affected: `apps/qubiqoin-release/src/commands.rs:115-173` (`keygen`),
  `189-210` (`read_seed`); `docs/spec/releases-and-upgrades.md:58`;
  `docs/operations/release-signing.md` sections 2 and 3.
- Description: `keygen` writes the 128-byte seed as 256 hexadecimal digits.
  There is no passphrase, no key derivation, no hardware token and no second
  factor. The file is created owner-only (verified, section 5), but any
  program running as that user, any backup or sync tool that reads the folder,
  and anyone with the disk and the login reads it and can then sign. The backup
  procedure copies the same plain file to two more media. The workspace already
  depends on `argon2` and `chacha20poly1305`; neither is used here.
- Reproduce: `audit_the_secret_key_file_is_not_the_bare_seed` in
  `apps/qubiqoin-release/tests/audit_release.rs`. It runs `keygen`, reads the
  secret file as a bare seed and derives the published public key from it:

  ```text
  the secret key file is 257 bytes of plain hexadecimal seed; whoever reads it once can sign releases
  ```

- Impact: one read of one file, once, by malware or from a lost backup medium,
  is a silent and permanent compromise of every installation that updates
  automatically. There is no way to revoke the key afterwards (QBQ-S-5).
- Fix: never write the seed in the clear. Encrypt the file with a key derived
  from a passphrase (Argon2id, then an AEAD), ask for the passphrase on the
  terminal without echo, and keep `--secret -` for an offline or hardware
  source. Better: hold the key in a hardware device or split it (QBQ-S-5).

### QBQ-S-3. No expiry or freshness rule: a manifest of any age is accepted (freeze)

- Severity: medium. Whoever controls what a wallet can reach keeps it on an old
  release for ever, and the wallet reports that it is current.
- Affected: `crates/qubiqoin-update/src/check.rs:171-234` (`evaluate`);
  `manifest.rs` (the `created` field is parsed and never used);
  `docs/spec/releases-and-upgrades.md` section 8 ("no expiry") and section 14.
- Description: a manifest carries a creation time and no expiry, and the
  updater never compares anything with the clock. A source, or an attacker in
  front of both sources, serves the newest manifest it wants the wallet to
  know; every later release stays invisible. The rollback record only helps a
  wallet that has already seen something newer. Because one validly signed
  manifest was seen, the check counts as successful: a caller that follows the
  `CheckReport` documentation shows "up to date", not "could not check". The
  specification states this limit openly; it remains a defect of an updater
  that is on by default, because a wallet frozen below a mandatory release
  silently leaves the network.
- Reproduce: `audit_a_manifest_from_1970_is_not_accepted` in
  `crates/qubiqoin-update/tests/audit_supply_chain.rs`:

  ```text
  a release signed (as far as the manifest says) in 1970 was accepted as current: Some(("1.1.0", 1))
  ```

- Impact: indefinite freeze and delayed delivery of security fixes; with
  QBQ-S-10, re-delivery of a release the project has withdrawn to any wallet
  that has not seen the withdrawal.
- Fix: sign a short-lived "latest" statement (sequence number, manifest hash,
  expiry) that is re-signed on a schedule, or add an expiry to the manifest and
  re-sign; refuse expired data and tell the user that the update channel is
  stale. Treat "nothing newer for N days and no fresh statement" as "could not
  check".

### QBQ-S-4. The hop from Cloudflare to the origin is not authenticated

- Severity: medium. The public certificate ends at Cloudflare; behind it the
  site travels over HTTP or over TLS that nobody verifies.
- Affected: `deploy/caddy/Caddyfile:3-8` and every `tls internal` line (50, 56,
  61, 67); `deploy/server/03-web.sh:70-71` (ports 80 and 443 open to every
  address).
- Description: the origin serves plain HTTP and HTTPS with a certificate of
  Caddy's own internal authority, "so it works with Cloudflare's Flexible and
  Full modes". In Flexible mode Cloudflare fetches the site over HTTP; in Full
  mode it accepts any certificate. Either way an attacker on the path between
  Cloudflare and the host, or one who can make Cloudflare connect elsewhere,
  changes what every visitor receives while the visitor's browser shows a valid
  certificate. The origin also answers any client directly on both ports, so
  the Cloudflare layer can be bypassed by anyone who knows the address, and the
  address of a seed host is public by design. Which mode the zone uses cannot
  be seen from outside; the file says the switch to "Full (strict)" is pending.
- Reproduce: read the Caddyfile lines above; the document it refers to for the
  switch, `docs/operations/cloudflare-dns.md`, is not in the repository.
- Impact: as QBQ-S-1, for every visitor at once, for an attacker in a less
  common position.
- Fix: install a Cloudflare origin certificate, set the zone to "Full
  (strict)", enable Authenticated Origin Pulls (`client_auth` in Caddy), stop
  listening on port 80 at the origin, and allow 443 only from Cloudflare's
  address ranges in `ufw`.

### QBQ-S-5. One key, no threshold, no rotation, no revocation

- Severity: medium. A stolen key cannot be withdrawn and a lost key ends
  automatic updates for every existing installation; both are permanent.
- Affected: `crates/qubiqoin-update/src/trust.rs:77-104` (one compiled-in key),
  `manifest.rs:42-44` (`QBQROTAT` reserved, refused);
  `docs/spec/releases-and-upgrades.md` section 12 ("Design. Not implemented.").
- Description: the trust root is a single key bundle. Two signature algorithms
  protect against a break of one algorithm, not against theft: both halves come
  from the same 128-byte seed in the same file (QBQ-S-2). There is no second
  signer, no offline root that could replace a compromised signing key, no
  revocation list and no rotation code. The designed rotation statement would
  not help after a theft either, as the specification says. The only recovery
  is a manual reinstall by every user, announced over the same channels the
  thief can imitate.
- Reproduce: by reading; `Manifest::parse` refuses the rotation magic
  (`audit_holds_every_accepted_byte_string_is_its_own_canonical_encoding`).
- Impact: the blast radius of QBQ-S-2 is every automatically updating wallet,
  for ever.
- Fix: before launch, split authority: an offline root key (ideally a
  threshold of several holders) that signs short-lived delegations to the
  day-to-day release key, as in TUF. Compile in the root. Implement rotation
  and a signed revocation that wallets fetch with the manifest. Require a
  threshold for mandatory releases at least.

### QBQ-S-6. The installer loads DLLs from its own folder before its protection runs

- Severity: medium. A file with the right name next to the installer runs as
  the user as soon as the installer is started.
- Affected: `apps/qubiqoin-setup/src/main.rs:150-153`,
  `src/windows.rs:27-36` (`system_dlls_only`), the link settings of the program
  (none); `docs/spec/releases-and-upgrades.md` section 13 ("DLLs are loaded
  from the system folder only").
- Description: `SetDefaultDllDirectories` is called at the start of `main`.
  By then Windows has already loaded every DLL in the program's import table,
  using the standard search order, which begins with the folder the program is
  in. The built installer imports `dwmapi.dll`, `uxtheme.dll`, `opengl32.dll`
  and `VCRUNTIME140.dll` statically; none is a "known DLL", and the image is
  linked without `DependentLoadFlags`. An installer is normally started from
  the Downloads folder, where other downloads land.
- Reproduce: import table of
  `.local\audit-target-supply\release\qubiqoin-setup.exe` (`DependentLoadFlags:
  0x0`; the four names above marked "NOT a KnownDLL"). Then, in a temporary
  folder, a copy of the developer-build installer next to a text file with the
  name of one of those DLLs, started with `--help`:

  ```text
  no planted file         : exit 0x00000000, stdout starts b'QUBIQOIN Wallet Setup\n'
  dwmapi.dll planted      : exit 0xC000012F, stdout starts b''
  uxtheme.dll planted     : exit 0xC000012F, stdout starts b''
  opengl32.dll planted    : exit 0xC000012F, stdout starts b''
  VCRUNTIME140.dll planted: exit 0xC000012F, stdout starts b''
  ```

  0xC000012F is "not a valid image": the loader took the planted file from the
  installer's folder before any installer code ran. A real DLL with those
  exports would have been loaded and run.
- Impact: code execution as the user when the installer is run from a folder
  an attacker could put a file into (a second download, an unpacked archive, a
  shared folder). The updater's own download folder is new and private, so the
  automatic path is not affected; the manual download path is.
- Fix: link the installer with `/DEPENDENTLOADFLAG:0x800` (search System32
  only) and delay-load what is not needed at start; link the C runtime
  statically (`-C target-feature=+crt-static`), which also removes the
  dependency on `VCRUNTIME140.dll` (QBQ-S-26). Keep the run-time call.

### QBQ-S-7. The secret scanner misses the project's own key format, UTF-16 files and merges

- Severity: medium. The one automatic guard against committing the release
  key or a token does not see the most likely accidents on this project's own
  platform.
- Affected: `tools/secret-scan.sh:24-28` (patterns), `:31` (names), `:45`
  (`git log -p`), `:49` and `:92` (`grep -I`); `.githooks/pre-push`;
  `.github/workflows/ci.yml:40-41`.
- Description, three independent gaps:
  1. Files that contain NUL bytes are skipped in every mode: `grep -I` in tree
     mode, and "Binary files differ" from `git diff` and `git log -p` in the
     other two. UTF-16 text has NUL bytes, and UTF-16 is what `>` and
     `Out-File` write in Windows PowerShell 5.1, the shell this project's
     operator documents use. (During this audit `git show HEAD:Cargo.lock >
     file` produced exactly such a file.)
  2. There is no pattern for the release secret (256 hexadecimal digits on one
     line) or for a wallet seed. It is caught only if the file name ends in
     `.secret`, `.key`, `.wallet` or `.pem`.
  3. Range mode reads `git log -p`, which prints no patch for a merge commit,
     so anything added while resolving a merge passes the pre-push hook.
  In addition the hooks are opt-in per clone, `--no-verify` skips them, and CI
  scans only the files at the tip, never history.
- Reproduce (throwaway repository, the script copied unchanged; the token is
  a made-up `ghp_` string):

  ```text
  --- control: plain ASCII token is caught (staged)
  secret-scan: pattern matched: gh[pousr]_[A-Za-z0-9]{36,}
  exit 1
  --- 1: the same token and a PEM header in a UTF-16 file
  secret-scan: clean (staged)     staged exit 0
  secret-scan: clean (tree)       tree exit 0
  secret-scan: clean (range)      range exit 0
  --- 2: the release secret (256 hex digits) under an innocent name, ASCII
  secret-scan: clean (staged)     staged exit 0
  secret-scan: clean (tree)       tree exit 0
  --- 3: a token that enters through a merge commit (ASCII)
  secret-scan: clean (range)      range exit 0
  ```

- Impact: a committed and pushed release key is the event of QBQ-S-2 in
  public.
- Fix: decode UTF-16 (or refuse it) and scan binary files with `grep -a`; add
  a pattern for a line of 256 hexadecimal digits and for 24-word phrases; use
  `git log -p -m` or `--cc` (or diff each commit against its first parent) in
  range mode; scan the pushed range in CI as well; point
  `qubiqoin.secretfile` at the real secret in the operator's clone.

### QBQ-S-8. An interrupted upgrade leaves mixed versions; there is no rollback

- Severity: medium. With automatic updates on by default, a failure in the
  middle of an install leaves every affected machine with a broken wallet that
  only a manual reinstall repairs.
- Affected: `apps/qubiqoin-setup/src/install.rs:253-267` (`replace_file`),
  `:318-338` (the loop over the payload).
- Description: files are replaced one at a time in archive order. Each one is
  written without `sync_all` and renamed over the old file. If the process
  stops between two files (power loss, a full disk, a file another program
  holds open), earlier files are the new version and later files the old one;
  after a power loss the last file may be empty, because its data was never
  flushed. The old files are deleted or swept as `.old-<pid>`, so nothing can
  be restored. Nothing records that an install is in progress, the wallet is
  not checked after the install, and no previous version is kept to fall back
  to when the new one does not start.
- Reproduce: `audit_a_failed_upgrade_leaves_the_previous_version_intact` in
  `apps/qubiqoin-setup/tests/audit_installer.rs` makes the second file of an
  upgrade fail:

  ```text
  after a failed upgrade the folder holds "wallet v2" next to "node v1"
  ```

- Impact: wallet and node of different versions next to each other, or a
  wallet that does not start. Wallet data is in another folder and is not
  touched, so no funds are lost; availability is, on every machine where it
  happens.
- Fix: unpack the whole payload into a new sibling folder, flush it, then
  switch with one rename (or a version folder and a small launcher); keep the
  previous version until the new wallet has started once; write a marker
  before and remove it after, and repair on the next start if it is found.

### QBQ-S-27. Linux release binaries are built on the internet-facing web and seed host

- Severity: medium. The machine with the largest attack surface produces files
  the owner then signs.
- Affected: `deploy/server/02-build-env.sh:5-6` ("Linux binaries are built on
  Linux, from the public repository" on the "seed host"), `:33-34`
  (`rustup-init.sh` downloaded and run without a checksum).
- Description: the build user and toolchain are installed on the same host
  that runs the public web server, the P2P seed and SSH as root (QBQ-S-19).
  The build user is unprivileged, which protects the services from the build,
  not the build from the host: whoever gains root there controls the compiler,
  the sources and the output. `docs/operations/release-signing.md` says "never
  sign something you did not build" and "never sign on a machine you do not
  control"; the Linux assets would be built on the most exposed machine and
  carried to the signing machine. The toolchain bootstrap is the unpinned
  `https://sh.rustup.rs` script.
- Reproduce: by reading the script.
- Impact: a compromise of the web host becomes a compromise of the signed
  Linux and Hive OS release files.
- Fix: build release files on a machine that serves nothing (or in an
  ephemeral, offline builder), make the build reproducible (QBQ-S-26) and
  compare the result from two independent hosts before signing. Verify
  `rustup-init` against its published SHA-256.

### QBQ-S-9. The request deadline is per redirect hop, not per fetch

- Severity: low. A hostile source can hold a check or a download six times
  longer than the specification allows; the delay is still bounded.
- Affected: `crates/qubiqoin-update/src/fetch.rs:46-53`;
  `docs/spec/releases-and-upgrades.md:257-258`.
- Description: every hop of a redirect chain is a new request with the full
  timeout. Six hops are possible (one request and five redirects), so one
  manifest or signature can take 180 s instead of 30 s and one asset 3 h
  instead of 30 min, per source. A redirect to the same host is always allowed,
  so the mirror alone can do it.
- Reproduce: `audit_redirect_hops_share_one_deadline` in
  `tests/audit_supply_chain.rs`:

  ```text
  one manifest fetch was granted 180s in total; the specification says 30s
  ```

- Impact: slow checks; no acceptance rule is affected.
- Fix: compute one deadline per fetch and pass the remaining time to each hop.

### QBQ-S-10. A higher sequence number that is seen but not usable withdraws nothing

- Severity: low. It needs an operator mistake or a deliberately partial
  release, and an attacker who then withholds; the specification promises more
  than the code does.
- Affected: `crates/qubiqoin-update/src/check.rs:207-233` and `:290-298`;
  `docs/spec/releases-and-upgrades.md:333-335`.
- Description: the stored sequence number is raised only by the manifest that
  `check` returns. A manifest with a valid signature, the right network and a
  higher sequence number that fails a later step (no file for this platform, a
  pre-release for a wallet on a final release) is counted in
  `signed_manifests` and forgotten. The older manifest is accepted in the same
  check and remains acceptable afterwards, although the wallet has verified
  that the key holder has moved on.
- Reproduce: `audit_a_seen_higher_sequence_withdraws_the_older_manifest`:

  ```text
  the wallet verified sequence 6 and still accepted sequence Some(5) (stored: 5)
  ```

- Impact: "wallets that see the new one never take the old one" does not hold
  for a withdrawal manifest that lacks a platform.
- Fix: record the highest sequence number seen under a valid signature for the
  wallet's network, whether or not the manifest is usable, and report "a newer
  release exists but has no file for this platform". Let the signing tool warn
  when a manifest covers fewer platforms than its predecessor.

### QBQ-S-11. Downloads accumulate; the library never removes one

- Severity: low. Disk space only, and only as fast as the caller retries.
- Affected: `crates/qubiqoin-update/src/download.rs:97-110`, `:202-234`.
- Description: each `download` creates a new directory with a random name.
  The accepted release is offered again by every check until it is installed,
  so a caller that downloads on every check keeps one full copy (up to 512 MiB)
  per attempt for as long as the install does not succeed. There is no function
  that removes earlier copies and `VerifiedFile` does not clean up on drop.
- Reproduce: `audit_repeated_downloads_do_not_accumulate`:

  ```text
  three checks of the same release left 3 copies
  ```

- Fix: a `cleanup(dest_dir)` that removes every sub-folder except the one for
  the current manifest hash, called by `download`; or name the folder after the
  manifest hash and reuse a verified file.

### QBQ-S-12. The version is matched as a substring of the asset name

- Severity: low. Only the key holder can produce such a manifest, and the
  hashes still bind the content.
- Affected: `crates/qubiqoin-update/src/manifest.rs:387-391`;
  `website/release.py:156`.
- Description: the rule "the file name is bound to the version, so files of
  different releases can never be confused" is `name.contains(version)`. A
  manifest for 1.2.3 accepts files named for 11.2.3, 1.2.30, 1.2.3-rc.1 or
  2.1.2.3.
- Reproduce: `audit_an_asset_name_of_another_version_is_refused` in
  `tests/audit_manifest.rs`:

  ```text
  a manifest of version 1.2.3 accepted the file name QUBIQOIN-11.2.3-windows-x64-setup.exe
  ```

- Fix: require the version to be delimited (start of name or one of `-_`
  before it; `-`, `_` or `.` followed by a non-digit after it), or require the
  conventional name for each platform.

### QBQ-S-13. The uninstaller deletes through a junction inside the install folder

- Severity: low. It needs write access to the install folder, which the user
  already has; it breaks a stated guarantee about wallet data.
- Affected: `apps/qubiqoin-setup/src/install.rs:474-493` (`remove_installed`),
  `:230-249` (`sweep`).
- Description: installing checks every path component for links and junctions
  (`extract::destination`). Uninstalling joins each listed path to the folder
  and deletes it, and `sweep` deletes `.new` and `.old-<digits>` siblings, with
  no such check. A sub-folder that has become a junction leads the uninstaller
  out of the install folder. The list of files is a text file in that folder.
- Reproduce: `audit_uninstall_does_not_delete_through_a_junction`:

  ```text
  the uninstaller deleted ...\Roaming\QUBIQOIN\wallets\main.wallet through the junction ...\app\lib
  ```

  The same test shows that installing into that folder is refused.
- Fix: resolve each path with the same `destination` check before deleting
  and skip anything that is reached through a link.

### QBQ-S-14. 404 responses carry none of the security headers

- Severity: low. The error page has no sensitive function, but it can be
  framed and is the one response without HSTS and a CSP header.
- Affected: `deploy/caddy/Caddyfile:42-46` (`handle_errors`).
- Description: the `header` block applies to the normal route. The error
  route rewrites to `/404.html` and serves it without it.
- Reproduce:

  ```text
  > curl.exe -s -I https://qubiqoin.org/this-page-does-not-exist
  HTTP/1.1 404 Not Found
  Content-Type: text/html; charset=utf-8
  last-modified: Fri, 04 Dec 2026 02:36:47 GMT
  Server: cloudflare
  ```

  No `Content-Security-Policy`, `X-Frame-Options`, `Strict-Transport-Security`,
  `X-Content-Type-Options` or `Referrer-Policy`, all of which the same request
  for `/` returns. The page keeps its `<meta>` policy, which cannot express
  `frame-ancestors`.
- Fix: put the headers into a snippet and import it inside `handle_errors`
  too.

### QBQ-S-15. A stalled or malformed API answer leaves explorer views loading for ever

- Severity: low. Availability of a public page against the API it trusts for
  data; no script injection (section 5).
- Affected: `website/shared/api.js:42-65` (the timer is cleared at line 53,
  the body is read at line 57); `website/shared/explorer.js:147`, `:211`,
  `:415` and every other place a list item is used without a check.
- Description: (a) the 8 s timeout covers the time until response headers.
  A server that sends headers and then stalls the body is never aborted; the
  pending request is also shared with every later request for the same path,
  so the view never recovers. The body has no size limit either. (b) Answers
  that are valid JSON but not the expected shape throw inside a view: a size
  between 0 and 0.5 gives a BigInt division by zero, a `null` list item a
  property access on null, a time of 1e18 an invalid date. The exception is not
  caught and the loading skeleton stays. `api.js` says "Never throws, never
  hangs" and the explorer "Every view has every state".
- Reproduce: `website/tests/audit_api_robustness.test.mjs` with
  `QBQ_AUDIT_DEFECTS=1`, on the committed files:

  ```text
  not ok 3 - audit: a response whose body never arrives ends as 'unavailable'
    actual: 'STILL PENDING after ten times the timeout'
  not ok 4 - audit: a malformed answer leaves the loading state
    error: 'Division by zero'
  ... "TypeError: Cannot read properties of null (reading 'index')"
  ... "RangeError: Invalid time value"
  ```

- Fix: keep the abort timer until the body has been read and cap the body
  size; wrap each view in one `try`/`catch` that shows the "unavailable" state;
  ignore list items that are not objects.

### QBQ-S-16. CI does not gate dependencies, pins the tested commit in one job only, never runs the trust-root tests

- Severity: low. No secret can leak and no untrusted code gets write access
  (section 5); these are gaps in what a green check means.
- Affected: `.github/workflows/ci.yml:89-96`, `:119`.
- Description:
  1. No dependency check. Today's result of the tools on the committed lock
     file: one advisory (`curve25519-dalek 4.1.3`, RUSTSEC-2026-0620, through
     `x25519-dalek` in `qubiqoin-crypto`), one yanked crate
     (`pin-project-lite 0.2.17`, under `reqwest`), one unmaintained crate
     (`ttf-parser 0.25.1`, under `eframe` in the installer). Section 6.
  2. The `rust` job fetches `$GITHUB_REF` and tests whatever that names when
     the job starts. Only the `hygiene` job compares the result with
     `$GITHUB_SHA`, and only for pushes. A check can therefore be reported for
     a commit that was not the one compiled and tested.
  3. `cargo test --workspace` never enables `test-trust-root`, so
     `crates/qubiqoin-update/tests/test_trust_root.rs`, the only end-to-end
     test of the public updater API with a key, compiles to nothing
     (`running 0 tests`).
  4. The secret scan sees the tip only (QBQ-S-7).
- Fix: add `cargo audit` and `cargo deny check` (with a committed `deny.toml`)
  as a job; compare `git rev-parse HEAD` with `$GITHUB_SHA` in both jobs (for
  pull requests fetch the SHA itself); add a step
  `cargo test --release --locked -p qubiqoin-update --features test-trust-root`.

### QBQ-S-17. The website's second manifest parser disagrees with the updater

- Severity: low. A manifest made by the project's own tool can be refused by
  the site build, and one the site would list can be refused by every wallet.
- Affected: `website/release.py:76-84` (`url_ok`) against
  `crates/qubiqoin-update/src/url.rs`.
- Description: `release.py` re-implements the manifest rules. Its URL rule
  refuses a port and a query that contains `//` or `..`, which the updater
  accepts, and accepts an empty or hyphen-led host label and the escapes `%00`
  and `%zz`, which the updater refuses.
- Reproduce: `website/tests/audit_release_parity.py` with
  `QBQ_AUDIT_DEFECTS=1` lists six differences; the updater's side is pinned by
  `audit_holds_a_notes_url_with_a_port_or_a_query_is_canonical_for_the_updater`.
- Fix: let the build ask `qubiqoin-release` for the parsed manifest (a
  `verify --json` output) instead of parsing it again, or generate shared test
  vectors that both parsers must agree on.

### QBQ-S-18. `docs/third-party-licenses.md` lists no Rust crate

- Severity: low. A compliance gap for distributed binaries, not a licence
  conflict.
- Affected: `docs/third-party-licenses.md`.
- Description: the document covers fonts, the upstream project and design
  tools. The binaries link 484 crates (committed workspace, all targets). All
  of them are permissive and compatible with MIT OR Apache-2.0 distribution,
  but 33 have no MIT or Apache-2.0 option and need their own notice in a binary
  distribution: BSD-3-Clause (`curve25519-dalek`, `x25519-dalek`, `subtle`),
  ISC (`rustls-webpki`, `untrusted`, `libloading`), Unicode-3.0 (the ICU
  crates), Zlib, BSL-1.0, CC0-1.0 (`bip39`, `bitcoin_hashes`),
  CDLA-Permissive-2.0 (`webpki-roots`). 18 more are Apache-2.0 only (among them
  `rpassword` and `opencl3`). The installer embeds the Ubuntu font through
  `epaint_default_fonts` (`LicenseRef-UFL-1.0`, plus OFL-1.1), which
  `cargo deny` rejects against a permissive allow-list and which the document's
  font section does not mention. The uncommitted wallet adds MPL-2.0 crates
  (`cssparser`, `selectors`, `dtoa-short`, `option-ext`).
- Reproduce: section 6.
- Fix: generate the list (`cargo about` or `cargo deny list`) at release time,
  ship it with every binary, and add the Ubuntu font licence text to the
  installer's notices.

### QBQ-S-19. Server hardening: root over SSH from anywhere, no automatic updates

- Severity: low. Key-only authentication and a default-deny firewall are in
  place; the rest is missing depth.
- Affected: `deploy/server/01-harden.sh:30` (`PermitRootLogin
  prohibit-password`), `:50` (`ufw limit 22/tcp` from any address); the
  absence of any step for updates.
- Description: administration is by direct root login. SSH is reachable from
  every address (rate-limited). The script neither installs nor verifies
  `unattended-upgrades`, and nothing reboots after a kernel update. Caddy comes
  from the distribution's `universe` repository, which receives security fixes
  on a best-effort basis only. `AllowUsers`, `AllowTcpForwarding no` and
  `AllowAgentForwarding no` are not set.
- Reproduce: by reading.
- Fix: a named administrator with `sudo`, `PermitRootLogin no`, SSH limited to
  known addresses or behind a VPN, `unattended-upgrades` enabled and checked by
  the script, Caddy from its official repository with a pinned key.

### QBQ-S-20. The site deploy accepts symbolic links and is not atomic

- Severity: low. The archive comes from the operator; the script claims to
  stop a hostile one.
- Affected: `deploy/server/03-web.sh:35-39`, `:58-65`.
- Description: the archive is checked for absolute paths and `..` in member
  names only. A symbolic link member passes, is extracted, survives the
  `chown`/`chmod` steps (which skip links) and is then followed by Caddy's file
  server, so the site can publish any file the `caddy` user can read, including
  the key of Caddy's internal certificate authority. Separately, the swap is
  two `mv` calls: between them the site does not exist, and if the second
  fails the `EXIT` trap deletes the new tree while the old one sits in
  `qubiqoin.old`. `systemctl restart` drops connections where `reload` would
  not.
- Reproduce: an archive with `com/leak.txt -> /etc/shadow`,
  `com/ca-key.txt -> /var/lib/caddy/.../root.key` and `org/up -> ../../../`,
  given to the check of lines 35 to 38:

  ```text
  ACCEPTED by the path check
  lrw-r--r-- 0/0   0 1970-01-01 04:00 com/leak.txt -> /etc/shadow
  ```

- Fix: refuse every member that is not a regular file or directory
  (`tar -tvzf` and test the type, or `find "$STAGE" ! -type f ! -type d`
  after extraction); swap with a symlink flip or `renameat2`/`mv -T`; clear the
  trap before the first `mv`; `reload` instead of `restart`.

### QBQ-S-21. The signing tool does not enforce the sequence rule

- Severity: low. Operator error is the only way to trigger it; the result
  splits the installed base.
- Affected: `apps/qubiqoin-release/src/commands.rs:370-407` (`sign`).
- Description: "a sequence number is used once" rests on a hand-kept log.
  The tool signs a second, different manifest with a sequence number it has
  signed before, and a lower one. Wallets that accepted the first refuse the
  second for ever (same number, other hash); fresh wallets take either.
- Reproduce: `audit_a_reused_sequence_number_is_refused` in
  `tests/audit_release.rs`:

  ```text
  sequence 7 was signed twice for testnet (second: ExitStatus(ExitStatus(0))) and sequence 6 after it (third: ExitStatus(ExitStatus(0)))
  ```

- Fix: let `sign` keep an append-only log next to the public key (network,
  sequence, manifest hash) and refuse a number that is not above the last one
  unless the manifest hash is the same.

### QBQ-S-22. Specification and code disagree about what exists

- Severity: informational.
- `docs/spec/releases-and-upgrades.md:382` ("With `Automatic`, the wallet
  downloads, verifies and installs the release") and the download page ("the
  wallet's automatic update trusts it"): no committed program calls
  `Updater::download` or starts an installer, and the uncommitted wallet says
  "This wallet does not run an installer". The part of the trust chain between
  a verified file and a running program (privilege, time of check to time of
  use at launch, recovery when the new program does not start) therefore does
  not exist and could not be audited. `VerifiedFile` holds no open handle, so
  whoever writes that step must close the gap between `reverify()` and process
  creation themselves (open the file without write sharing, verify through
  that handle, start it, then close).
- Section 13: "DLLs are loaded from the system folder only" (QBQ-S-6);
  "uninstalling removes exactly the listed files" (it also removes the files
  of the embedded payload, the icon and `.new`/`.old-<digits>` siblings).
- Section 6: "30 s in total" (QBQ-S-9). Section 8: withdrawal (QBQ-S-10).
- The manifest has a platform but no product field: wallet, node and miner
  share one version line and one sequence space per network.
- There is no staged rollout: every wallet takes a release at its next check.

### QBQ-S-23. What an update check reveals

- Severity: informational.
- Affected: `crates/qubiqoin-update/src/http.rs:32`, `source.rs:98-107`.
- Each check sends the user's address, the header
  `User-Agent: qubiqoin-update/<version>` and, in the path, the network, to
  `api.github.com`, `github.com` and `updates.qubiqoin.org`. The caller decides
  how often (the uncommitted wallet: at start and every four hours, without
  jitter). A build without a release key makes no request at all (section 5).
  There is no proxy setting; `reqwest` follows the system proxy and the
  `HTTPS_PROXY` variable. Certificates are checked against the Mozilla roots
  compiled in (`webpki-roots`), not the machine's store.
- `updates.qubiqoin.org` and `api.qubiqoin.com` do not resolve today (NXDOMAIN),
  so the mirror, the second of two sources, does not exist yet. The GitHub
  namespace `qubiqoin/qubiqoin` exists.

### QBQ-S-24. Dead cache rule, HSTS scope, missing document

- Severity: informational.
- `deploy/caddy/Caddyfile:34-35`: the "hashed assets" rule matches a hash in
  the file name. The build never produces one; it appends `?v=<hash>`
  (`website/build.py:628-639`). No file of the built sites matches the rule
  (0 of 390), so no asset gets the long cache time; Cloudflare applies its own
  four hours (`Cache-Control: max-age=14400` observed on `/s/api.js` and on
  `/config.js`, for which the file asks 300 s).
- HSTS has no `includeSubDomains`, so `api.qubiqoin.com` and
  `updates.qubiqoin.org` are not covered by it.
- The header policy says `base-uri 'self'`, the `<meta>` policy `base-uri
  'none'` (`website/build.py:552-555`); the stricter one wins, the two should
  be one text.
- `deploy/caddy/Caddyfile:8` refers to `docs/operations/cloudflare-dns.md`,
  which is not in the repository.

### QBQ-S-25. `tools/dev/stage-lock.ps1`

- Severity: informational. Not run during the audit, because it writes to the
  index.
- `$ErrorActionPreference` is set to `Continue` inside the `try` and never set
  back, so a failing `git hash-object` or `git update-index` is not noticed and
  the script still prints "staged Cargo.lock for: ...".
- The first `cargo metadata` runs without `--locked` and without `--offline`:
  when the index needs a crate the working lock file lacks, cargo resolves it
  from the network at the newest matching version and the script stages that
  without anybody having built with it. The second call only confirms that the
  file cargo just wrote is consistent.
- The export goes to a fixed path, `%TEMP%\qbq-index-export`, which is removed
  recursively first.
- It stages exactly one path, `Cargo.lock`; it cannot stage another file.

### QBQ-S-26. No reproducible build, no Authenticode, dynamic C runtime

- Severity: informational.
- No document in scope claims reproducible builds, and nothing supports them:
  no `--remap-path-prefix`, no pinned build environment, `created` defaults to
  the clock. A user cannot check that a signed file was built from the tagged
  source; the signature only says the key holder published it. The toolchain is
  pinned by version, not by hash.
- The installer is not Authenticode-signed (stated in the specification), so
  SmartScreen warns and users are trained to click through a warning.
- `qubiqoin-setup.exe` and `qubiqoin-release.exe` import `VCRUNTIME140.dll`,
  which Windows does not ship: on a machine without the Visual C++ runtime the
  installer does not start (observed in the import table; not tried on a clean
  machine).

## 5. Properties checked and found to hold

| Property | Evidence |
|---|---|
| The signature is verified over the exact manifest bytes with the compiled-in key before any byte is parsed; both ML-DSA-87 and SLH-DSA-SHAKE-256s are required; release context strings differ from spend and peer contexts | `check.rs:201-206`, `pqdual.rs:243-315`; existing tests `signature_with_only_the_*_component_valid_rejected`, `the_signature_is_checked_before_the_manifest_is_parsed` (69 unit tests pass) |
| Version, network, sequence number, creation time, mandatory flag, minimum version, platform, file name, length, SHA-256 and SHA3-256 are all inside the signed bytes. There is no release channel field; pre-releases are told apart by the version | `manifest.rs:452-516` |
| One byte string, one meaning: every single-byte change of a valid manifest either fails to parse or re-encodes to exactly those bytes; truncations, extensions and the rotation magic are refused | `audit_holds_every_accepted_byte_string_is_its_own_canonical_encoding` |
| Signature malleability does not matter: the rollback record stores the hash of the manifest, not of the signature | `check.rs:222`, `state.rs` |
| A build without `release-keys/production.pub` (today's state: the file does not exist) has no trust root, accepts nothing and makes no request; the TEST key is refused on mainnet; a mainnet build fails without the key or with the test feature | `trust.rs`, `build.rs:28-40, 55-62`, `tests/default_build.rs` (2 pass), `tests/test_trust_root.rs` (3 pass with the feature) |
| No caller can supply a key: `Updater::new` takes none and `with_trust_root` is `cfg(test)` | `lib.rs:138-157` |
| Rollback: a sequence number at or below the stored one is refused even with a higher version; the record survives a restart, never goes down through `store`, and a damaged record is an error | existing tests `lower_or_equal_sequence_rejected_*`, `the_sequence_record_survives_a_restart`, `a_damaged_record_is_an_error_not_a_reset` |
| Mix-and-match: another network's manifest, and another platform's file of the same release, are refused | `wrong_network_rejected`; `audit_holds_a_file_of_another_platform_is_refused` |
| Every URL is built from constants and signed fields; nothing from the GitHub answer but tag names is used; redirects are checked hop by hop against an allow-list, never followed by the HTTP client, and a loop ends after six requests | `source.rs`, `fetch.rs:54-70`, `http.rs:33`; `audit_holds_a_redirect_loop_is_cut_off` |
| HTTPS only, rustls with compiled-in roots, no `native-tls`, no decompression features; the per-request deadline also covers the body | `http.rs:27`, `cargo tree -e features` (`rustls-tls-webpki-roots`, `blocking`, `json` only), `reqwest-0.12.28/src/async_impl/body.rs:278-295` and `response.rs:45` |
| Disk and memory are bounded: list 2 MiB, manifest 16 KiB, signature 34419 bytes, asset the signed length, each read stops one byte past the limit | `fetch.rs:79-96`, `download.rs:130-153`; existing tests `oversized_*_aborted_at_the_limit` |
| The download goes into a new directory with a 128-bit random name, created exclusively, under exactly the signed name, which is re-validated as a single plain path component (no separator, drive, stream, device name, dot tricks) | `download.rs:99-110, 132-136, 193-200`, `manifest.rs:197-223` |
| An interrupted download leaves nothing behind, the release is offered again, and a file changed after verification is caught by `reverify` | `audit_holds_an_interrupted_download_leaves_nothing_and_is_retried` |
| The library never executes anything | no `Command` in `crates/qubiqoin-update` |
| The secret never reaches standard output, standard error or an argument: `--secret` is a path or `-`; key material is held in `Zeroizing` buffers sized so they do not reallocate | `commands.rs:127-210`; `audit_holds_the_secret_never_reaches_standard_output_or_error`; existing `seed_files_are_read_strictly_and_never_echoed` |
| The secret file is created owner-only in the creating call, on Windows with a protected one-entry access list, and never over an existing file | `secure_file.rs`; existing `the_file_is_owner_only` |
| `sign` signs canonical manifests only and verifies its own signature before writing | `commands.rs:376-395`; existing `sign_refuses_what_it_should_not_sign` |
| The installer is per-user, asks for no elevation, registers no service and no autostart entry; registry strings and shortcuts quote their paths; helper programs are started by full System32 path; `cmd` gets no folder name it could interpret | `install.rs:397-398, 495-527`, `windows.rs:68-94, 196-218` |
| The payload is validated completely before the first write; hostile names are refused; nothing is written through an existing link | `extract.rs:88-143, 160-258, 310-339`; `audit_holds_hostile_payload_names_are_refused`; 34 unit tests pass |
| Install and uninstall refuse the wallet data folder, anything inside it and anything above it, also through a junction; uninstall removes listed files only and keeps other files | `install.rs:186-205`; existing `the_data_folder_is_never_a_program_folder`, `uninstall_leaves_other_files_shortcuts_and_the_data_folder_alone` |
| CI cannot leak a secret or run untrusted code with write access: trigger `pull_request` (not `pull_request_target`), `permissions: contents: read`, no `secrets.*`, no third-party action at all, GitHub-hosted runners, unauthenticated plain-git fetch of a public repository | `.github/workflows/ci.yml` |
| No git dependency and no alternative registry: 603 crates from crates.io, 16 workspace paths; `cargo deny` sources: ok | section 6 |
| The pre-push range logic fails closed for an unreadable range and scans a superset for a new branch; hooks are enabled in this clone (`core.hooksPath=.githooks`) | `.githooks/pre-push`, `tools/secret-scan.sh:40-44` |
| Content-Security-Policy without `unsafe-inline` or `unsafe-eval`, `connect-src 'self' https://api.qubiqoin.com`, `frame-ancestors 'none'` and `X-Frame-Options: DENY`, `nosniff`, `Referrer-Policy: no-referrer` on every 200 response | live headers of `/`, `/download/`, `/s/api.js`, `/config.js`, `/.well-known/security.txt` |
| The built sites contain no inline script, no inline style, no event-handler attribute, no external script, style, image, font or frame, no service worker, no `target="_blank"` without `noopener`, no `http://` link; external links go to github.com and csrc.nist.gov only | script over the 390 files in `.local/audit-site-supply` |
| One HTML sink (`setHTML`), fed only by the escaping `html` tag; `raw()` is used for constants and numeric SVG paths only | `api.js:99-119`, `charts.js:22-23, 41`, `network.js:58, 67`, `docs.js:12, 22, 131` |
| Hostile text in every field of every explorer answer is shown as text; every link stays inside the site; identifiers from the address bar are validated before any request | `audit: hostile text from the API is shown as text on every explorer view` (more than 300 tags checked), `audit: a route taken from the address bar is validated before it reaches the API` |
| No open redirect: the `www` redirect keeps the host (`location: https://qubiqoin.org/x?y=1`); the theme parameter accepts two literals; no script builds a location from data | live request; `theme-carry.js`, `site.js:33-43` |
| The mining calculator stays finite for extreme input: non-numbers, negatives and infinities are rejected, rates are capped at 1e30, amounts at 2^53-1, the Poisson loop at 100000 steps, prices must be safe integers | `calc.js:45-53, 110-118`, `calc-ui.js:22-27`, `price-state.js:40` |
| The download page lists files only from a manifest whose signature the build verified, builds links from signed fields, and marks an unverified preview in red | `build.py:138-167, 177-227`, `release.py:221-230`; local build: `release: none (no manifest)` |
| The existing suites pass with the audit files present | `cargo test --release --locked -p qubiqoin-update -p qubiqoin-release -p qubiqoin-setup`: all `ok`; `cargo clippy ... --all-targets -- -D warnings`: exit 0; `node --test "website/tests/*.test.mjs"`: 40 tests, 38 pass, 2 skipped |

## 6. Dependencies

### 6.1 Tool results

`cargo audit` 0.23.0, 1597 advisories loaded, committed `Cargo.lock`:

```text
Crate:     curve25519-dalek   Version: 4.1.3
Title:     Scalar Multiplication Arithmetic Bug in AVX-512 Backend
ID:        RUSTSEC-2026-0620  Solution: Upgrade to >=5.1.0 (patched)
Crate:     ttf-parser         Version: 0.25.1   Warning: unmaintained  ID: RUSTSEC-2026-0192
Crate:     pin-project-lite   Version: 0.2.17   Warning: yanked
error: 1 vulnerability found!
warning: 2 allowed warnings found
```

The working-tree lock file adds two warnings from the uncommitted wallet:
`proc-macro-error 1.0.4` (unmaintained, RUSTSEC-2024-0370) and `glib 0.18.5`
(unsound, RUSTSEC-2024-0429).

`cargo deny` 0.22.3, committed workspace (`--exclude qubiqoin-wallet`), with a
configuration written for this audit (`.local/audit-tools/deny.toml`: permissive
licences allowed, yanked denied, unknown sources denied); the repository has
none:

```text
advisories FAILED, bans FAILED, licenses FAILED, sources ok
```

- advisories: the same three entries as above.
- licenses: one rejection, `epaint_default_fonts 0.29.1`,
  `(MIT OR Apache-2.0) AND OFL-1.1 AND LicenseRef-UFL-1.0`.
- bans: 13 "wildcard" errors, all for workspace path dependencies without a
  version (not a risk for unpublished crates), and 39 duplicate-version
  warnings.
- sources: ok.

Reachability of RUSTSEC-2026-0620 was not established (section 7).

### 6.2 Review of the lock file

- 619 packages in the working-tree lock file, 484 in the build closure of the
  committed workspace, 404 in the closure of the three crates in scope (all
  target platforms). On `x86_64-pc-windows-msvc`: 183 for `qubiqoin-update`, 98
  for `qubiqoin-release`, 169 for `qubiqoin-setup`.
- Sources: crates.io only. No git dependency, no path outside the workspace.
- Native code: `ring 0.17.14` (C and assembly, built with `cc`), `opencl-sys`
  (links the system OpenCL library, miner only). No OpenSSL, no `aws-lc`, no
  bindgen. TLS is `rustls 0.23.48` with `ring` and `webpki-roots 1.0.12`.
- Build scripts: 76 crates in the closure of the three crates have one. None
  of the direct dependencies' build scripts is known to fetch from the network;
  they were not read one by one. The project's own two (`qubiqoin-update`,
  `qubiqoin-setup`) read local files only.
- Duplicates: 40 crates in more than one version, among them `rand` (0.8, 0.9,
  0.10), `rand_core` (three), `getrandom` (three), `windows-sys` (five),
  `syn` (2 and 3), `thiserror` (1 and 2), `base64` (two).
- Surprising for an installer: `eframe` brings a windowing and OpenGL stack
  (169 crates) into the one program users run before anything is verified by
  them.

### 6.3 Direct dependencies of the committed workspace

| Name | Version | Licence | Used by | Why it is there |
|---|---|---|---|---|
| anyhow | 1.0.105 | MIT OR Apache-2.0 | release, setup, qubiqoind | error context in programs |
| argon2 | 0.5.3 | MIT OR Apache-2.0 | crypto | wallet password key derivation |
| axum | 0.8.9 | MIT | qubiqoind, walletd | HTTP API server |
| bip39 | 2.2.2 | CC0-1.0 | wallet-core | recovery phrase |
| blake3 | 1.8.7 | CC0-1.0 OR Apache-2.0 OR Apache-2.0 WITH LLVM-exception | crypto, pow | hashing |
| chacha20poly1305 | 0.10.1 | Apache-2.0 OR MIT | crypto, p2p | authenticated encryption |
| clap | 4.6.7 | MIT OR Apache-2.0 | release, miner, qubiqoind, wallet-cli, walletd | command line |
| cudarc | 0.19.10 | MIT OR Apache-2.0 | pow | CUDA mining |
| eframe | 0.29.1 | MIT OR Apache-2.0 | setup | the setup window (embeds fonts under OFL-1.1 and UFL-1.0) |
| fips203 | 0.4.3 | MIT OR Apache-2.0 | crypto, p2p | ML-KEM |
| fips204 | 0.4.6 | MIT OR Apache-2.0 | crypto | ML-DSA-87, half of every release signature |
| fips205 | 0.4.1 | MIT OR Apache-2.0 | crypto | SLH-DSA-SHAKE-256s, the other half |
| hex | 0.4.3 | MIT OR Apache-2.0 | update, release, most crates | key files, hashes, state record |
| igd-next | 0.18.0 | MIT | qubiqoind | UPnP port mapping |
| mslnk | 0.1.8 | MIT | setup (Windows) | writes the shortcuts |
| netdev | 0.48.1 | MIT | qubiqoind | network interfaces |
| num_cpus | 1.17.0 | MIT OR Apache-2.0 | miner, pow | thread count |
| opencl3 | 0.12.4 | Apache-2.0 | pow | OpenCL mining |
| parking_lot | 0.12.5 | MIT OR Apache-2.0 | p2p, pow, qubiqoind, store | locks |
| png | 0.17.16 | MIT OR Apache-2.0 | setup | decodes the window icon |
| proptest | 1.12.0 | MIT OR Apache-2.0 | core, p2p (tests) | property tests |
| rand | 0.8.8 | MIT OR Apache-2.0 | light, miner, p2p, qubiqoind | randomness |
| rand_core | 0.6.4 | MIT OR Apache-2.0 | update, release, crypto, others | `OsRng`: key generation, download folder name |
| rayon | 1.12.0 | MIT OR Apache-2.0 | core, pow, qubiqoind, store, wallet-core | parallelism |
| redb | 2.6.4 | MIT OR Apache-2.0 | store | database |
| reqwest | 0.12.28 | MIT OR Apache-2.0 | update, client, miner, walletd | the HTTPS transport (`blocking`, `rustls-tls`) |
| rpassword | 7.5.5 | Apache-2.0 | wallet-cli | password prompt without echo |
| serde | 1.0.229 | MIT OR Apache-2.0 | many | serialisation |
| serde_json | 1.0.154 | MIT OR Apache-2.0 | update, many | reads the GitHub release list |
| sha2 | 0.10.9 | MIT OR Apache-2.0 | update, crypto | SHA-256 of assets |
| sha3 | 0.10.9 | MIT OR Apache-2.0 | update, crypto, store | SHA3-256 of assets, manifests and keys |
| tempfile | 3.27.0 | MIT OR Apache-2.0 | tests | temporary directories |
| thiserror | 2.0.21 | MIT OR Apache-2.0 | update, setup, many | error types |
| tokio | 1.54.1 | MIT | p2p, qubiqoind, walletd | async runtime |
| tower-http | 0.6.11 | MIT | qubiqoind | HTTP middleware |
| tracing | 0.1.44 | MIT | p2p, pow, qubiqoind, store, walletd | logging |
| tracing-subscriber | 0.3.23 | MIT | qubiqoind, walletd | logging |
| windows-sys | 0.61.2 | MIT OR Apache-2.0 | release (Windows) | creates the secret file with its access list |
| winreg | 0.52.0 | MIT | setup (Windows) | uninstall entry, shell folders |
| winresource | 0.1.34 | MIT | setup (build) | icon and version resource |
| x25519-dalek | 2.0.1 | BSD-3-Clause | crypto, p2p | key exchange; brings `curve25519-dalek 4.1.3` |
| zeroize | 1.9.1 | Apache-2.0 OR MIT | release, crypto, p2p, wallets | wipes key material |
| zip | 9.9.0 | MIT | setup | reads the embedded payload (`deflate` only; `extract` is never called) |

## 7. Unproven suspicions

Not demonstrated; each needs the check named with it.

1. `FileSequenceStore::store` (`state.rs:165-205`) loads, compares and renames
   without a lock. Two processes that share a data folder (wallet and node)
   could interleave so that a lower sequence number replaces a higher one; two
   threads of one process share the temporary name `update-state.tmp-<pid>` and
   could leave a damaged record, which stops every later check. Needs a stress
   test with two writers.
2. Reachability of RUSTSEC-2026-0620: `curve25519-dalek` is used through
   `x25519-dalek` for the P2P key exchange. Whether the AVX-512 backend is
   compiled and selected on the release target was not checked.
3. The Cloudflare TLS mode in effect (Flexible, Full or Full strict) and
   whether the origin's port 80 is reachable from outside. Needs the zone
   settings or a request to the origin, which was out of bounds.
4. The Caddy version on the host. Ubuntu 24.04's package is old and in
   `universe`; whether it carries the fixes of later releases was not checked.
5. `trust.rs:83` returns no trust root when the embedded key does not parse,
   and `build.rs` checks only its length and first byte. If a key of the right
   length can fail `KeyBundle::from_bytes`, a mainnet build would ship with
   updates silently off. Needs a look at `fips204`/`fips205` key parsing.
6. GitHub source window: the list request asks for the five newest releases
   and takes at most three candidates (`source.rs:35, 37`). If five or more
   newer releases lack the wallet's network manifest (testnet-only releases,
   releases of another product), the mainnet release is no longer found on
   GitHub and only the mirror, which does not exist yet, could deliver it.
7. On Windows an elevated process may create files owned by the Administrators
   group; the access list of the secret file names "owner rights", so every
   administrator would then be able to read it.
8. `stage-lock.ps1` removes `%TEMP%\qbq-index-export` recursively; if that
   path were a junction, Windows PowerShell 5.1 may delete the target's
   contents.
9. In the setup window, the uninstaller schedules its own deletion two seconds
   after `uninstall` returns, while the window is still open, so the delete
   probably fails and the program stays behind.
10. Whether the people who can publish to `qubiqoin/qubiqoin` on GitHub, and the
    protections on that repository, match the trust the updater and the
    download page place in it.

## 8. Tests added

| File | Enabled (pass) | Ignored or skipped (fail today) |
|---|---|---|
| `crates/qubiqoin-update/tests/audit_supply_chain.rs` (needs `--features test-trust-root`) | 3 | 4: QBQ-S-3, -9, -10, -11 |
| `crates/qubiqoin-update/tests/audit_manifest.rs` | 2 | 1: QBQ-S-12 |
| `apps/qubiqoin-release/tests/audit_release.rs` | 1 | 2: QBQ-S-2, -21 |
| `apps/qubiqoin-setup/tests/audit_installer.rs` | 1 | 2: QBQ-S-8, -13 |
| `website/tests/audit_api_robustness.test.mjs` | 2 | 2: QBQ-S-15 |
| `website/tests/audit_release_parity.py` | 1 | 1: QBQ-S-17 |

Commands and the result lines observed:

```text
cargo test --release --locked -p qubiqoin-update --features test-trust-root --test audit_supply_chain --test audit_manifest
  test result: ok. 2 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out     (audit_manifest)
  test result: ok. 3 passed; 0 failed; 4 ignored; 0 measured; 0 filtered out     (audit_supply_chain)
cargo test --release --locked -p qubiqoin-release --test audit_release
  test result: ok. 1 passed; 0 failed; 2 ignored; 0 measured; 0 filtered out
cargo test --release --locked -p qubiqoin-setup --test audit_installer audit_
  test result: ok. 1 passed; 0 failed; 2 ignored; 0 measured; 23 filtered out

the same commands followed by  -- --include-ignored
  test result: FAILED. 2 passed; 1 failed; 0 ignored      (audit_manifest)
  test result: FAILED. 3 passed; 4 failed; 0 ignored      (audit_supply_chain)
  test result: FAILED. 1 passed; 2 failed; 0 ignored      (audit_release)
  test result: FAILED. 1 passed; 2 failed; 0 ignored; 0 measured; 23 filtered out   (audit_installer)

node --test website/tests/audit_api_robustness.test.mjs
  # tests 4   # pass 2   # fail 0   # skipped 2
QBQ_AUDIT_DEFECTS=1 node --test website/tests/audit_api_robustness.test.mjs
  # tests 4   # pass 2   # fail 2   # skipped 0

python -m unittest discover -s website/tests -p "audit_*.py"
  Ran 2 tests    OK (skipped=1)
QBQ_AUDIT_DEFECTS=1 python -m unittest discover -s website/tests -p "audit_*.py"
  Ran 2 tests    FAILED (failures=1)
```

Notes for whoever runs them:

- The website results are for the committed files (see section 1). In the
  working tree as it was when the audit ended, `explorer.js` could not be
  loaded at all.
- `audit_installer.rs` compiles the installer's `install` and `extract`
  modules into the test with `#[path]`, because the installer has no library.
  Without the filter `audit_` their 23 unit tests run a second time there
  (24 passed, 2 ignored). Everything it does stays inside a temporary folder.
- `audit_supply_chain.rs` compiles to nothing without the feature, like
  `test_trust_root.rs` (QBQ-S-16).

## 9. Resolution

Added on 2026-12-04 by the release engineer, after the audit, and updated on
2026-12-05 (manifest format 3 with product and channel, freshness on the
first check, no network in TEST builds, the wallet under `deny.toml`).
Sections 1 to 8 above are the auditor's text and are unchanged. Nothing here
has been reviewed by the auditor.

Status words: **fixed** means the code or file was changed and a test or a
run shows it; **already fixed** means the owner changed it before this work
and it was checked here; **partly fixed** and **open** say what is left;
**accepted** means nothing was changed and the residual risk is written
down; **not in scope** means the files belong to another engineer.

What was and was not run. The Rust changes were built and tested on Windows
11 with Rust 1.98.0 (commands and result lines in 9.4). The shell scripts
were syntax-checked and their new checks exercised in Git's shell on
Windows; **none of the server scripts was run on a server**. The `Caddyfile`
was run in a local container (Caddy 2.6.2). **The CI workflow was not run on
GitHub.** The installer was never run in a mode that installs: its logic was
tested against temporary folders, and the built developer installer was
started with `--help` only.

### 9.1 Findings

| Id | Status | What changed | Files | Tests |
|---|---|---|---|---|
| QBQ-S-1 | already fixed (redirect); open (preload) | Checked the owner's change: on port 80 the origin answers 301 to HTTPS, except for a request that carries `Cf-Visitor: {"scheme":"https"}` (run in a local container, table in `cloudflare-dns.md` section 1). Still open from the finding's text: HSTS has no `includeSubDomains; preload`, so a first visit over `http://` on a hostile network can still be answered by the attacker before any redirect. Not added in passing because it commits every subdomain and is slow to undo; steps written down | `docs/operations/cloudflare-dns.md` (new), comment in `deploy/caddy/Caddyfile` | local container run |
| QBQ-S-2 | fixed | `keygen` writes the seed encrypted: Argon2id (1 GiB, 3 passes, 4 lanes) then XChaCha20-Poly1305, header authenticated. Passphrase typed on the terminal without echo, twice, at least 16 characters; no option, environment variable or pipe for a production key. Buffers zeroised. `keygen` refuses existing files before asking anything. `--secret -` kept for an offline source. The old plain file is not read. New `check-key` for verifying backups | `apps/qubiqoin-release/src/keyfile.rs`, `passphrase.rs` (new), `commands.rs`, `cli.rs`, `Cargo.toml`; spec section 14; `key-ceremony.md` | `audit_the_secret_key_file_is_not_the_bare_seed` (enabled); `keyfile::tests::*` (6); `commands::tests::a_production_key_is_encrypted_under_the_typed_passphrase`, `keygen_refuses_weak_or_mistyped_passphrases_and_existing_files`; `cli.rs`: `a_production_key_takes_its_passphrase_from_a_terminal_only` |
| QBQ-S-3 | fixed | Manifest format 3 carries a signed `lifetime` (1 hour to 90 days, default 30 days) and signed `product` and `channel` bytes; the updater refuses a manifest at or after `created + lifetime`, judged at `max(clock, newest issue time seen)`. `Updater::freshness()` reports `Stale`, with a warning text, when no current manifest was obtained for 7 days or the newest one seen has expired, also on the very first check (before 2026-12-05 a first check that saw only an expired manifest gave `Unknown`, and the wallet then showed "This is the newest release"). The wallet shows the warning in place of "up to date" | `crates/qubiqoin-update/src/manifest.rs`, `check.rs`, `clock.rs` (new), `state.rs`, `lib.rs`; spec sections 3, 7, 9 | `audit_a_manifest_from_1970_is_not_accepted` (enabled); `tests_keys.rs`: `an_expired_manifest_is_refused`, `the_lifetime_is_signed_and_bounded`, `a_clock_that_was_set_back_does_not_revive_an_expired_manifest`, `freshness_follows_what_the_checks_obtain`, `a_frozen_source_makes_the_wallet_stale_when_its_manifest_expires`, `freshness_survives_a_restart_and_is_not_known_without_a_key`, `a_first_check_that_sees_only_an_expired_manifest_is_stale`; `manifest::tests::product_and_channel_are_signed_and_bound_to_the_version` |
| QBQ-S-4 | open | Not fixed: it needs the Cloudflare dashboard and root on the host. The steps (origin certificate, "Full (strict)", Authenticated Origin Pulls, port 80 closed, 443 for Cloudflare's ranges only) are written down, and the Caddy snippet for them was validated on Caddy 2.6.2. Residual risk until done: whoever is between Cloudflare and the origin, or reaches the origin directly, can change the download page with its checksums and fingerprints for every visitor. **Do before launch** | `docs/operations/cloudflare-dns.md` section 3 | `caddy validate` of the snippet |
| QBQ-S-5 | fixed (rotation, revocation); accepted (no threshold) | A second, offline root key whose only use is to sign key records that replace or revoke the release key. The updater verifies a record with the compiled-in root key, follows the highest epoch above its own, stores it, starts a new sequence line, and refuses the earlier release key from then on. Tool commands `rotate`, `revoke`, `verify-key-record`. Residual: one root key, one holder; a wallet that is kept from receiving the record keeps trusting the old key; a stolen root key is not recoverable | `crates/qubiqoin-update/src/rotation.rs` (new), `trust.rs`, `check.rs`, `source.rs`, `state.rs`, `build.rs`; `apps/qubiqoin-release/src/commands.rs`, `signlog.rs`; spec sections 1, 2, 12, 13 | `tests_keys.rs`: `rotation_replaces_the_release_key`, `revocation_stops_every_update_until_a_new_key_is_named`, `an_old_key_record_is_ignored` (replay), `a_key_record_not_signed_by_the_root_key_is_refused`, and 9 more; `rotation::tests::*` (4); `trust::tests::a_production_trust_root_is_all_or_nothing`; `test_trust_root.rs`: `expiry_and_key_rotation_through_the_public_api`; `cli.rs`: `rotate_revoke_and_verify_key_record` |
| QBQ-S-6 | fixed | The installer is linked with `/DEPENDENTLOADFLAG:0x800`; a build with a payload must use the static C runtime or the build fails. The auditor's reproduction was repeated on the new developer build: with a file planted as `dwmapi.dll`, `uxtheme.dll`, `opengl32.dll` or `VCRUNTIME140.dll` next to it, `--help` exits 0 | `apps/qubiqoin-setup/build.rs`, `src/windows.rs` | `tests/loader.rs` (2, reads the PE file); manual reproduction |
| QBQ-S-7 | fixed | Scanner reads bytes (`grep -a`, `git --text`) and again with NUL bytes removed (UTF-16); patterns for the encrypted key file, the bare 256-digit seed and a 24-word phrase; range mode uses `git log -m`; CI scans every commit of a push or pull request. Hooks stay opt-in per clone and `--no-verify` still skips them: accepted, CI is the backstop | `tools/secret-scan.sh`, `tools/secret-scan-test.sh` (new), `.githooks/pre-push`, `.github/workflows/ci.yml` | `tools/secret-scan-test.sh`: 50 cases pass; tree scan and whole-history scan of this repository: clean |
| QBQ-S-8 | fixed; accepted (no health check) | An upgrade stages every file as `<name>.new`, flushed, then switches under a journal; a failure before the switch changes nothing, a failure during it is undone at once, a switch that was cut off is undone by the next run. Residual: the new wallet is not started and checked before the old version is discarded | `apps/qubiqoin-setup/src/install.rs`; spec section 15 | `audit_a_failed_upgrade_leaves_the_previous_version_intact` (enabled); `install::tests`: `a_failure_before_the_switch_changes_nothing`, `a_failure_during_the_switch_is_undone_at_once`, `a_switch_that_was_cut_off_is_undone_by_the_next_run`, `a_journal_cannot_point_out_of_the_install_folder`, 4 more |
| QBQ-S-27 | partly fixed | `02-build-env.sh` refuses to run on a host with a web server or a node, and `rustup-init` is pinned by version and SHA-256. A separate build machine is the operator's to provide; builds are not reproducible (QBQ-S-26). Script not run | `deploy/server/02-build-env.sh`; `release-signing.md` section 2 | `bash -n` only |
| QBQ-S-9 | fixed | One deadline per fetch; each hop is granted what is left | `crates/qubiqoin-update/src/fetch.rs` | `fetch::tests::every_hop_is_granted_only_what_is_left_of_one_deadline`, `a_chain_that_uses_up_the_deadline_is_cut_off`. The auditor's test stays ignored: see 9.2 |
| QBQ-S-10 | fixed | The highest sequence number seen under a valid signature is stored whether or not the manifest is usable; only it can be accepted. A `beta` manifest is not part of a stable wallet's line and does not withdraw its stable release (without this, publishing a pre-release would have left every stable wallet that had not yet updated stuck, while reporting `Fresh`). The tool warns when a manifest drops a platform that the last manifest of the same channel had | `check.rs`, `state.rs`, `signlog.rs` | `audit_a_seen_higher_sequence_withdraws_the_older_manifest` (enabled); `a_seen_sequence_withdraws_everything_below_it`, `a_beta_manifest_never_withdraws_a_stable_release`, `two_manifests_with_one_sequence_number_never_both` |
| QBQ-S-11 | fixed | `download` removes earlier download directories first; `remove_old_downloads` is public | `download.rs` | `audit_repeated_downloads_do_not_accumulate` (enabled); `earlier_downloads_are_removed_and_nothing_else` |
| QBQ-S-12 | fixed | The version must be a delimited part of the name. `website/release.py` still has the substring rule (not in scope) | `manifest.rs` | `audit_an_asset_name_of_another_version_is_refused` (enabled); `the_version_is_a_delimited_part_of_the_name` |
| QBQ-S-13 | fixed | Uninstall and the leftover sweep apply the same link check as install | `install.rs` | `audit_uninstall_does_not_delete_through_a_junction` (enabled); `uninstall_never_deletes_or_sweeps_through_a_link` |
| QBQ-S-14 | fixed | Headers are a snippet, imported in `handle_errors` too | `deploy/caddy/Caddyfile` | local container: the 404 answer carries all headers |
| QBQ-S-15 | not in scope | `website/` belongs to the web engineer | | |
| QBQ-S-16 | fixed (not run on GitHub) | New job `dependencies` (`cargo deny`, `cargo audit`, crate list); every job fetches `$GITHUB_SHA` and compares; new step with `--features test-trust-root`; history scan | `.github/workflows/ci.yml`, `deny.toml`, `.cargo/audit.toml` | tools run locally, 9.3 |
| QBQ-S-17 | not in scope; **now broken** | `website/release.py` still accepts manifest format 1 only (`r.u16() != 1`, checked 2026-12-05). Format 3 adds `product` and `channel` after `network` and `lifetime` after `created`, so that parser refuses every manifest this tool writes and the download page can list no release. The web engineer has to follow spec section 3 (191-byte example there) | | |
| QBQ-S-18 | partly fixed | Generated table of the 336 crates linked into the programs of the workspace, the desktop wallet included, and how to regenerate it; the four fonts the installer embeds, with their licence texts. Not done: putting the notices into the payload (packaging, not in scope) | `docs/third-party-licenses.md`, `docs/third-party/installer-fonts/` (new), `tools/dev/third-party-crates.py` (new) | `third-party-crates.py --check` |
| QBQ-S-19 | partly fixed; accepted (root SSH) | Forwarding off, `unattended-upgrades` installed and checked. Root login by key from any address stays: changing it needs an administrator account and known addresses first. Script not run | `deploy/server/01-harden.sh` | `bash -n` only |
| QBQ-S-20 | fixed (not run on a server) | Members that are not files or directories are refused before and after unpacking; the exit trap no longer deletes the new site; `reload` instead of `restart`. The swap is still two renames | `deploy/server/03-web.sh` | the archive check against three crafted archives (a symbolic link and a hard link are refused) |
| QBQ-S-21 | fixed | Signing log next to the key; a sequence number or epoch not above the last is refused, the same manifest again is allowed | `apps/qubiqoin-release/src/signlog.rs` (new), `commands.rs` | `audit_a_reused_sequence_number_is_refused` (enabled); `signlog::tests::*` (5); `sign_keeps_the_signing_log_and_obeys_it` |
| QBQ-S-22 | fixed (documents, `hold`, product and channel); accepted (no staged rollout) | `VerifiedFile::hold()` verifies through an open handle that forbids writing, renaming and deleting on Windows; the wallet starts the installer while it holds it and checks the download location first. The manifest now has signed `product` (1 `wallet`, the only one; any other value is refused at parse time) and `channel` (1 `stable`, 2 `beta`, bound to the version) bytes, so the signature covers network, product, channel, version, platform, file name, length and both hashes. The specification was rewritten to what the code does | `download.rs`, `manifest.rs`, `check.rs`; `docs/spec/releases-and-upgrades.md` | `a_held_file_cannot_be_changed_until_it_is_released`; `product_and_channel_are_signed_and_bound_to_the_version`; `prerelease_rules`; wallet `install::tests::with_the_test_key::*` |
| QBQ-S-23 | accepted | Nothing changed for production builds. `updates.qubiqoin.org` must exist before the first release, or GitHub is the only source (on 2026-12-05 the name still does not resolve). A build with `test-trust-root` now cannot create the HTTPS transport and so sends no request at all; before, the wallet's integration tests with that feature asked `api.github.com` for the release list | `cloudflare-dns.md` section 5; `crates/qubiqoin-update/src/http.rs` | `http::tests::plain_http_is_refused_by_the_real_transport` (both builds) |
| QBQ-S-24 | fixed (cache rule, `base-uri`, missing document); open (HSTS scope) | Cache rule matches `?v=`; header policy says `base-uri 'none'` like the pages | `Caddyfile`, `cloudflare-dns.md` | local container |
| QBQ-S-25 | fixed | Every step checked, `--offline`, new random directory, nothing staged that is not in the working lock file; `-Check` | `tools/dev/stage-lock.ps1` | run with `-Check` |
| QBQ-S-26 | partly fixed; accepted | Static C runtime enforced for a shipped installer. No reproducible build, no Authenticode; `qubiqoin-release.exe` keeps the dynamic runtime (an operator's tool) | `apps/qubiqoin-setup/build.rs` | `tests/loader.rs` |

Unproven suspicions (section 7): 1 fixed (lock file, unique temporary name;
`state::tests::concurrent_writers_never_take_the_record_back_or_damage_it`).
2 answered in 9.3. 5 open, low: a key file that passes the build script and
fails `KeyBundle::from_bytes` still gives a build without a trust root; the
test `the_build_matches_the_key_file` fails then, and the key ceremony runs
it. 6 written down as a limit (spec section 16). 8 fixed with QBQ-S-25. 3,
4, 7, 9 and 10 were not looked at.

### 9.2 Auditor's tests

All tests that were marked `#[ignore = "QBQ-S-n"]` in the three crates are
enabled and pass with their assertions unchanged, except one. Fixtures were
changed where a fix made it necessary, and each file says so at its top: the
`Manifest` literals gained `lifetime`; `audit_supply_chain.rs` issues its
manifests one hour before the clock instead of at the constant 1800000000
(with that constant and a lifetime these tests would start to fail on
2027-02-14, when such a manifest expires); `audit_release.rs`
makes its keys with `--test-only` and feeds a public passphrase on standard
input.

`audit_redirect_hops_share_one_deadline` (QBQ-S-9) stays ignored. It adds up
the time *granted* to each hop and expects the sum to be at most 30 s. With
one deadline, each hop is granted what is left at that moment; the in-memory
transport answers at once, so six hops are each granted nearly 30 s and the
sum is nearly 180 s, although the fetch cannot take longer than 30 s. It also
expects 7 requests; there are 8 now (one for a key record). The property is
tested with a transport that takes time to answer.

### 9.3 Dependencies

- **`curve25519-dalek` 4.1.3, RUSTSEC-2026-0620: not reachable; not
  upgraded.** In 4.0.0 to 4.1.3 the AVX-512 backend exists only under
  `cfg(nightly)`, which the crate's build script sets for a nightly compiler;
  the toolchain is pinned to stable 1.98.0. Its only user is `x25519-dalek`
  (`qubiqoin-crypto/src/kem.rs`, `qubiqoin-p2p/src/session.rs`), and the
  advisory states that the x-only multiplication of `x25519-dalek` is not
  affected. `cargo update -p curve25519-dalek` changes nothing: the fix is
  5.1.0, which needs `x25519-dalek` 3. That was tried: `qubiqoin-crypto` does
  not compile with 3.0.0 (`StaticSecret` no longer implements `Zeroize`). The
  crate is outside this work's scope, so the attempt was reverted. Ignored in
  `deny.toml` and `.cargo/audit.toml` with this reason. Open for the owner of
  `qubiqoin-crypto`.
- **`pin-project-lite` 0.2.17 (yanked): upgraded** to 0.2.19 with
  `cargo update -p pin-project-lite`; nothing else moved.
- **`ttf-parser` 0.25.1 (unmaintained): cannot be upgraded**, there is no
  maintained release. It is in the installer only and parses only the four
  fonts compiled into it. Ignored with this reason.
- The lock file also gained three edges for `qubiqoin-release` (`argon2`,
  `chacha20poly1305`, `rpassword`; all three were in the lock file already).
- After the changes, on the committed workspace with the pruned lock file
  (495 packages): `cargo deny --locked check`: `advisories ok, bans ok,
  licenses ok, sources ok` (25 duplicate-version and 13 path-wildcard
  warnings). `cargo audit --deny warnings`: exit 0. Without the two ignores,
  `cargo audit` reports exactly those two.
- 2026-12-05, the working tree with the desktop wallet (619 packages): the
  wallet's two warnings (`proc-macro-error` 1.0.4 unmaintained,
  RUSTSEC-2024-0370; `glib` 0.18.5 unsound, RUSTSEC-2024-0429) and the one
  MPL-2.0 crate cargo-deny sees (`option-ext` 0.2.0) are all in the Linux
  GTK stack of `wry`/`tao`. The wallet depends on `wry` and `tao` for
  Windows only; `cargo tree -i <crate>` for x86_64-pc-windows-msvc and for
  x86_64-unknown-linux-gnu prints nothing for any of the three, and
  `third-party-crates.py` does not list them: they are compiled into no
  program. cargo-deny sees two of them because it joins the edges of both
  targets; cargo-audit reads every lock file entry. Each is answered in
  `deny.toml` / `.cargo/audit.toml` with that reason (the MPL-2.0 exception
  is for that one crate). Results: `cargo deny --locked check`:
  `advisories ok, bans ok, licenses ok, sources ok`; `cargo audit --deny
  warnings`: exit 0 (619 crate dependencies scanned);
  `third-party-crates.py --check`: matches.

### 9.4 Commands and result lines

```text
cargo fmt -p qubiqoin-update -p qubiqoin-release -p qubiqoin-setup --check                      exit 0
cargo clippy --release --locked -p qubiqoin-update -p qubiqoin-release -p qubiqoin-setup
      --all-targets -- -D warnings                                                              exit 0
cargo clippy --release --locked -p qubiqoin-update --features test-trust-root
      --all-targets -- -D warnings                                                              exit 0
cargo build --release --locked --workspace   (with the uncommitted wallet)                      exit 0
cargo check --release --locked -p qubiqoin-wallet --all-targets [--features test-trust-root]    exit 0

Run of 2026-12-05 (target directory .local\sfix-target, -j 6):

cargo test --release --locked -p qubiqoin-update -p qubiqoin-release -p qubiqoin-setup
  qubiqoin-release  unit              test result: ok. 27 passed; 0 failed; 0 ignored
  qubiqoin-release  audit_release     test result: ok. 3 passed; 0 failed; 0 ignored
  qubiqoin-release  cli               test result: ok. 15 passed; 0 failed; 0 ignored
  qubiqoin-setup    unit              test result: ok. 44 passed; 0 failed; 0 ignored
  qubiqoin-setup    audit_installer   test result: ok. 35 passed; 0 failed; 0 ignored
  qubiqoin-setup    cli               test result: ok. 4 passed; 0 failed; 0 ignored
  qubiqoin-setup    loader            test result: ok. 2 passed; 0 failed; 0 ignored
  qubiqoin-update   unit              test result: ok. 114 passed; 0 failed; 0 ignored
  qubiqoin-update   audit_manifest    test result: ok. 3 passed; 0 failed; 0 ignored
  qubiqoin-update   default_build     test result: ok. 2 passed; 0 failed; 0 ignored
  qubiqoin-update   doc               test result: ok. 1 passed; 0 failed; 0 ignored

cargo test --release --locked -p qubiqoin-update --features test-trust-root
  unit                                test result: ok. 114 passed; 0 failed; 0 ignored
  audit_manifest                      test result: ok. 3 passed; 0 failed; 0 ignored
  audit_supply_chain                  test result: ok. 6 passed; 0 failed; 1 ignored
  test_trust_root                     test result: ok. 4 passed; 0 failed; 0 ignored
  doc                                 test result: ok. 1 passed; 0 failed; 0 ignored

cargo test --release --locked -p qubiqoin-wallet
  lib                                 test result: ok. 84 passed; 0 failed; 0 ignored
  server                              test result: ok. 10 passed; 0 failed; 0 ignored
cargo test --release --locked -p qubiqoin-wallet --features test-trust-root
  lib                                 test result: ok. 88 passed; 0 failed; 0 ignored
  server                              test result: ok. 9 passed; 0 failed; 0 ignored
```

One earlier run of `server` failed `the_api_needs_the_session_token_in_its_header`
and the next passed: the test builds a wrong token from the first 63
characters of the real one and `0`, which is the real token whenever that
ends in `0` (1 run in 16). A test defect of the wallet, not of the update
path; left to the wallet engineer. The whole workspace's tests were not run.

### 9.5 What other code has to follow

- `fuzz/harness` builds `Manifest { .. }` literals without `lifetime` and no
  longer compiles (it is not a workspace member and was not touched). Product
  and channel are not struct fields (they follow from the version and are
  checked at parse time), so `lifetime` is the only field it lacks; its
  corpus files of format 1 or 2 are now refused as `UnsupportedFormat`.
- `website/release.py`: see QBQ-S-17 above. `website/docs/releases/release-key.md`
  still calls the release key "one privileged key".
- The desktop wallet compiles unchanged against format 3 and already uses
  `lifetime`, `hold()` and `freshness()`. One line of it was changed:
  `apps/qubiqoin-wallet/tests/server.rs`, the test
  `updates_are_said_to_be_unavailable_in_a_build_without_a_release_key` is
  `#[cfg(not(feature = "test-trust-root"))]`, like the unit test of the same
  property, because a build with that feature has a (TEST) release key.
- Public API of `qubiqoin-update` added on 2026-12-05, all additive: `Product`,
  `Channel` (`of`, `followed_by`, `id`, `from_id`, `as_str`),
  `Manifest::product()`, `Manifest::channel()`, `ManifestError::{UnknownProduct,
  UnknownChannel, ChannelMismatch}`, `FORMAT_VERSION = 3`. Changed behaviour:
  `Freshness::fresh_until` is the expiry of the newest manifest seen (it was
  `None` until a current one arrived); `HttpTransport::new()` returns an error
  in a `test-trust-root` build.
