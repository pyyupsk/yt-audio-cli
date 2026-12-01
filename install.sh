#!/bin/sh
# Installs yt-audio-cli from GitHub Releases on macOS and Linux.
#
#   curl -fsSL https://fasu.dev/yt-audio-cli.sh | sh
#
# YT_AUDIO_CLI_VERSION         version to install, such as 1.0.1 (default: latest)
# YT_AUDIO_CLI_INSTALL_DIR     folder for the binary (default: ~/.local/bin)
# YT_AUDIO_CLI_NO_MODIFY_PATH  set to 1 to leave shell startup files alone

set -eu

repo=pyyupsk/yt-audio-cli
dir=${YT_AUDIO_CLI_INSTALL_DIR:-$HOME/.local/bin}

fail() {
  echo "error: $*" >&2
  exit 1
}

# GitHub sometimes answers with an odd error code that curl does not retry, so try 3 times.
download() {
  for attempt in 1 2 3; do
    if command -v curl >/dev/null 2>&1; then
      curl -fsSL -o "$2" "$1" && return 0
    elif command -v wget >/dev/null 2>&1; then
      wget -q -O "$2" "$1" && return 0
    else
      fail "curl or wget is needed"
    fi
    sleep "$attempt"
  done
  return 1
}

sha256() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | cut -d ' ' -f 1
  else
    shasum -a 256 "$1" | cut -d ' ' -f 1
  fi
}

# Pick the archive for this system.

case $(uname -s) in
  Linux) os=unknown-linux-musl ;;
  Darwin) os=apple-darwin ;;
  *) fail "unsupported system $(uname -s). On Windows, use install.ps1" ;;
esac

case $(uname -m) in
  x86_64 | amd64) arch=x86_64 ;;
  arm64 | aarch64) arch=aarch64 ;;
  *) fail "unsupported CPU $(uname -m)" ;;
esac

# A shell under Rosetta reports x86_64 on Apple silicon.
if [ "$os" = apple-darwin ] && [ "$(sysctl -n hw.optional.arm64 2>/dev/null)" = 1 ]; then
  arch=aarch64
fi

archive=yt-audio-cli-$arch-$os.tar.gz

if [ -n "${YT_AUDIO_CLI_VERSION:-}" ]; then
  base=https://github.com/$repo/releases/download/v${YT_AUDIO_CLI_VERSION#v}
else
  base=https://github.com/$repo/releases/latest/download
fi

# Download and check it.

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

echo "Downloading $archive"
download "$base/$archive" "$tmp/$archive" || fail "could not download $base/$archive"
download "$base/SHA256SUMS" "$tmp/SHA256SUMS" || fail "could not download $base/SHA256SUMS"

expected=$(grep " $archive\$" "$tmp/SHA256SUMS" | cut -d ' ' -f 1)
if [ -z "$expected" ] || [ "$(sha256 "$tmp/$archive")" != "$expected" ]; then
  fail "checksum of $archive does not match SHA256SUMS"
fi

# Install it. Moving a finished file replaces a running binary safely.

tar -xzf "$tmp/$archive" -C "$tmp"
mkdir -p "$dir"
cp "$tmp/yt-audio-cli" "$dir/.yt-audio-cli.new"
chmod 755 "$dir/.yt-audio-cli.new"
mv -f "$dir/.yt-audio-cli.new" "$dir/yt-audio-cli"

echo "Installed $("$dir/yt-audio-cli" --version) to $dir"

# Put the folder on PATH for new terminals.

case ":$PATH:" in
  *":$dir:"*) exit 0 ;;
esac

if [ "${YT_AUDIO_CLI_NO_MODIFY_PATH:-}" = 1 ]; then
  echo "Add $dir to PATH to run yt-audio-cli"
  exit 0
fi

# Single quotes keep a `$` or `"` in the folder name from being expanded later.
quoted="'$(printf '%s' "$dir" | sed "s/'/'\\\\''/g")'"
line="export PATH=$quoted:\"\$PATH\""
case ${SHELL:-} in
  */zsh) rc=${ZDOTDIR:-$HOME}/.zshrc ;;
  */bash) rc=$HOME/.bashrc ;;
  */fish)
    rc=${XDG_CONFIG_HOME:-$HOME/.config}/fish/conf.d/yt-audio-cli.fish
    line="fish_add_path $quoted"
    ;;
  *) rc=$HOME/.profile ;;
esac

# macOS Terminal opens login shells. Bash reads only the first of these that exists,
# so a new .bash_profile would hide an existing .profile.
if [ "$rc" = "$HOME/.bashrc" ] && [ "$os" = apple-darwin ]; then
  rc=$HOME/.bash_profile
  for file in "$HOME/.bash_profile" "$HOME/.bash_login" "$HOME/.profile"; do
    if [ -e "$file" ]; then
      rc=$file
      break
    fi
  done
fi

mkdir -p "$(dirname "$rc")"
if ! grep -qsF "$line" "$rc"; then
  printf '\n%s\n' "$line" >>"$rc"
  echo "Added $dir to PATH in $rc"
fi

echo "Open a new terminal, then run: yt-audio-cli URL"
