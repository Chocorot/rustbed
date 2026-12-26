#!/bin/sh
# Builds the downloadable programs and their checksums into dist/.
#
# Usage: tools/release.sh
#
# Run it on a Mac. It needs rustup, zig and cargo-zigbuild, and these targets:
#   rustup target add x86_64-unknown-linux-musl aarch64-unknown-linux-musl \
#     x86_64-pc-windows-gnu x86_64-apple-darwin aarch64-apple-darwin
# The Linux files are static (musl), so they run on any distribution.
set -eu

cd "$(dirname "$0")/.."
# Where Homebrew and Cargo put their programs.
PATH="$PATH:/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin"

fail() {
    echo "release.sh: $*" >&2
    exit 1
}

need() {
    command -v "$1" >/dev/null 2>&1 || fail "$1 is missing. $2"
}

need rustup "Install it from https://rustup.rs."
need cargo "Install it with rustup."
need zig "Install it, for example with: brew install zig"
need cargo-zigbuild "Install it with: cargo install --locked cargo-zigbuild"
need shasum "It comes with macOS and Perl."

installed=$(rustup target list --installed)
for target in x86_64-unknown-linux-musl aarch64-unknown-linux-musl \
    x86_64-pc-windows-gnu x86_64-apple-darwin aarch64-apple-darwin; do
    case "$installed" in
    *"$target"*) ;;
    *) fail "the Rust target $target is missing. Run: rustup target add $target" ;;
    esac
done

# Without this, the programs hold the paths of the crates, with your user name.
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$HOME=/build"

# build TARGET FILE_IN_TARGET NAME_IN_DIST
build() {
    echo "Building dist/$3"
    cargo zigbuild --locked --release --target "$1"
    cp "${CARGO_TARGET_DIR:-target}/$1/release/$2" "dist/$3"
}

rm -rf dist
mkdir dist
build x86_64-pc-windows-gnu rustbed.exe rustbed-windows-x64.exe
build x86_64-unknown-linux-musl rustbed rustbed-linux-x64
build aarch64-unknown-linux-musl rustbed rustbed-linux-arm64
build universal2-apple-darwin rustbed rustbed-macos

if grep -aqF "$HOME" dist/rustbed-*; then
    fail "a program in dist/ holds the path $HOME"
fi

(cd dist && shasum -a 256 rustbed-* >SHA256SUMS)
echo
cat dist/SHA256SUMS
ls -l dist
