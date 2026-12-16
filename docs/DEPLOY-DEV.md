# Developer environment: osint.uzzy.cloud

How the dev environment is built and deployed, who approves what, and where
the case data lives. Nothing in this document merges or deploys anything by
itself — every deployment is a manual dispatch behind an approval gate.

## The pipeline in one picture

```mermaid
flowchart LR
    A[Human dispatches<br/>Deploy dev with a SHA] --> B[build job:<br/>web dist -> cargo release]
    B --> C[artifact:<br/>vesica + VERIFIED_SHA]
    C --> D[dev environment:<br/>required reviewer approves]
    D --> E[SSH to the server:<br/>backup -> install -> restart -> health]
    E -->|healthy| F[osint.uzzy.cloud runs the SHA]
    E -->|unhealthy| G[automatic rollback<br/>to the previous binary]
```

Two approval gates, on purpose:

1. **The dispatch is deliberate.** The workflow is `workflow_dispatch` only
   — no push, no PR merge ever deploys.
2. **The `dev` environment is protected.** Configure it once (Settings →
   Environments → `dev` → Required reviewers → the owner). Every
   deployment then waits for an explicit approval in the Actions UI before
   the `deploy` job starts.

## Promotion by approved SHA

The workflow takes a **full commit SHA** as its only input. Deploying the
head of a reviewed PR branch therefore needs no merge: dispatch with the
branch's head SHA, the build job checks that commit out, embeds the built
frontend into the release binary (`rust-embed` bakes `web/dist` at compile
time, so the web build runs first), and stamps the SHA into
`/opt/vesica-dev/VERIFIED_SHA` on the server — a running instance can
always be matched to the commit that built it. Never deploy an unreviewed
SHA; that discipline is human, not mechanical.

## What the operator adds (once)

GitHub **repository secrets** (Settings → Secrets and variables → Actions):

| Secret | What it is | How to make it |
| --- | --- | --- |
| `DEPLOY_SSH_HOST` | `osint.uzzy.cloud` | as given |
| `DEPLOY_SSH_USER` | the server's deploy user | Skynet provisions it |
| `DEPLOY_SSH_KEY` | the **private** key of that user, authorized on the server | `ssh-keygen -t ed25519` |
| `DEPLOY_SSH_PORT` | SSH port if not 22 | optional |
| `VESICA_API_TOKEN` | the dev bearer token the service requires | `openssl rand -hex 32` |

The key pair is generated for this deployment; the public half goes into
the deploy user's `authorized_keys`, ideally restricted:

```
restrict,command="" ssh-ed25519 AAAA... vesica-dev-deploy@github-actions
```

## What the server needs (the contract for Skynet)

- Debian/Ubuntu x86_64 with **systemd**; a `deploy` SSH user (no sudo
  needed — the script writes only `/opt/vesica-dev`, `/var/lib/vesica-dev`
  and `/etc/systemd/system/vesica-dev.service`, so the user needs either
  write rights to those paths or passwordless sudo limited to them).
- TLS termination on `osint.uzzy.cloud` → `127.0.0.1:8787` (the service
  binds loopback only; the bearer token is the second lock, not the first).
- Outbound nothing; inbound nothing but SSH for deploys and 443 for users.

The deploy script (`scripts/deploy-dev.sh`, run server-side) then does,
per deployment:

1. creates the `vesica` system user and the directory layout
   (`/var/lib/vesica-dev` `0750`, owned by it),
2. **stops the service and takes a cold backup** of
   `vesica.sqlite` (+ `-wal`/`-shm`) into `$DATA_DIR/backups`, keeping the
   fourteen newest,
3. installs the uploaded binary beside the previous one
   (`vesica.prev` is kept for rollback),
4. on **first provisioning only**, writes `/opt/vesica-dev/.env`
   (`VESICA_AUTH_MODE=token`, the token, loopback bind, data paths) with
   `0600`; an existing configuration is never rewritten — rotating the
   token is operator work on the server,
5. installs the hardened systemd unit (`ProtectSystem=strict`,
   `NoNewPrivileges`, `PrivateTmp`, no home, only `$DATA_DIR` writable)
   and restarts the service,
6. health-checks `GET /api/v1/health` for up to 30 s; **a failing check
   rolls the binary back** and re-checks before giving up, and the job
   fails with the last 50 journal lines.

## Case data protection

- The service binds `127.0.0.1` and answers only with a bearer token
  (`VESICA_AUTH_MODE=token`); TLS and any IP allow-listing live in the
  reverse proxy Skynet runs.
- Case data exists only on the server, under `/var/lib/vesica-dev`
  (`0750`, `vesica` user), plus the pre-deploy backups beside it. Nothing
  is uploaded from the server, and GitHub never sees case data — the
  artifacts are binaries, not data.
- The audit log is append-only inside the application regardless of
  deployment (every mutation writes its audit row in the same
  transaction).

## Tested / not tested (honesty section)

- `scripts/deploy-dev.test.sh` runs the deploy script end-to-end four
  times in a sandbox (fake `systemctl`/`curl`/`install`): first deploy
  with provisioning and backup, redeploy leaving operator config alone,
  failing health check rolling back, and a single health flap absorbed by
  the retry loop. All four pass.
- What the sandbox cannot test: real SSH, real systemd and TLS — the
  first real deployment proves those, and that is why the reviewer
  approval gate exists before the first one happens.
