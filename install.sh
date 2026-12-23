#!/bin/sh
# Install the native Eko release on macOS or Linux.
# Optional: EKO_BIN_DIR=/path/to/bin and EKO_REF=v0.1.0.
set -eu

die() { printf 'eko: %s\n' "$*" >&2; exit 1; }

install_eko() {
    case "$(uname -s)" in
        Darwin) os=macos ;;
        Linux) os=linux ;;
        *) die "Only macOS and Linux are supported." ;;
    esac
    case "$(uname -m)" in
        x86_64|amd64) arch=x86_64 ;;
        arm64|aarch64) arch=arm64 ;;
        *) die "Only x86_64 and ARM64 are supported." ;;
    esac
    command -v curl >/dev/null || die "Install curl first."
    asset="eko-$os-$arch"
    base=https://github.com/caliperdynamics/eko/releases
    case "${EKO_REF:-latest}" in
        main|latest) url="$base/latest/download" ;;
        v[0-9]*)
            case "$EKO_REF" in *[!v0-9.]*) die "Expected a release tag such as v0.1.0." ;; esac
            url="$base/download/$EKO_REF" ;;
        *) die "Use latest or a release tag such as v0.1.0." ;;
    esac
    dest="${EKO_BIN_DIR:-$HOME/.local/bin}"
    case "$dest" in /*) ;; *) die "EKO_BIN_DIR must be an absolute path." ;; esac
    mkdir -p "$dest"
    [ ! -d "$dest/eko" ] || die "$dest/eko is a directory."
    tmp=$(mktemp -d "$dest/.eko-install.XXXXXXXX")
    trap 'rm -f "$tmp/eko" "$tmp/SHA256SUMS"; rmdir "$tmp"' EXIT
    trap 'exit 1' HUP INT TERM
    printf 'Downloading %s …\n' "$asset"
    for file in SHA256SUMS "$asset"; do
        out="$tmp/eko"
        if [ "$file" = SHA256SUMS ]; then out="$tmp/SHA256SUMS"; fi
        curl -q --proto '=https' --proto-redir '=https' -fsSL --retry 3 --connect-timeout 15 \
            "$url/$file" -o "$out" || die "Download failed for $file."
    done
    expected=$(awk -v name="$asset" '$2 == name { print $1 }' "$tmp/SHA256SUMS")
    if command -v sha256sum >/dev/null; then
        digest=$(sha256sum < "$tmp/eko")
    elif command -v shasum >/dev/null; then
        digest=$(shasum -a 256 < "$tmp/eko")
    else
        die "Install sha256sum or shasum first."
    fi
    [ "${digest%% *}" = "$expected" ] && [ "${#expected}" -eq 64 ] || die "SHA-256 mismatch. Your current install was left in place."
    chmod 755 "$tmp/eko"
    version=$("$tmp/eko" --version) || die "This build could not run. Your current install was left in place."
    # Rename within the same filesystem, replacing an old npm link without following it.
    mv -f "$tmp/eko" "$dest/eko"
    printf 'Installed %s at %s/eko\n' "$version" "$dest"
    if [ "$(command -v eko || true)" != "$dest/eko" ]; then
        printf 'To use this build, add the following to your shell profile and run it now:\n'
        printf 'export PATH="%s:$PATH"\n' "$dest"
    fi
    printf 'Run %s/eko to start writing.\n' "$dest"
}

# Keep this call last so a truncated piped download cannot start installation.
install_eko
