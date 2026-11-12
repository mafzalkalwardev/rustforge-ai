# Security Policy

## Supported versions

| Version | Supported |
| ------- | --------- |
| 0.1.x   | Yes       |

## Reporting a vulnerability

Please **do not** open a public issue for security problems.

Report privately through GitHub's vulnerability reporting for this repository
("Security" tab -> "Report a vulnerability"), or by opening a private
security advisory. Include:

- a description of the issue and the impact you believe it has,
- the steps to reproduce,
- the affected version, model configuration and deployment topology.

You can expect an acknowledgement within 72 hours and a status update within
seven days.

## Threat model in scope

rustforge-ai is designed to run on a private network. The relevant boundaries
are:

- **Network exposure.** The gateway refuses to bind a publicly routable address
  unless `RF_ALLOW_PUBLIC_BIND=true` is set explicitly. The deployment script
  additionally restricts the listening port to the Tailscale range
  `100.64.0.0/10` with ufw.
- **Authentication.** Every `/v1` route requires `Authorization: Bearer
  <RF_API_TOKEN>`; tokens are compared in constant time. `/healthz` is
  intentionally unauthenticated and must not leak secrets.
- **Host hardening.** The server runs as the unprivileged `rustforge` user with
  a hardened systemd sandbox and a 640-mode environment file.
- **Secrets at rest.** `.env`, `*.db`, the model directory and
  `API Keys.txt` are excluded by `.gitignore` and must never be committed.

Please treat the bearer token, the social platform tokens and the GitHub token
as secrets. Rotate them immediately if they are ever exposed.
