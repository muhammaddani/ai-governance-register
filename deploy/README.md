# Deploy the Rust backend

This deployment runs one Axum process behind Caddy on a dedicated Linux host. Caddy terminates HTTPS and forwards the configured host name to the loopback listener. Register AI stores accounts, cases, and audit revisions in `/var/lib/register-ai/register.redb`. Use a persistent local filesystem, such as a Linux filesystem on an Azure managed disk. Keep one server process per database file.

The GitHub Pages demo is deployed independently from the same repository. It uses synthetic browser data and does not connect to the deployed backend.

## Install

Build the native Linux executable with `cargo build --locked --release`. Install Caddy on a dedicated Ubuntu machine, configure a DNS name that points to that host, and allow TCP 80 and 443 for certificate issuance and HTTPS. The Axum port stays on loopback. The install script checks the executable digest before installing it.

```sh
sudo bash deploy/install-linux.sh /tmp/register-ai SHA256 https://register.example.com
```

Use `/health` to confirm readiness and version. The configured HTTPS origin controls accepted hosts, browser mutation origins, and the `Secure` session cookie. Keep the Caddy site name and `AI_REGISTER_ORIGIN` in sync. Sessions are held in memory and end when the process restarts.

## Provision distinct accounts

Choose independent credentials for a requester, reviewer, and auditor. Supply one password via stdin from a protected local source. For account changes, stop the service first so its process releases the database file. Replace the placeholder variables with values provided by your secret manager and keep shell command tracing disabled.

```sh
sudo systemctl stop register-ai
printf '%s\n' "$REQUESTER_PASSWORD" | sudo -u register-ai env AI_REGISTER_DB=/var/lib/register-ai/register.redb /usr/local/bin/register-ai add-user ops-requester requester 'Operations' --password-stdin
printf '%s\n' "$REVIEWER_PASSWORD" | sudo -u register-ai env AI_REGISTER_DB=/var/lib/register-ai/register.redb /usr/local/bin/register-ai add-user risk-reviewer reviewer 'Risk Review' --password-stdin
printf '%s\n' "$AUDITOR_PASSWORD" | sudo -u register-ai env AI_REGISTER_DB=/var/lib/register-ai/register.redb /usr/local/bin/register-ai add-user internal-auditor auditor 'Internal Audit' --password-stdin
sudo systemctl start register-ai
```

Use `set-password <username> --password-stdin` with the same database path to rotate a credential while the server is stopped. Copy the redb file or snapshot the disk while the service is stopped for a consistent offline backup. Store backups outside the VM and protect them as application data.

## Login limits

After five failed logins within 15 minutes, the server answers further logins for that account with status 429 until 15 minutes after the first failure, even if the password is correct. Open sessions keep working. Anyone who knows a username can therefore keep that account from logging in. Restarting the service clears the counts, and it also ends all sessions. The limit is per account, so restrict access by network or add a per-address limit in front of Caddy if the server is reachable from the internet.

## Verify over HTTPS

`scripts/verify_hosted.py` reads three distinct account credentials from stdin as JSON keyed by `requester`, `reviewer`, and `auditor`. Each account has `name` and `password` fields. Use synthetic test accounts and cases. The script exercises mandatory evidence, conflicting decisions, role restrictions, audit export, and replay. It emits the case number and a digest of the audit export. After restarting the service, rerun it with `--case` and `--sha256` to verify the same audit record without changing it.
