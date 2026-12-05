# Cloudflare and the web origin

The two sites, `qubiqoin.com` and `qubiqoin.org`, are served by one origin
(Caddy, `deploy/caddy/Caddyfile`, installed by `deploy/server/03-web.sh`)
behind Cloudflare. This document says how the zone is set, what is still
open from the supply-chain audit of 2026-12-04
(`docs/audit/2026-12-04-supply-chain.md`, findings QBQ-S-1 and QBQ-S-4), and
the steps that close it. It contains no secret: no token, no key, no origin
address.

The zone settings cannot be read from the repository. What is said here
about them is what the owner reported on the date given; whoever changes a
setting changes this document in the same change.

## 1. State on 2026-12-04

| Setting | Value | Source |
|---|---|---|
| Proxy | Both domains and their `www` names are proxied | owner |
| Always Use HTTPS | On | owner |
| Minimum TLS version | 1.2 | owner |
| SSL/TLS encryption mode | **Full** (not strict) | owner |
| Origin certificate | Caddy's internal authority (`tls internal`), which Cloudflare does not verify | `Caddyfile` |
| Authenticated Origin Pulls | Off | `Caddyfile` has no `client_auth` |
| Origin ports | 80 and 443 open to every address | `03-web.sh` |
| HSTS | `max-age=31536000`, no `includeSubDomains`, no `preload` | `Caddyfile` |

What the origin does with plain HTTP, checked on 2026-12-04 by running the
`Caddyfile` in a local container (Caddy 2.6.2, the version of Ubuntu 24.04):

| Request to port 80 | Answer |
|---|---|
| without a `Cf-Visitor` header | 301 to `https://<host><path>` |
| with `Cf-Visitor: {"scheme":"https"}` | 200, the page |
| with `Cf-Visitor: {"scheme":"http"}` | 301 |
| `www` host | 301 to the bare domain over HTTPS |

The second row exists for Cloudflare's "Flexible" mode, in which Cloudflare
reaches the origin over plain HTTP for a visitor who used HTTPS. The header
is not proof of anything: any client that reaches the origin directly can
send it and is then served over plain HTTP. That harms only that client, but
the row is unnecessary in "Full" mode and goes away with section 3.

## 2. What is still open

**From QBQ-S-1 (plain HTTP).** The redirect is in place at the edge and at
the origin. It protects a visitor on an honest network. It does not protect
a first-time visitor on a hostile one: the attacker answers the plain HTTP
request before it reaches Cloudflare and never sends the redirect. Only
HSTS preloading closes that, because then the browser does not make the
plain request at all. Until both domains are on the preload list, the
scenario of the finding (a typed address or an `http://` link on a hostile
network, a rewritten download page) is still possible for a browser that
has not been on the site before. Section 4.

**QBQ-S-4 (the hop from Cloudflare to the origin).** In "Full" mode
Cloudflare encrypts the connection to the origin and accepts any
certificate. Whoever is on the path between Cloudflare and the host, or can
make Cloudflare connect elsewhere, can stand in for the origin and change
what every visitor receives, while every visitor's browser shows a valid
certificate. The origin also answers anybody directly on both ports, so
Cloudflare can be bypassed by whoever knows the address, and the address of
a seed host is public. Section 3. This must be done before launch: the
download page carries the checksums and the key fingerprints.

## 3. Authenticate the origin (closes QBQ-S-4)

Needs access to the Cloudflare dashboard and root on the host. Do it in this
order; the site stays up throughout.

1. **Origin certificate.** Dashboard: SSL/TLS, Origin Server, Create
   Certificate. Hostnames: `qubiqoin.com`, `*.qubiqoin.com`, `qubiqoin.org`,
   `*.qubiqoin.org`. Save the certificate as `/etc/caddy/origin/cert.pem` and
   the private key as `/etc/caddy/origin/key.pem` on the host
   (`chown caddy:caddy`, `chmod 600` for the key, directory `chmod 700`). The
   private key is shown once and is a secret: it is never put into the
   repository, into a chat or into this document.
2. **Origin pull certificate authority.** Download Cloudflare's
   "Authenticated Origin Pulls" CA certificate from Cloudflare's
   documentation and save it as
   `/etc/caddy/origin/cloudflare-origin-pull-ca.pem`. It is public.
