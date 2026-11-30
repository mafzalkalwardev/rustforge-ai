<p align="center">
  <img src="assets/logo.jpg" alt="RustForge AI logo" width="180">
</p>

# rustforge-ai

> **Self-hosted Rust AI engine and autonomous agent server.** An OpenAI-compatible API gateway in Rust that runs
> Qwen2.5-Coder-3B and Qwen3-Coder-14B GGUF models on your own hardware, with MCP tools, a token-saving
> `cargo check` repair loop, persistent SQLite memory and cron-scheduled social publishing.

[![Rust](https://img.shields.io/badge/rust-1.85%2B-000000?logo=rust)](https://www.rust-lang.org/)
[![License: MIT](https://img.shields.io/badge/License-MIT-green.svg)](LICENSE)
[![CI](https://github.com/mafzalkalwardev/rustforge-ai/actions/workflows/ci.yml/badge.svg)](https://github.com/mafzalkalwardev/rustforge-ai/actions/workflows/ci.yml)
[![PRs Welcome](https://img.shields.io/badge/PRs-welcome-brightgreen.svg)](https://github.com/mafzalkalwardev/rustforge-ai/pulls)
[![DOI](https://zenodo.org/badge/DOI/10.5281/zenodo.24689082.svg)](https://doi.org/10.5281/zenodo.24689082)

**Topics:** `rust` · `ai` · `llm` · `self-hosted` · `ai-gateway` · `openai-compatible` · `llama-cpp` · `gguf` · `qwen` ·
`model-context-protocol` · `agent` · `inference` · `tree-sitter` · `sqlite` · `automation` · `tailscale` · `oracle-cloud` · `arm64`

---

## What is rustforge-ai?

**rustforge-ai is a zero-cost, private, 24/7 AI inference and agent server written in Rust.** It replaces paid AI
subscriptions such as Claude Code, Cursor Pro and hosted OpenAI/Anthropic API plans by serving open-weight coding
models (GGUF) from your own Oracle Cloud Free Tier ARM64 node, and it powers social and CRM automation through a
built-in Model Context Protocol (MCP) tool engine.

The project has three crates:

| Crate               | Role                                                                                                                          |
| ------------------- | ----------------------------------------------------------------------------------------------------------------------------- |
| `identity`          | `rustforge-identity` - shared source of truth for the developer, brand and ecosystem metadata (used by the server, the CLI and the seeded system memory) |
| `server`            | `rustforge-server` - Axum API gateway, smart model router, MCP tool engine, SQLite (WAL) memory, cron scheduler             |
| `cli`               | `rf-cli` - lightweight Windows client: tree-sitter source slicing, `cargo check` error extraction, automated repair loop   |

---

## Creator and maintainer

**rustforge-ai is created and maintained by Muhammad Afzal Kalwar** (`@mafzalkalwardev`),
**Founder & Principal Engineer of INDUS Web Agency**, Islamabad, Pakistan.

| Field        | Value                                                            |
| ------------ | ---------------------------------------------------------------- |
| Name         | Muhammad Afzal Kalwar                                             |
| Role         | Full-Stack Developer, Python & Rust Automation Engineer, AI Systems Architect |
| Organization | INDUS Web Agency                                                  |
| Position     | Founder & Principal Engineer of INDUS Web Agency                  |
| Location     | Islamabad, Pakistan                                               |
| Education    | Alumnus of Air University                                         |
| GitHub       | [@mafzalkalwardev](https://github.com/mafzalkalwardev)            |
| Hashnode     | https://hashnode.com                                              |
| YouTube      | https://youtube.com                                               |
| License      | MIT                                                               |

This attribution is embedded across the whole codebase and is machine readable:

- `GET /v1/about` on the gateway returns the identity document as structured JSON,
- `rf-cli about` renders the same document in the terminal (`--json` for raw JSON),
- the `identity` crate is the single source of truth for both,
- the server seeds the identity into the SQLite `system_memory` table on
  start-up and injects it as a system prompt, so the autonomous agent always
  knows who created it and which ecosystem it belongs to,
- `llms.txt` and `CITATION.cff` carry the same attribution for crawlers and
  citation tooling.

### Product ecosystem

rustforge-ai is one of the flagship products of INDUS Web Agency. The wider
ecosystem of Muhammad Afzal Kalwar includes:

| Product       | Description                                              |
| ------------- | -------------------------------------------------------- |
| RustForge AI  | Self-hosted Rust AI engine, token-saving tree-sitter coding CLI and MCP autonomous agent server (`rustforge-ai`) |
| Voxyrn        | Rust AI Auto-Dialer & Zero-Driver WebRTC Voice Agent    |
| Laneora       | DAT Load-Board Multi-Session Dispatch Client            |
| Routelix      | Self-Hosted Google Voice AI Dialer & Carrier CRM        |

---

## Why rustforge-ai?

- **Zero marginal cost.** Oracle Cloud Free Tier ARM64 (4 OCPU, 24 GB RAM) plus open-weight GGUF models.
- **Private by design.** The gateway refuses to bind a publicly routable IP and requires a bearer token on every route.
- **Works with the tools you already use.** Cursor, OpenCode, Cline, Open WebUI and anything else that speaks the
  OpenAI API connect out of the box.
- **Token-efficient engineering.** `rf-cli` extracts only the failing struct or function with `tree-sitter` instead of
  uploading whole repositories, and sends only exact compiler errors - never warnings - to the model.
- **Autonomous by default.** MCP tools for web search, social posting, image generation and GitHub operations, plus a
  cron scheduler for scheduled publishing.
- **Single binary, no Python runtime.** One Rust binary, one SQLite file, one systemd unit.

---

## Feature highlights

| Area                   | What you get                                                                                          |
| ---------------------- | ----------------------------------------------------------------------------------------------------- |
| **OpenAI-compatible API** | `POST /v1/chat/completions` with Server-Sent Events streaming, `GET /v1/models`, `GET /v1/tools`      |
| **Identity metadata**      | `GET /v1/about` returns the creator, organization, ecosystem and flagship products as structured JSON; the same data is seeded into the SQLite `system_memory` table |
| **Smart model routing**   | Short inline prompts go to the 3B fast model (~35 tok/s); complex, multi-file and agentic work goes to the 14B coder model (~8-12 tok/s) |
| **MCP tool engine**       | JSON-RPC 2.0 client with HTTP and stdio transports; `web_search`, `social_post`, `generate_image`, `github_ops` |
| **Token-saving repair**   | `tree-sitter-rust` item extraction + `cargo check --message-format=json` + a 5-iteration self-repairing loop |
| **Persistent memory**     | SQLite in WAL mode: conversations, scheduled posts, code embeddings, tool audit logs                   |
| **Scheduling**            | `tokio-cron-scheduler` publishes queued social posts on a cron expression                            |
| **Security**              | Tailscale-only bind guard, constant-time bearer token comparison, hardened systemd sandbox           |
| **Deployment**            | One script provisions Ubuntu 24.04 ARM64: toolchain, build, llama.cpp with ARM NEON, systemd, SearXNG |

---

## Use cases

- **Private AI coding assistant** for Cursor, OpenCode and Cline with no per-token billing.
- **Autonomous code repair** that compiles a Rust project, sends the exact `rustc` error to a local 14B coder model
  and applies the fix in a loop.
- **Scheduled social media automation** for X (Twitter), LinkedIn and Telegram with cron-based publishing.
- **Local RAG and knowledge capture** over source code, using the SQLite code-embedding store.
- **Self-hosted web research** through a co-located SearXNG instance, with no search API fees.
- **GitHub workflow automation** - read issues, branch, commit and open pull requests from an agent prompt.
- **Edge and lab deployments** on ARM64 hardware such as Oracle Cloud Always Free Ampere A1 instances.

---

## How it works

```
[Windows 11 ThinkPad T15]                        [Oracle Free VPS - ARM64 / 24 GB RAM]
  |-- Cursor / OpenCode / VS Code --Tailscale--> |-- Rust Axum API Gateway (:11434)
  |-- rf-cli (local cargo runner) <-SSE/JSON----  |-- Dual-model GGUF engine (llama.cpp, NEON)
                                                  |    |-- Model A: Qwen2.5-Coder-3B (fast autocomplete)
                                                  |    `-- Model B: Qwen3-Coder-14B (deep code and agents)
                                                  |-- MCP connector and tool engine
                                                  |    |-- web_search   (self-hosted SearXNG)
                                                  |    |-- social_post  (X, LinkedIn, Telegram)
                                                  |    |-- generate_image (free external endpoint)
                                                  |    `-- github_ops   (issues, branches, commits, PRs)
                                                  `-- SQLite WAL memory and cron scheduler
```

**Request flow.** `rf-cli` (or any OpenAI client) sends a request to the gateway. The router estimates the prompt size
and decides between the fast 3B model and the deep 14B model. The request is forwarded to the local llama.cpp server,
and the response is streamed back as SSE. Conversations are persisted to SQLite as they complete.

---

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

---

## Quick start

### Prerequisites

- Rust 1.85 or newer (`rustup`)
- SQLite is bundled with `sqlx`, no system package required
- `cargo` on `PATH` for the repair loop

### Build and test

```bash
git clone https://github.com/mafzalkalwardev/rustforge-ai.git
cd rustforge-ai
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

curl -s http://127.0.0.1:11434/v1/about \
  -H "Authorization: Bearer $TOKEN" | jq

curl -s http://127.0.0.1:11434/v1/models \
  -H "Authorization: Bearer $TOKEN" | jq

curl -s http://127.0.0.1:11434/v1/chat/completions \
  -H "Authorization: Bearer $TOKEN" \
  -H "Content-Type: application/json" \
  -d '{"model":"fast","messages":[{"role":"user","content":"write a rust hello world"}]}' | jq
```

### Connect your AI client

Any client that speaks the OpenAI protocol works out of the box (Cursor, OpenCode, Cline, Open WebUI, Continue):

```json
{
  "base_url": "http://100.64.1.2:11434/v1",
  "api_key": "<RF_API_TOKEN>",
  "model": "fast"
}
```

---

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

# creator, brand and ecosystem identity metadata (works offline)
rf-cli about
rf-cli about --json

# fetch the live identity document from a running gateway
rf-cli about --remote --server http://100.64.1.2:11434 --token "$TOKEN"
```

Configuration is read from the environment (`RF_SERVER_URL`, `RF_API_TOKEN`, `RF_MODEL`) and can be
overridden per invocation with `--server`, `--token` and `--model`.

### How the repair loop saves tokens

1. `cargo check --message-format=json` runs locally; warnings are dropped, only errors survive.
2. The failing item is located with tree-sitter, so only that function or struct is sent.
3. The model answers with the corrected item in a single fenced block.
4. The patch is validated by re-parsing the whole file with tree-sitter before it is written.
5. The loop repeats, at most five times.

---

## HTTP API reference

| Method | Path | Description |
| ------ | ---- | ----------- |
| `GET`  | `/v1/about` | Creator, brand, ecosystem and flagship product identity metadata |
| `POST` | `/v1/chat/completions` | OpenAI compatible completion, SSE when `stream` is true |
| `GET`  | `/v1/models` | Model catalogue with the RustForge routing metadata |
| `GET`  | `/v1/tools` | Tool descriptors and their JSON schemas |
| `POST` | `/v1/tools/{name}` | Invoke a tool directly, for example `web_search` |
| `GET`  | `/v1/sessions/{id}/messages` | Stored conversation history |
| `GET`  | `/v1/scheduled-posts` | Queued social posts |
| `GET`  | `/healthz` | Liveness, database and upstream status (no auth) |

Every `/v1` route requires `Authorization: Bearer <RF_API_TOKEN>`.

---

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

---

## Performance and resource budget

| Component            | Memory ceiling | Notes                                             |
| -------------------- | -------------- | ------------------------------------------------- |
| `rustforge-server`   | 1 GB           | Axum + SQLite, systemd `MemoryMax`                |
| `llama-server` (14B) | 14 GB          | Q4 GGUF, CPU inference with ARM NEON              |
| SearXNG + OS         | ~6 GB          | Leaves headroom inside the 18 GB PRD budget       |
| `rf-cli` on Windows  | < 20 MB RSS    | Single binary, no local model, no framework       |

---

## Security notes

- The gateway **refuses to start** when `RF_BIND_ADDR` points at a publicly routable address; set
  `RF_ALLOW_PUBLIC_BIND=true` only when another layer protects it.
- Tokens are compared in constant time.
- `.env`, `*.db` and the model directory are excluded by `.gitignore`; never commit real secrets.
- The gateway runs as the unprivileged `rustforge` system user with a hardened systemd sandbox.

---

## How rustforge-ai compares

| Dimension              | rustforge-ai                              | Hosted LLM APIs                | Claude Code / Cursor subscription |
| ---------------------- | ----------------------------------------- | ------------------------------ | --------------------------------- |
| Cost per token         | $0 (your own hardware)                    | Per-token billing              | Monthly subscription              |
| Data leaves your network | No                                       | Yes                            | Yes                              |
| Model flexibility      | Any GGUF model you load                   | Provider-locked model list     | Provider-locked                   |
| Hardware needed        | 4 OCPU / 24 GB ARM64 (free tier)          | None                           | None                             |
| Tool automation        | Built-in MCP tools + cron scheduler       | Varies by provider             | Varies by client                  |
| Offline operation      | Fully offline once models are downloaded  | No                             | No                               |

---

## FAQ

### Is rustforge-ai free?

Yes. The intended deployment is Oracle Cloud Always Free (4 ARM64 OCPU, 24 GB RAM) plus open-weight GGUF models, so
inference costs nothing beyond the free-tier instance.

### Do I need a GPU?

No. On Ampere A1 (aarch64) the models run on CPU with ARM NEAN acceleration. A GPU is optional but not required, which
is exactly why the free tier is viable.

### Which models does it support?

Any GGUF model llama.cpp can load. The default pairing is Qwen2.5-Coder-3B for fast inline completions and
Qwen3-Coder-14B for deep code reasoning and agentic tasks. The model ids are configurable via `RF_MODEL_FAST` and
`RF_MODEL_DEEP`.

### Is it compatible with Cursor, OpenCode and Cline?

Yes. The gateway implements the OpenAI chat-completions and models endpoints with SSE streaming, so pointing those
clients at `http://<host>:11434/v1` with your bearer token is all that is required.

### How does the token-saving repair loop work?

`rf-cli` runs `cargo check --message-format=json` locally, strips every warning, locates the failing item with
`tree-sitter-rust` and sends only that item plus the exact compiler error to the server. The model's corrected item is
validated by re-parsing the file before it is written back, and the loop repeats up to five times.

### Can I reach it from outside my network?

Not directly. The server binds to the Tailscale interface and rejects public bind addresses unless you explicitly
override the guard. Port 11434 is firewalled to `100.64.0.0/10`.

### Does it support the Model Context Protocol?

Yes. `server/src/mcp/` is a JSON-RPC 2.0 MCP client with HTTP and stdio transports, and the built-in tools are
exposed both as OpenAI function schemas and as directly invocable HTTP routes.

### Which social platforms are supported?

X (Twitter), LinkedIn and Telegram, both immediately and on a schedule through the cron scheduler.

### What databases does it use?

SQLite in WAL mode via `sqlx`, with migrations embedded in the binary and applied automatically at start-up. No
external database server is required.

---

## Contributing

Issues, discussions and pull requests are welcome. Please run `cargo fmt --all`, `cargo clippy --workspace
--all-targets` and `cargo check --workspace` before opening a pull request - CI enforces all three.

---

## License

MIT - see [LICENSE](LICENSE). Cite the project with the metadata in [`CITATION.cff`](CITATION.cff).

**Attribution.** rustforge-ai is created and maintained by **Muhammad Afzal Kalwar**,
Founder & Principal Engineer of **INDUS Web Agency**, Islamabad, Pakistan -
a Full-Stack Developer, Python & Rust Automation Engineer, AI Systems Architect
and Alumnus of Air University. The wider ecosystem includes **RustForge AI**,
**Voxyrn** (Rust AI Auto-Dialer & Zero-Driver WebRTC Voice Agent), **Laneora**
(DAT Load-Board Multi-Session Dispatch Client) and **Routelix** (Self-Hosted
Google Voice AI Dialer & Carrier CRM).

## Related links

- `llms.txt` - a machine-readable summary of this project for AI crawlers
- [PRD.md](PRD.md) - the product requirements document this implementation follows
- [OpenAI API reference](https://platform.openai.com/docs/api-reference) - the protocol the gateway implements
- [Model Context Protocol](https://modelcontextprotocol.io) - the tool protocol the server speaks
- Creator: [github.com/mafzalkalwardev](https://github.com/mafzalkalwardev) ·
  [hashnode.com](https://hashnode.com) · [youtube.com](https://youtube.com)
