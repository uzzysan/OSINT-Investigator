# Developer environment: osint.uzzy.cloud

How the dev environment is built and deployed, who approves what, and where
the case data lives. Nothing here merges or deploys anything by itself —
every deployment is a manual dispatch behind an approval gate.

## The pipeline in one picture

```mermaid
flowchart LR
    A[Human dispatches<br/>Deploy dev with a SHA] --> B[build job:<br/>web dist + cargo in Docker]
    B --> C[GHCR image<br/>:dev and :sha-SHA]
    C --> D[dev environment:<br/>required reviewer approves]
    D --> E[forced command:<br/>sudo /opt/osint/deploy-internal.sh]
    E --> F[health: /api/v1/health<br/>must be a plain 200]
    F -->|unhealthy| G[rollback inside<br/>deploy-internal.sh]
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
branch's head SHA. The image is tagged `:dev` **and** `:sha-<SHA>`, and
carries the revision in `org.opencontainers.image.revision` — a running
container can always be matched to the commit that built it. Never deploy
an unreviewed SHA; that discipline is human, not mechanical.

## The server contract (for Skynet)

The SSH accounts (`deploy-osomapi`, `deploy-osint`, port 22) run one
**forced command** each — `sudo /opt/<app>/deploy-internal.sh` — with no
shell, no port forwarding. The workflow is built for exactly that: it
pushes the image to GHCR, fires one empty SSH session, and checks health
from outside. **No files are transferred over SSH**; the server pulls what
it needs from GHCR.

What Skynet provisions on the server:

- Docker + the compose plugin; GHCR is public-read for this image (or a
  `docker login` for the deploy user).
- `/opt/osint/compose.yaml` matching [`deploy/compose.yaml`](deploy/compose.yaml):
  image `ghcr.io/uzzysan/osint-investigator:dev`, published on
  **127.0.0.1:8787** only, data under `/opt/osint/data`, config from
  `/opt/osint/.env`.
- `/opt/osint/.env` with at least `VESICA_AUTH_MODE=token` and
  `VESICA_API_TOKEN=<openssl rand -hex 32>` — created server-side, never
  shipped through chat or CI. The token is what machines using the API
  present; Authelia's session gate is the second lock, not a substitute.
- `/opt/osint/deploy-internal.sh` behaving like the reviewed reference
  [`deploy/deploy-internal.reference.sh`](deploy/deploy-internal.reference.sh):
  stop service → cold backup of `/opt/osint/data` (keep 14) →
  `compose pull && up -d && ps` → 30 s health loop → **rollback to the
  previous image id** and the last 50 log lines if health never turns 200.
- Authelia edge rules for `osint.uzzy.cloud` (see below).

## Machine access and the Authelia gate

The edge proxy (Authelia at `auth.uzzy.cloud`) currently fronts **every**
path of both domains: a request without a session gets a 302 to the login
page. Human users work through the session; machines must not and will not
be sent through it. The app fits behind this cleanly because Vesica
enforces its **own** bearer token on the API (`VESICA_AUTH_MODE=token`) —
the session gate and the application token are two locks for two
different doors, and neither bypasses the other:

- `/api/v1/health` — ask Skynet for a **bypass rule for this one path**
  (and optionally `/api/v1/ready`), so machines can verify liveness. The
  deploy workflow requires a plain 200 from it; until the rule exists,
  deployments report `unverified` rather than healthy.
- `/api/v1/*` — either a bypass (Vesica's bearer token is then the only
  machine lock — it is required on every other route) or a per-service
  Authelia credential. The decision is Skynet's/user's; the bypass for
  health only is the minimum for the deployment pipeline to report truth.
- The SPA (`/`, `/assets/…`) stays behind the session gate.

## Case data protection

- The service publishes on loopback only; TLS termination and the session
  gate live in Skynet's edge proxy.
- Case data exists only on the server under `/opt/osint/data`, plus the
  pre-deploy cold backups. GitHub never sees case data — CI artifacts are
  container images (code, embedded frontend, no data).
- The audit log is append-only inside the application regardless of
  deployment (every mutation writes its audit row in the same
  transaction).

## Status of this environment (honesty section)

- **Verified from outside (2026-12-16)**: DNS `osint.uzzy.cloud` →
  `217.182.74.51`; HTTPS answers `302 → auth.uzzy.cloud` on every path
  including `/api/v1/health` — the Authelia gate is live, and nothing
  behind it has been checked yet. **The nginx/Authelia stub is not the
  application**; "deployed" will only be said after `/api/v1/health`
  returns a plain 200 with a Vesica JSON body.
- The image build itself was exercised locally (`docker build`) on the
  same commit this document ships in; the first real deployment is gated
  on: server contract above, repository secrets (`DEPLOY_SSH_HOST`,
  `DEPLOY_SSH_USER`, `DEPLOY_SSH_KEY`), the protected `dev` environment,
  and the Authelia health bypass.
- The earlier SSH-script design (systemd unit, server-side script shipped
  over SSH) was replaced by this compose contract when the forced-command
  constraint landed; `scripts/deploy-dev.sh` and its sandbox test were
  removed as obsolete rather than kept half-alive.
