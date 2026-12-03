#!/usr/bin/env bash
# QUBIQOIN seed host: baseline hardening. Idempotent. Contains no secrets.
#
# - SSH: key-only authentication, root login by key only.
# - Firewall: default deny inbound; SSH allowed with rate limiting.
#   Service ports (80/443, P2P) are opened by the deploy step that
#   actually starts those services, not here.
#
# Run as root:  bash 01-harden.sh
# Precondition: a working SSH key is already in /root/.ssh/authorized_keys.
set -euo pipefail

if [ "$(id -u)" -ne 0 ]; then
  echo "must run as root" >&2
  exit 1
fi

if ! grep -q . /root/.ssh/authorized_keys 2>/dev/null; then
  echo "refusing: no authorized SSH key present; would lock out the operator" >&2
  exit 1
fi

# sshd uses the first value it reads for each keyword, and drop-ins are read
# in lexical order, so a 00- prefix wins over the cloud image defaults.
dropin=/etc/ssh/sshd_config.d/00-qubiqoin.conf
cat > "$dropin" <<'EOF'
# Managed by QUBIQOIN deploy/server/01-harden.sh
PasswordAuthentication no
KbdInteractiveAuthentication no
PermitRootLogin prohibit-password
PubkeyAuthentication yes
MaxAuthTries 4
LoginGraceTime 30
X11Forwarding no
EOF
chmod 600 "$dropin"

# Validate before reloading so a bad config never takes sshd down.
if ! sshd -t; then
  rm -f "$dropin"
  echo "sshd config validation failed; drop-in removed, nothing reloaded" >&2
  exit 1
fi
systemctl reload ssh

# No "ufw reset" here: re-running this script must not drop the service
# ports that later deploy steps open.
ufw default deny incoming >/dev/null
ufw default allow outgoing >/dev/null
ufw limit 22/tcp comment 'ssh' >/dev/null
ufw --force enable >/dev/null

echo "--- sshd effective"
sshd -T | grep -E '^(passwordauthentication|kbdinteractiveauthentication|permitrootlogin|pubkeyauthentication) '
echo "--- ufw"
ufw status verbose | sed -n '1,12p'
exit 0