3. **Caddyfile.** Replace every `tls internal` line by an import of this
   snippet, and add the snippet once:

   ```text
   (origin_tls) {
   	tls /etc/caddy/origin/cert.pem /etc/caddy/origin/key.pem {
   		client_auth {
   			mode require_and_verify
   			trusted_ca_cert_file /etc/caddy/origin/cloudflare-origin-pull-ca.pem
   		}
   	}
   }
   ```

   This form was checked with `caddy validate` on Caddy 2.6.2 and on the
   current Caddy 2 (which accepts it and says that `trust_pool` is the newer
   name). `03-web.sh` validates the file on the host before it replaces the
   running one.
4. **Zone.** Set the encryption mode to **Full (strict)**. Turn
   **Authenticated Origin Pulls** on (SSL/TLS, Origin Server). Check both
   sites in a browser.
5. **Plain HTTP at the origin.** With "Full (strict)" Cloudflare never uses
   port 80 of the origin. Remove the `http://` addresses from the four site
   blocks and the `(https_only)` snippet with its `Cf-Visitor` exception from
   the `Caddyfile`, remove `auto_https disable_redirects`, remove the three
   `http` lines from the self-check of `03-web.sh`, and delete the firewall
   rule for port 80 (`ufw delete allow 80/tcp`).
6. **Port 443 for Cloudflare only.** Replace the rule that opens 443 to
   everybody by one rule per address range of Cloudflare. The ranges are
   published at `https://www.cloudflare.com/ips-v4` and
   `https://www.cloudflare.com/ips-v6`; they change rarely, so repeat this
   when Cloudflare announces a change:

   ```sh
   ufw delete allow 443/tcp
   for range in $(curl --proto '=https' --tlsv1.2 -sSf https://www.cloudflare.com/ips-v4) \
                $(curl --proto '=https' --tlsv1.2 -sSf https://www.cloudflare.com/ips-v6); do
     ufw allow proto tcp from "$range" to any port 443 comment 'web via cloudflare'
   done
   ufw status numbered
   ```

   Read the list before you run the loop: it must be a few dozen address
   ranges and nothing else.
7. **Check from outside**, from a machine that is not the host: a request to
   the origin's address on port 443 with the right host name must fail (no
   client certificate, or no route at all), a request to port 80 must fail,
   and both sites must load through their names.
8. Update the table of section 1.

With client authentication on, a direct visitor can no longer get an answer
from the origin, so the local self-check of `03-web.sh` over HTTPS has to
present a client certificate or be limited to `caddy validate` and the
listening sockets. Change the script in the same change as step 3.

## 4. HSTS preloading (closes the rest of QBQ-S-1)

The header becomes

```text
Strict-Transport-Security "max-age=31536000; includeSubDomains; preload"
```

in the `(security_headers)` snippet of the `Caddyfile`, and both domains are
submitted at `https://hstspreload.org`.

Before you do this, be sure of two things, because it is slow to undo
(removal from the list takes months to reach browsers):

- **Every** name under both domains that a browser will ever open speaks
  HTTPS with a valid certificate, now and in future: `www`, `api.qubiqoin.com`,
  `updates.qubiqoin.org`, anything added later. `includeSubDomains` makes a
  browser refuse plain HTTP for all of them. Names that are not for
  browsers (the P2P seed) are not affected.
- The header is sent by Cloudflare's answer as well as by the origin's.
  Cloudflare can add its own HSTS header (SSL/TLS, Edge Certificates); the
  two must say the same.

Steps: change the header, deploy, check the header on both domains and on
the `www` names, submit both domains, and note the date here. The word
`preload` in the header is a statement of consent: once it is there, anybody
can submit the domain, so do not add it before you mean it.

## 5. Other observations of the audit about the sites

- The error pages now carry the same security headers as every other answer
  (QBQ-S-14), checked in the local container.
- The cache rule for assets matches what the build produces (a version in
  the query, `?v=<hash>`): such a URL is immutable for a year, pages for five
  minutes (QBQ-S-24). Cloudflare applies its own browser cache time on top;
  set "Browser Cache TTL" to "Respect Existing Headers" so that the origin's
  values are the ones visitors get.
- `api.qubiqoin.com` and `updates.qubiqoin.org` do not resolve yet. The
  wallet's second update source is `updates.qubiqoin.org`; until it exists,
  GitHub is the only source (QBQ-S-23). Create it before the first release,
  proxied and with the settings of this document.
