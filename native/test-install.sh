#!/bin/sh
# Exercise install.sh without the network or a real user profile.
set -eu
fixture=$(mktemp -d)
trap 'rm -rf "$fixture"' EXIT
export HOME="$fixture" EKO_CONFIG_PATH="$fixture/config.json" EKO_BIN_DIR="$fixture/bin with spaces"
export PATH="$fixture/mock:$PATH"
mkdir -p "$fixture/mock" "$EKO_BIN_DIR"
unset EKO_REF
cat > "$fixture/mock/uname" <<'MOCK'
#!/bin/sh
if [ "$1" = -s ]; then echo "$SYSTEM"; else echo "$CPU"; fi
MOCK
cat > "$fixture/mock/curl" <<'MOCK'
#!/bin/sh
set -eu
while [ "$#" -gt 3 ]; do shift; done
test "$2" = -o
test "$1" = "https://github.com/caliperdynamics/eko/releases/$CHANNEL/${1##*/}"
cp "$HOME/${1##*/}" "$3"
MOCK
chmod +x "$fixture/mock/"*
export SYSTEM CPU CHANNEL=latest/download
for pair in Darwin:arm64:macos-arm64 Darwin:x86_64:macos-x86_64 Linux:aarch64:linux-arm64 Linux:x86_64:linux-x86_64; do
    SYSTEM=${pair%%:*}
    rest=${pair#*:}
    CPU=${rest%%:*}
    asset=eko-${rest#*:}
    cp "$1" "$HOME/$asset"
    (cd "$HOME"; shasum -a 256 "$asset" > SHA256SUMS)
    sh install.sh >/dev/null
    cmp "$1" "$EKO_BIN_DIR/eko"
done
printf 'old Node entry point\n' > "$HOME/index.js"
ln -sf "$HOME/index.js" "$EKO_BIN_DIR/eko"
export CHANNEL=download/v0.1.0 EKO_REF=v0.1.0
sh install.sh >/dev/null
test ! -L "$EKO_BIN_DIR/eko"
test "$(cat "$HOME/index.js")" = 'old Node entry point'
printf 'corrupt' >> "$HOME/$asset"
if sh install.sh >"$HOME/log" 2>&1; then exit 1; fi
grep -q 'SHA-256 mismatch' "$HOME/log"
cmp "$1" "$EKO_BIN_DIR/eko"
echo "Passed all four download paths, upgrade from symlink and checksum failure"
