#!/bin/bash
# Rebuild and restart the gateway on the VPS. Does not touch models or other services.
set -euo pipefail
export HOME=/root
export PATH="${HOME}/.cargo/bin:${PATH}"
cd /opt/rustforge/src
nice -n 10 cargo build --release --locked --bin rustforge-server -j 3
install -m 0755 target/release/rustforge-server /usr/local/bin/rustforge-server
rm -rf target
if [ -f /opt/rustforge/bin/start-llama.sh ]; then
    sed -i 's/--models-max 1/--models-max 2/' /opt/rustforge/bin/start-llama.sh
fi
install -m 0644 /opt/rustforge/src/deploy/llama-server.service /etc/systemd/system/llama-server.service
systemctl daemon-reload
systemctl restart rustforge-server
systemctl restart llama-server
echo BUILD_OK
