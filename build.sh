#!/usr/bin/env bash
# Builds forge into target/release.   ./build.sh -r   also runs it.
# forge keeps its forge.toml beside itself and makes one the first time it runs.
set -e
cd "$(dirname "$0")"

cargo build --release

if [ "$1" = "-r" ]; then
  target/release/forge
fi
