#!/usr/bin/env bash
set -euo pipefail

# For a dedicated Ubuntu host with Caddy installed. The HTTPS origin must
# already resolve to this host. Keep existing users and cases during upgrades.
if [[ $EUID -ne 0 || $# -ne 3 ]]; then
    echo 'Usage: sudo bash deploy/install-linux.sh <linux-binary> <sha256> <https://host>' >&2
    exit 2
fi

binary=$1
expected=$2
origin=$3
if [[ ! $expected =~ ^[a-fA-F0-9]{64}$ || ! $origin =~ ^https://[a-zA-Z0-9.-]+$ ]]; then
    echo 'Supply a SHA-256 digest and a HTTPS origin without a path or port.' >&2
    exit 2
fi
command -v caddy >/dev/null
actual=$(sha256sum -- "$binary")
if [[ ${actual%% *} != ${expected,,} ]]; then
    echo 'Binary checksum mismatch.' >&2
    exit 1
fi

deployment=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
if ! getent passwd register-ai >/dev/null; then
    useradd --system --user-group --home-dir /var/lib/register-ai --shell /usr/sbin/nologin register-ai
fi
install -d -m 0750 -o register-ai -g register-ai /var/lib/register-ai
install -d -m 0755 /etc/register-ai /etc/systemd/system/caddy.service.d
printf 'AI_REGISTER_ORIGIN=%s\n' "$origin" > /etc/register-ai/server.env
printf '[Service]\nEnvironmentFile=/etc/register-ai/server.env\n' > /etc/systemd/system/caddy.service.d/register-ai.conf

staging=$(mktemp /usr/local/bin/.register-ai.XXXXXX)
trap 'rm -f -- "$staging"' EXIT
install -m 0755 -- "$binary" "$staging"
mv -f -- "$staging" /usr/local/bin/register-ai
install -m 0644 -- "$deployment/register-ai.service" /etc/systemd/system/register-ai.service
install -m 0644 -- "$deployment/Caddyfile" /etc/caddy/Caddyfile
AI_REGISTER_ORIGIN="$origin" caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile
systemctl daemon-reload
systemctl enable register-ai caddy
systemctl restart register-ai caddy
