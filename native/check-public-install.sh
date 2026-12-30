#!/bin/sh
# Run from the repository root, with no credentials or pre-existing install.
set -eu
trial=$(mktemp -d)
trap 'rm -rf "$trial"' EXIT
export HOME="$trial" EKO_CONFIG_PATH="$trial/config.json"
unset EKO_REF EKO_BIN_DIR
export PATH="$HOME/.local/bin:$PATH"

curl -q --proto '=https' --proto-redir '=https' -fsSL --retry 2 \
    https://caliperdynamics.com/eko/install.sh -o "$trial/install.sh"
cmp install.sh "$trial/install.sh"
sh < "$trial/install.sh"
test "$(command -v eko)" = "$HOME/.local/bin/eko"
version=$(eko --version)
case "$version" in
    'eko '[0-9]*) echo "$version" ;;
    *) echo "Unexpected version: $version" >&2; exit 1 ;;
esac
eko --help > "$trial/help"
grep -F 'eko doctor' "$trial/help"
cp "$HOME/.local/bin/eko" "$trial/original"
EKO_REF="v${version#eko }" sh < "$trial/install.sh"
cmp "$trial/original" "$HOME/.local/bin/eko"
test "$(eko --version)" = "$version"
echo "Public installer passed on $(uname -s) $(uname -m)"
