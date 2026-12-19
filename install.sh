#!/usr/bin/env sh
# eko installer — macOS & Linux (no sudo required).
#
#   curl -fsSL https://caliperdynamics.com/eko/install.sh | sh
#
# Prefer to read it first, then run it:
#   curl -fsSL https://caliperdynamics.com/eko/install.sh -o /tmp/eko-install.sh
#   sh /tmp/eko-install.sh
#
# Overrides:
#   EKO_REPO            git URL (default: https://github.com/caliperdynamics/eko.git)
#   EKO_INSTALL_DIR     where the repo lives (default: ~/.eko)
#   EKO_BIN_DIR         where the `eko` command is linked (default: ~/.local/bin)
#   EKO_NODE_VERSION    Node.js version to fetch if none is new enough (default: v24.24.0)
#   EKO_REF             git tag, branch, or commit to build (default: main)
#
set -eu

EKO_REPO="${EKO_REPO:-https://github.com/caliperdynamics/eko.git}"
EKO_INSTALL_DIR="${EKO_INSTALL_DIR:-$HOME/.eko}"
EKO_BIN_DIR="${EKO_BIN_DIR:-$HOME/.local/bin}"
EKO_NODE_VERSION="${EKO_NODE_VERSION:-v24.24.0}"
EKO_REF="${EKO_REF:-main}"
NODE_MIN="22.19.0"   # @earendil-works/pi-tui requires >= 22.19.0

say()  { printf '%s\n' "$*"; }
die()  { say "error: $*" >&2; exit 1; }

# Returns 0 when "$1" >= "$2" (dot-separated), portable across GNU/BSD.
version_ge() {
  awk -v a="$1" -v b="$2" 'BEGIN {
    split(a, x, "."); split(b, y, ".");
    for (i = 1; i <= 3; i++) {
      if ((x[i] + 0) > (y[i] + 0)) { print "ge"; exit }
      if ((x[i] + 0) < (y[i] + 0)) { print "lt"; exit }
    }
    print "ge";
  }' | grep -qx 'ge'
}

# Detect platform/architecture.
os="$(uname -s)"
machine="$(uname -m)"
case "$os" in
  Darwin) plat="darwin" ;;
  Linux)  plat="linux" ;;
  *) die "unsupported operating system: $os (only macOS and Linux are supported)" ;;
esac
case "$machine" in
  x86_64|amd64)   arch="x64" ;;
  arm64|aarch64)  arch="arm64" ;;
  *) die "unsupported architecture: $machine (only x64 and arm64 are supported)" ;;
esac

# Ensure Node.js >= 22.19. Use an existing one, else install a known LTS.
node_dir=""
if command -v node >/dev/null 2>&1; then
  node_ver="$(node -v 2>/dev/null | sed 's/^v//')"
  if [ -n "$node_ver" ] && version_ge "$node_ver" "$NODE_MIN"; then
    node_dir="$(dirname "$(command -v node)")"
    say "Using existing Node.js $node_ver ($(command -v node))"
  fi
fi

if [ -z "$node_dir" ]; then
  command -v curl >/dev/null 2>&1 || die "curl is required. Install it (e.g. sudo apt install curl or brew install curl)."
  tarball="node-$EKO_NODE_VERSION-$plat-$arch.tar.gz"
  url="https://nodejs.org/dist/$EKO_NODE_VERSION/$tarball"
  runtime_dir="$EKO_INSTALL_DIR/runtime"
  say "Installing Node.js $EKO_NODE_VERSION ($plat-$arch) into $runtime_dir ..."
  mkdir -p "$runtime_dir"
  tmp="$(mktemp -d)"
  trap 'rm -rf "$tmp"' EXIT
  curl -fsSL "$url" -o "$tmp/$tarball" || die "failed to download $url"
  tar -xzf "$tmp/$tarball" -C "$runtime_dir" || die "failed to extract $runtime_dir/$tarball"
  node_dir="$runtime_dir/node-$EKO_NODE_VERSION-$plat-$arch/bin"
  "$node_dir/node" -v >/dev/null 2>&1 || die "installed Node.js did not run"
  # Expose node/npm/npx through the shared user bin dir.
  mkdir -p "$EKO_BIN_DIR"
  for tool in node npm npx; do
    [ -e "$node_dir/$tool" ] && ln -sf "$node_dir/$tool" "$EKO_BIN_DIR/$tool"
  done
  say "Using Node.js from $node_dir"
fi

export PATH="$node_dir:$EKO_BIN_DIR:$PATH"

command -v git >/dev/null 2>&1 || die "git is required. Install it (e.g. sudo apt install git or brew install git)."

# Clone or refresh the repository.
repo_dir="$EKO_INSTALL_DIR/eko"
if [ -d "$repo_dir/.git" ]; then
  say "Updating eko in $repo_dir ..."
  git -C "$repo_dir" pull --ff-only >/dev/null 2>&1 || say "note: could not fast-forward; keeping the existing checkout"
else
  say "Cloning eko into $repo_dir ..."
  mkdir -p "$EKO_INSTALL_DIR"
  git clone -- "$EKO_REPO" "$repo_dir" || die "git clone failed: $EKO_REPO"
fi

say "Checking out $EKO_REF ..."
git -C "$repo_dir" fetch --tags origin || die "could not fetch tags from $EKO_REPO"
git -C "$repo_dir" checkout --detach "$EKO_REF" || die "could not check out $EKO_REF"

# Build and link the `eko` command.
cd "$repo_dir"
say "Installing eko dependencies ..."
npm install --no-audit --no-fund || die "npm install failed"
say "Building eko ..."
npm run build || die "npm run build failed"

mkdir -p "$EKO_BIN_DIR"
bin_target="$repo_dir/dist/index.js"
[ -f "$bin_target" ] || die "build output missing: $bin_target"
ln -sf "$bin_target" "$EKO_BIN_DIR/eko"
chmod +x "$bin_target"

# Put $EKO_BIN_DIR on PATH in the user's shell profiles (idempotent).
path_added=""
for rc in "$HOME/.profile" "$HOME/.bashrc" "$HOME/.zshrc"; do
  if [ -f "$rc" ]; then
    if ! grep -qF "$EKO_BIN_DIR" "$rc"; then
      printf '\n# added by eko installer\nexport PATH="%s:$PATH"\n' "$EKO_BIN_DIR" >> "$rc"
      path_added="$rc"
    fi
  fi
done

say ""
say "eko is installed."
say "  command:  $EKO_BIN_DIR/eko"
if [ -n "$path_added" ]; then
  say "  PATH:     added $EKO_BIN_DIR to $path_added"
  say "  Run 'source $path_added' (or open a new terminal), then type: eko"
else
  say "  Run 'export PATH=\"$EKO_BIN_DIR:\$PATH\"' (or open a new terminal), then type: eko"
fi
say ""
say "On first run, eko asks where to store your daily journals (~/.config/eko/config.json)."
