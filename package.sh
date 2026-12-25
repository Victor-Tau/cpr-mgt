#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"

target="$(rustc +1.99.1 -vV | sed -n 's/^host: //p')"
case "$target" in
  x86_64-unknown-linux-gnu|aarch64-unknown-linux-gnu|aarch64-apple-darwin) ;;
  *) echo "打包工具暂不支持 $target" >&2; exit 1 ;;
esac

npm --prefix frontend ci --ignore-scripts --no-audit --no-fund
npm --prefix frontend run lint
npm --prefix frontend run build
cargo +1.99.1 build --release --locked --target-dir target

if [[ -z "${CPR_PLUGIN_CLI:-}" ]]; then
  cargo +1.99.1 install --locked --root target/tools \
    --git https://github.com/zyycn/codex-proxy-rs.git \
    --rev 00339036a06b4cd1962f5ec916296bd1584c5a8d codex-proxy-plugin-cli
  CPR_PLUGIN_CLI=target/tools/bin/cpr-plugin
fi

"$CPR_PLUGIN_CLI" package --manifest plugin.json --binary target/release/cpr-mgt \
  --target "$target" --resource-map web=frontend/dist --output-dir dist
