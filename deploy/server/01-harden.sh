#!/usr/bin/env bash
# QUBIQOIN seed host: baseline hardening. Idempotent. Contains no secrets.
#
# - SSH: key-only authentication, root login by key only, no forwarding.
# - Firewall: default deny inbound; SSH allowed with rate limiting.
#   Service ports (80/443, P2P) are opened by the deploy step that
#   actually starts those services, not here.
# - Security updates of the distribution are installed automatically.
#
# Not done here, and why (audit finding QBQ-S-19): administration is still
# by root over SSH from any address. Replacing root with a named
# administrator and limiting SSH to known addresses needs that account and
# those addresses to exist first, and a mistake locks the operator out of a
# machine nobody else can reach. It is a manual step for the operator.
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
AllowTcpForwarding no
AllowAgentForwarding no
PermitTunnel no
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

# Security updates: installed without anybody logging in. The reboot a new
# kernel needs is not automatic (the host runs a seed node); the operator
# reboots when /var/run/reboot-required appears, which is printed below.
export DEBIAN_FRONTEND=noninteractive
if ! dpkg -s unattended-upgrades >/dev/null 2>&1; then
  apt-get update -qq
  apt-get install -y -qq --no-install-recommends unattended-upgrades >/dev/null
fi
cat > /etc/apt/apt.conf.d/20auto-upgrades <<'EOF'
// Managed by QUBIQOIN deploy/server/01-harden.sh
APT::Periodic::Update-Package-Lists "1";
APT::Periodic::Unattended-Upgrade "1";
EOF
systemctl enable --now unattended-upgrades >/dev/null 2>&1 || true

echo "--- sshd effective"
sshd -T | grep -E '^(passwordauthentication|kbdinteractiveauthentication|permitrootlogin|pubkeyauthentication|allowtcpforwarding|allowagentforwarding) '
echo "--- automatic security updates"
if apt-config dump | grep -q 'APT::Periodic::Unattended-Upgrade "1"' \
  && systemctl is-enabled unattended-upgrades >/dev/null 2>&1; then
  echo "unattended-upgrades: enabled"
else
  echo "unattended-upgrades: NOT enabled" >&2
  exit 1
fi
if [ -e /var/run/reboot-required ]; then
  echo "a reboot is required to finish an update"
fi
echo "--- ufw"
ufw status verbose | sed -n '1,12p'
exit 0
