#!/usr/bin/env bash
# Run scripts/install.sh on a built release archive, without a published release: a `curl` on PATH
# answers the two requests the installer makes. Proves that what it installs starts, also after an
# update, and that it says so when the analyzer cannot start.
#
# Usage: installer-test.sh <archive.tar.gz> <tag>
set -euo pipefail

archive=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
tag=$2
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
fail() { echo "::error::installer test: $1" >&2; exit 1; }

mkdir "$work/stub"
cat > "$work/stub/curl" << 'EOF'
#!/usr/bin/env bash
set -euo pipefail
out=""; url=""
while (($#)); do
    case $1 in
        -o) out=$2; shift ;;
        -*) ;;
        *) url=$1 ;;
    esac
    shift
done
case $url in
    */releases/latest) echo "  \"tag_name\": \"$STUB_TAG\"," ;;
    */"$(basename "$STUB_ARCHIVE")") cp "$STUB_ARCHIVE" "$out" ;;
    *) echo "unexpected request: $url" >&2; exit 22 ;;
esac
EOF
chmod +x "$work/stub/curl"

install_into() { # <prefix> <archive>
    env -u LD_LIBRARY_PATH PATH="$work/stub:$PATH" STUB_TAG="$tag" STUB_ARCHIVE="$2" \
        INSTALL_DIR="$1/bin" bash "$here/../install.sh" > "$work/log" 2>&1 \
        || { cat "$work/log"; fail "install.sh exited with an error"; }
}

prefix="$work/a prefix"
install_into "$prefix" "$archive"
cat "$work/log"
grep -q 'cannot start' "$work/log" && fail "install.sh reports an analyzer that cannot start"
for bin in hdr_analyzer_mvp mkvdovi verifier; do
    out=$(env -u LD_LIBRARY_PATH "$prefix/bin/$bin" --version) || fail "$bin does not start"
    [[ $out == *"${tag#v}"* ]] || fail "$bin reports '$out', expected ${tag#v}"
done

# An update replaces the library folder: nothing of the previous version stays.
if [[ -d $prefix/lib/hdr-analyze ]]; then
    touch "$prefix/lib/hdr-analyze/libavcodec.so.1"
    install_into "$prefix" "$archive"
    [[ ! -e $prefix/lib/hdr-analyze/libavcodec.so.1 ]] || fail "an old library stayed after an update"
    "$prefix/bin/hdr_analyzer_mvp" --version > /dev/null || fail "the analyzer does not start after an update"
    [[ $(find "$prefix/lib" -mindepth 1 -maxdepth 1 | wc -l) -eq 1 ]] || fail "leftover folders in lib"

    # An update whose copy of the libraries fails leaves the installed version working.
    mkdir "$work/nocopy"
    printf '#!/bin/sh\ncase "$*" in -R*) exit 1 ;; esac\nexec /bin/cp "$@"\n' > "$work/nocopy/cp"
    chmod +x "$work/nocopy/cp"
    if PATH="$work/nocopy:$work/stub:$PATH" STUB_TAG="$tag" STUB_ARCHIVE="$archive" \
        INSTALL_DIR="$prefix/bin" bash "$here/../install.sh" > "$work/log" 2>&1; then
        fail "install.sh succeeded without the libraries"
    fi
    "$prefix/bin/hdr_analyzer_mvp" --version > /dev/null || fail "a failed update broke the installed analyzer"
fi

# A link to a source build (a development install) is replaced, not written through: the build
# stays as it was, and the analyzer finds its libraries from its own folder.
mkdir -p "$work/c/bin" "$work/build"
for bin in hdr_analyzer_mvp mkvdovi verifier; do
    echo "own build" > "$work/build/$bin"
    ln -s "$work/build/$bin" "$work/c/bin/$bin"
done
install_into "$work/c" "$archive"
for bin in hdr_analyzer_mvp mkvdovi verifier; do
    [[ $(cat "$work/build/$bin") == "own build" ]] || fail "install.sh wrote through the link of $bin"
    "$work/c/bin/$bin" --version > /dev/null || fail "$bin does not start in place of a link"
done

# An analyzer that cannot start must be reported, with the rest still installed.
tar -xzf "$archive" -C "$work"
name=$(basename "$archive" .tar.gz)
printf '#!/bin/sh\necho "libavutil.so.58: cannot open shared object file" >&2\nexit 127\n' > "$work/$name/bin/hdr_analyzer_mvp"
mkdir "$work/broken"
tar -czf "$work/broken/$name.tar.gz" -C "$work" "$name"
install_into "$work/b" "$work/broken/$name.tar.gz"
grep -q 'cannot start' "$work/log" || { cat "$work/log"; fail "a broken analyzer is not reported"; }
grep -q 'libavutil.so.58' "$work/log" || fail "the reason is not shown"
echo "installer test: ok"
