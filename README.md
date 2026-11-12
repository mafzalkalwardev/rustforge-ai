# rustforge-ai

**Self-hosted Rust AI engine and autonomous agent server.**

`rustforge-ai` replaces paid AI subscriptions with a private, zero-cost inference stack that runs on an
Oracle Cloud Free Tier ARM64 node and is reached from a Windows laptop over Tailscale.

```
[Windows 11 ThinkPad T15]                       [Oracle Free VPS - ARM64 / 24 GB RAM]
  |-- Cursor / OpenCode / VS Code  --Tailscale-> |-- Rust Axum API Gateway (:11434)
  |-- rf-cli (local cargo runner)  <-SSE/JSON---  |-- Dual-model GGUF engine (llama.cpp, NEON)
                                                 |     |-- Model A: Qwen2.5-Coder-3B (fast autocomplete)
                                                 |     `-- Model B: Qwen3-Coder-14B (deep code and agents)
                                                 |-- MCP connector and tool engine
                                                 |     |-- web_search (self-hosted SearXNG)
                                                 |     |-- social_post (X, LinkedIn, Telegram)
                                                 |     |-- generate_image (free external endpoint)
                                                 |     `-- github_ops (issues, branches, commits, PRs)
                                                 `-- SQLite WAL memory and cron scheduler
```

---

## Repository layout

| Path                     | Contents                                                             |
| ------------------------ | -------------------------------------------------------------------- |
| `server/`                | Axum gateway, model router, tool engine, SQLite memory, scheduler     |
| `server/migrations/`     | Embedded SQL migrations, applied automatically on start-up           |
| `cli/`                   | `rf-cli` - tree-sitter slicer, `cargo check` repair loop, chat client |
| `deploy/`                | systemd units for the gateway and the llama.cpp backend                |
| `deploy_oracle.sh`       | One-shot provisioning script for Ubuntu 24.04 on ARM64                 |
| `PRD.md`                 | The product requirements document this implementation follows          |

## Requirements coverage

| Requirement | Implementation |
| ----------- | -------------- |
| **FR-1** OpenAI-compatible gateway with SSE | `POST /v1/chat/completions` and `GET /v1/models` in `server/src/routes/`. Streaming frames are re-framed by `routes/chat.rs` so every event carries exactly one complete JSON payload. |
| **FR-1** Smart model routing | `server/src/routing.rs` routes prompts below `RF_FAST_MAX_PROMPT_TOKENS` (default 512) to the 3B model and everything larger - including tool-using agent traffic - to the 14B model. Explicit `model` values and `tags` override the heuristic. |
| **FR-2** tree-sitter slicing and repair loop | `cli/src/slicer.rs` extracts individual items with `tree-sitter-rust`; `cli/src/cargo_check.rs` runs `cargo check --message-format=json` and keeps only errors; `cli/src/repair.rs` loops up to five times, splicing the corrected item back into the file. |
| **FR-3** MCP tools | `server/src/mcp/` implements a JSON-RPC 2.0 MCP client with HTTP and stdio transports; `server/src/tools/` provides `web_search`, `social_post`, `generate_image` and `github_ops`. Tools are exposed as OpenAI function schemas on `GET /v1/tools`. |
| **FR-4** Persistent memory and security | `server/src/db/` stores conversations, scheduled posts, code embeddings and tool audit logs in SQLite (WAL). The gateway refuses to bind a public address and requires a bearer token on every `/v1` route. |
| **NFR** RAM budget | The gateway is capped at 1 GB and llama.cpp at 14 GB by the systemd units, keeping the node below the 18 GB ceiling. |
| **NFR** Client footprint | `rf-cli` links only `reqwest`, `clap` and `tree-sitter`; no heavyweight framework, no local model. |
| **NFR** Uptime | Both units use `Restart=always` with `RestartSec`, and the gateway shuts down gracefully on `SIGTERM`. |

## Quick start

### Prerequisites

* Rust 1.85 or newer (`rustup`)
* SQLite is bundled with `sqlx`, no system package required
* `cargo` on `PATH` for the repair loop

### Build and test

```bash
cargo check --workspace      # zero errors, zero warnings
cargo build --release --workspace
```

### Run the gateway locally

```bash
cp .env.example .env
# edit .env and set RF_API_TOKEN to a long random string
cargo run -p rustforge-server
```

The gateway then answers on `http://127.0.0.1:11434`:

