#!/bin/sh
# Render the Homebrew formula (macOS and Linux) from packaging/homebrew and the
# Scoop manifest (Windows) from packaging/scoop, with the checksums of the
# release artifacts.
#
#   packaging/render-channels.sh <version> <dist dir> <out dir>
#
# Writes <out dir>/lazy-svn-formula.rb and <out dir>/lazy-svn-scoop.json.
set -eu

version=$1
dist=$2
out=$3

case "$version" in
    "" | *[!0-9A-Za-z.+-]*) echo "invalid version: $version" >&2; exit 1 ;;
esac

here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
sha() {
    file="$dist/$1"
    [ -f "$file" ] || { echo "missing artifact: $file" >&2; exit 1; }
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$file" | cut -d' ' -f1
    else
        shasum -a 256 "$file" | cut -d' ' -f1
    fi
}

linux=$(sha "lazysvn-$version-x86_64-linux.tar.gz")
macos=$(sha "lazysvn-$version-macos-universal.tar.gz")
windows=$(sha "lazysvn-$version-x86_64-windows.zip")
mkdir -p "$out"
sed -e "s/{{VERSION}}/$version/g" \
    -e "s/{{SHA_LINUX_X86_64}}/$linux/" \
    -e "s/{{SHA_MACOS_UNIVERSAL}}/$macos/" \
    "$here/homebrew/formula.rb.tmpl" > "$out/lazy-svn-formula.rb"
sed -e "s/{{VERSION}}/$version/g" -e "s/{{SHA_WINDOWS_X86_64}}/$windows/" \
    "$here/scoop/lazy-svn.json.tmpl" > "$out/lazy-svn-scoop.json"
ls -1 "$out"
