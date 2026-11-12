
Product Requirements Document (PRD): Self-Hosted Rust AI Engine & Agent


1. Product Overview

• Project Name: rustforge-ai (Self-Hosted Coding & Autonomous Agent Server)
• Objective: Build a zero-cost, private, 24/7 AI inference and agentic automation server written in Rust that replaces paid subscriptions (Claude Code, Cursor Pro, Codex) and powers social/CRM automation.
• Target Deployment:
	• Server Node: Oracle Cloud Free Tier (Ubuntu 24.04 LTS, aarch64 Ampere A1, 4 OCPUs, 24 GB RAM, 100+ GB Block Volume).
	• Client Node: Windows 11 Laptop (Lenovo ThinkPad T15, i7 11th Gen, 8 GB RAM) connected privately via Tailscale.

2. Core System Architecture

text
[Windows 11 ThinkPad T15]                       [Oracle Free VPS - ARM64 / 24 GB RAM]
  ├── Cursor / OpenCode / VS Code    ──Tailscale──► ├── Rust Axum API Gateway (:11434)
  └── `rf-cli` (Local Cargo Runner)  ◄──SSE/JSON─── ├── Dual-Model GGUF Engine (`llama.cpp` NEON)
                                                    │    ├── Model A: Qwen2.5-Coder-3B (Fast Autocomplete)
                                                    │    └── Model B: Qwen3-Coder-14B (Deep Code & Agents)
                                                    ├── MCP Connector & Tool Engine (`rmcp`)
                                                    │    ├── File/AST Slicer (`tree-sitter`)
                                                    │    ├── Social Auto-Poster (X, LinkedIn, Telegram)
                                                    │    ├── Live Web Search (Self-Hosted SearXNG)
                                                    │    └── Image Gen Tool (Cloudflare AI / Free API)
                                                    └── SQLite WAL Memory & Scheduled Cron Jobs
Use code with caution.

3. Functional Requirements


FR-1: OpenAI-Compatible Inference Gateway (Axum)

• Expose POST /v1/chat/completions and GET /v1/models with Server-Sent Events (SSE) streaming so Cursor, OpenCode, Cline, and Voxyrn connect out of the box.
• Implement smart model routing based on request tags or token length:
	• Route short inline completions (< 512 context tokens) to the 3B Fast Model (~35+ tokens/sec).
	• Route complex multi-file coding, debugging, and agent tasks to the 14B Coding Model (~8–12 tokens/sec).

FR-2: Token-Saving tree-sitter & cargo check Repair Loop

• Include a lightweight Windows client binary (rf-cli.exe) that runs locally on the ThinkPad T15.
• Instead of uploading full repositories, rf-cli uses tree-sitter-rust to extract only target structs/functions.
• When generating or editing Rust code, rf-cli automatically runs cargo check --message-format=json, strips verbose warnings, sends only the exact compiler error back to the Oracle VPS, and loops up to 5 times until the code compiles cleanly.

FR-3: MCP Connectors & Autonomous Bot Tools (rmcp + tokio-cron-scheduler)

• Support standard Model Context Protocol (MCP) tool calling so the AI can interact with external services just like Claude Connectors:
	• web_search: Queries a local Dockerized SearXNG instance on the Oracle VPS for live search results without API fees.
	• social_post: Publishes scheduled or prompt-triggered updates to X (Twitter), LinkedIn, and Telegram via reqwest OAuth/Bot APIs.
	• generate_image: Offloads image generation prompts to a free external inference endpoint (e.g., Cloudflare Workers AI free tier or Pollinations) and downloads the resulting image locally in <4 seconds (avoiding slow CPU rendering).
	• github_ops: Reads issues, creates branches, and commits updates to repositories (voxyrn, laneora).

FR-4: Persistent Memory & Security

• Store conversation history, scheduled social posts, and RAG code embeddings in SQLite (WAL mode) via sqlx.
• Bind the Axum server strictly to the private Tailscale interface IP (100.x.y.z:11434) plus Bearer API token verification so no public internet traffic can access the VPS.

4. Technical Stack & Cargo.toml Blueprint

toml
[workspace]
members = ["server", "cli"]
resolver = "2"

[workspace.dependencies]
tokio = { version = "1", features = ["full"] }
axum = "0.8"
serde = { version = "1", features = ["derive"] }
serde_json = "1"
reqwest = { version = "0.12", features = ["json", "stream", "rustls-tls"], default-features = false }
sqlx = { version = "0.8", features = ["runtime-tokio", "sqlite"] }
tree-sitter = "0.25"
tree-sitter-rust = "0.23"
tokio-cron-scheduler = "0.13"
tracing = "0.1"
tracing-subscriber = "0.3"
Use code with caution.

5. Non-Functional Requirements

• RAM Budget on Oracle VPS: Total resident memory must stay under 18 GB (leaving 6 GB headroom out of 24 GB for Ubuntu OS, SearXNG, and SQLite cache).
• Client Footprint on ThinkPad T15: rf-cli.exe must consume < 20 MB RAM and compile cleanly with rust-lld.
• Uptime & Recovery: Managed via Linux systemd with Restart=always so the AI server recovers automatically after reboots.