```bash
TOKEN=$(grep RF_API_TOKEN .env | cut -d= -f2)

curl -s http://127.0.0.1:11434/healthz | jq

curl -s http://127.0.0.1:11434/v1/models \
  -H "Authorization: Bearer $TOKEN" | jq

curl -s http://127.0.0.1:11434/v1/chat/completions \
  -H "Authorization: Bearer $TOKEN" \
  -H "Content-Type: application/json" \
  -d '{"model":"fast","messages":[{"role":"user","content":"write a rust hello world"}]}' | jq
```

### Point an OpenAI client at it

Any client that speaks the OpenAI protocol works out of the box (Cursor, OpenCode, Cline, Open WebUI):

```json
{
  "base_url": "http://100.64.1.2:11434/v1",
  "api_key": "<RF_API_TOKEN>",
  "model": "fast"
}
```

## `rf-cli` usage

```bash
# chat through the gateway
rf-cli chat "explain this error" --server http://100.64.1.2:11434 --token "$TOKEN"

# streaming answer
rf-cli chat "write a parser" --stream

# extract a single function (token saving)
rf-cli slice src/main.rs --symbol main

# extract everything that is a struct
rf-cli slice src/models.rs --kind struct_item --json

# compile the project and let the model repair the errors (max 5 iterations)
rf-cli check --project . --file src/main.rs

# dry run: report what would be patched
rf-cli check --project . --dry-run

# diagnostics
rf-cli doctor
rf-cli models
```

Configuration is read from the environment (`RF_SERVER_URL`, `RF_API_TOKEN`, `RF_MODEL`) and can be
overridden per invocation with `--server`, `--token` and `--model`.

### How the repair loop saves tokens

1. `cargo check --message-format=json` runs locally; warnings are dropped, only errors survive.
2. The failing item is located with tree-sitter, so only that function or struct is sent.
3. The model answers with the corrected item in a single fenced block.
4. The patch is validated by re-parsing the whole file with tree-sitter before it is written.
5. The loop repeats, at most five times.

## HTTP API

| Method | Path | Description |
| ------ | ---- | ----------- |
| `POST` | `/v1/chat/completions` | OpenAI compatible completion, SSE when `stream` is true |
| `GET`  | `/v1/models` | Model catalogue with the RustForge routing metadata |
| `GET`  | `/v1/tools` | Tool descriptors and their JSON schemas |
| `POST` | `/v1/tools/{name}` | Invoke a tool directly, for example `web_search` |
| `GET`  | `/v1/sessions/{id}/messages` | Stored conversation history |
| `GET`  | `/v1/scheduled-posts` | Queued social posts |
| `GET`  | `/healthz` | Liveness, database and upstream status (no auth) |

Every `/v1` route requires `Authorization: Bearer <RF_API_TOKEN>`.

## Deployment on Oracle Cloud Free Tier (Ubuntu 24.04, ARM64)

```bash
git clone https://github.com/mafzalkalwardev/rustforge-ai.git
cd rustforge-ai
sudo ./deploy_oracle.sh \
    --bind 100.64.0.1:11434 \
    --model-url https://huggingface.co/.../qwen3-coder-14b-q4_k_m.gguf \
    --fast-model-url https://huggingface.co/.../qwen2.5-coder-3b-q4_k_m.gguf
```

The script installs the Rust toolchain, builds the gateway, installs llama.cpp with ARM NEON support,
downloads the GGUF models, writes `/etc/rustforge/rustforge.env` with a generated API token, installs
the systemd units, starts SearXNG through Docker and restricts port 11434 to the Tailscale range
`100.64.0.0/10`.

Useful follow-up commands:

```bash
sudo systemctl status rustforge-server
sudo journalctl -u rustforge-server -f
sudo systemctl restart rustforge-server
```

### Manual Tailscale setup

```bash
curl -fsSL https://tailscale.com/install.sh | sh
sudo tailscale up --advertise-routes=100.64.0.1/32
```

## Security notes

* The gateway **refuses to start** when `RF_BIND_ADDR` points at a publicly routable address; set
  `RF_ALLOW_PUBLIC_BIND=true` only when another layer protects it.
* Tokens are compared in constant time.
* `.env`, `*.db` and the model directory are excluded by `.gitignore`; never commit real secrets.
* The gateway runs as the unprivileged `rustforge` system user with a hardened systemd sandbox.

## License

MIT - see [LICENSE](LICENSE).
