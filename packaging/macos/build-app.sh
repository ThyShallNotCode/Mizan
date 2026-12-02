#!/usr/bin/env bash
# Packages the universal (Apple silicon and Intel) Mac build of a release run
# (.github/workflows/release-build.yml) into two downloads:
# - a disk image with Mizan.app, OFL.txt, BUILD.txt and a link to Applications to drag the app
#   onto;
# - a .tar.gz with one folder, named after the archive, holding the command line omr, OFL.txt
#   and BUILD.txt.
# Both programs get an ad-hoc signature, made here without a developer certificate; neither is
# notarized. Runs on macOS only (lipo, codesign, plutil, ditto, hdiutil), under the bash 3.2 that
# macOS ships: no arrays, no bash 4 expansions, no GNU-only options.
#
# usage: packaging/macos/build-app.sh <omr-desktop> <omr> <BUILD.txt> <out.dmg> <out.tar.gz>
#   <omr-desktop> and <omr> are universal programs (lipo -create of both architectures); the
#   folders of <out.dmg> and <out.tar.gz> must exist.
set -euo pipefail

usage="usage: packaging/macos/build-app.sh <omr-desktop> <omr> <BUILD.txt> <out.dmg> <out.tar.gz>"

die() {
  echo "build-app.sh: $*" >&2
  exit 1
}

[ "$#" -eq 5 ] || die "$usage"
desktop=$1
cli=$2
notes=$3
case $4 in *.dmg) ;; *) die "$4: the disk image's name must end in .dmg" ;; esac
case $5 in *.tar.gz) ;; *) die "$5: the archive's name must end in .tar.gz" ;; esac

root=$(cd "$(dirname "$0")/../.." && pwd)
icon=$root/packaging/macos/Mizan.icns
template=$root/packaging/macos/Info.plist.in
ofl=$root/crates/shell-slint/ui/assets/fonts/OFL.txt

# An output file's absolute path; its folder must exist.
out_path() {
  local dir
  dir=$(cd "$(dirname "$1")" && pwd) || die "$(dirname "$1"): no such folder"
  printf '%s/%s\n' "$dir" "$(basename "$1")"
}
dmg=$(out_path "$4")
tgz=$(out_path "$5")

for f in "$desktop" "$cli" "$notes" "$template" "$ofl"; do
  [ -f "$f" ] || die "$f: no such file"
done
[ -f "$icon" ] || die "$icon is missing: make it with cargo run -p shell-slint --example brand_icons"
[ "$(head -c 4 "$icon")" = icns ] || die "$icon is not an icon file (.icns)"

# The app's version is [workspace.package] version in Cargo.toml, read as scripts/release-tag.sh
# reads it. Info.plist takes three numbers there.
version=$(sed -n '/^\[workspace\.package\]/,/^\[/s/^version = "\([^"]*\)"$/\1/p' "$root/Cargo.toml")
[ -n "$version" ] || die "no version in [workspace.package] of Cargo.toml"
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] ||
  die "the workspace version $version is not three numbers, as Info.plist needs"

# Both programs must hold both architectures.
for f in "$desktop" "$cli"; do
  archs=$(lipo -archs "$f") || die "$f is not a Mac program"
  for arch in arm64 x86_64; do
    case " $archs " in
      *" $arch "*) ;;
      *) die "$f has no $arch code (lipo finds: $archs)" ;;
    esac
  done
done

tmp=${TMPDIR:-/tmp}
work=$(mktemp -d "${tmp%/}/mizan-app.XXXXXX")
mounted=
cleanup() {
  if [ -n "$mounted" ]; then
    hdiutil detach -force "$mounted" >/dev/null 2>&1 || true
  fi
  rm -rf "$work"
}
trap cleanup EXIT

# hdiutil fails now and then with "Resource busy" on hosted Macs: up to five tries.
retry() {
  local n=1
  until "$@"; do
    if [ "$n" -ge 5 ]; then
      echo "build-app.sh: $1 failed $n times" >&2
      return 1
    fi
    echo "build-app.sh: $* failed (try $n of 5); trying again in 5 seconds" >&2
    n=$((n + 1))
    sleep 5
  done
}

# The bundle. Its program is Contents/MacOS/Mizan, so macOS shows Mizan in the app menu.
app=$work/Mizan.app
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$desktop" "$app/Contents/MacOS/Mizan"
cp "$icon" "$app/Contents/Resources/Mizan.icns"
sed "s/@VERSION@/$version/g" "$template" > "$app/Contents/Info.plist"
if grep -q '@[A-Z_]*@' "$app/Contents/Info.plist"; then
  die "Info.plist.in has a placeholder this script does not fill"
fi
plutil -lint "$app/Contents/Info.plist"
# The keys the app must have and those it must never have (Info.plist.in says why), as text and
# as macOS reads them.
bash "$root/packaging/macos/check-info-plist.sh" "$app/Contents/Info.plist" ||
  die "the app's Info.plist fails check-info-plist.sh (above): fix packaging/macos/Info.plist.in"
# Folders and the program 755, the other files 644.
chmod 755 "$app/Contents/MacOS/Mizan"
chmod -R u=rwX,go=rX "$app"

# Ad-hoc signatures: the command line, then the bundle. codesign signs a bundle's own program,
# Contents/MacOS/Mizan, as part of the bundle (the bundle holds no other code), and the bundle's
# signature also seals Info.plist and the icon. Apple silicon runs no code without a valid
# signature.
cp "$cli" "$work/omr"
chmod 755 "$work/omr"
for code in "$work/omr" "$app"; do
  codesign --force --sign - --timestamp=none "$code"
done
for code in "$app" "$work/omr"; do
  codesign --verify --strict --verbose=2 "$code"
done
codesign --display --verbose=2 "$app"

# The disk image: the app (ditto copies a bundle whole, its seal intact), the two text files and a
# link to Applications to drag the app onto.
stage=$work/image
mkdir "$stage"
ditto "$app" "$stage/Mizan.app"
cp "$ofl" "$stage/OFL.txt"
cp "$notes" "$stage/BUILD.txt"
chmod 644 "$stage/OFL.txt" "$stage/BUILD.txt"
ln -s /Applications "$stage/Applications"
retry hdiutil create -volname Mizan -srcfolder "$stage" -ov -format UDZO "$dmg"
hdiutil verify "$dmg"

# Open the image as a Mac user would, and check what is inside.
mnt=$work/mounted
mkdir "$mnt"
retry hdiutil attach -nobrowse -noautoopen -readonly -mountpoint "$mnt" "$dmg"
mounted=$mnt
ls -l "$mnt"
codesign --verify --strict --verbose=2 "$mnt/Mizan.app"
[ "$(readlink "$mnt/Applications")" = /Applications ] || die "the image's Applications link is wrong"
[ -f "$mnt/OFL.txt" ] && [ -f "$mnt/BUILD.txt" ] || die "the image lacks OFL.txt or BUILD.txt"
retry hdiutil detach "$mnt" || hdiutil detach -force "$mnt"
mounted=

# The command line's archive: one folder named after it, entries owned by root, none of macOS's
# own metadata (no ._ files, no extended attributes), and only options macOS's tar (bsdtar) has.
base=$(basename "$tgz" .tar.gz)
mkdir -p "$work/archive/$base"
cp "$work/omr" "$work/archive/$base/omr"
cp "$ofl" "$work/archive/$base/OFL.txt"
cp "$notes" "$work/archive/$base/BUILD.txt"
chmod 755 "$work/archive/$base" "$work/archive/$base/omr"
chmod 644 "$work/archive/$base/OFL.txt" "$work/archive/$base/BUILD.txt"
tar -C "$work/archive" --uid 0 --gid 0 --numeric-owner --no-mac-metadata --no-xattrs \
  -czf "$tgz" "$base"
listing=$(tar -tzf "$tgz" | sed 's:/$::' | sort)
expected=$(printf '%s\n' "$base" "$base/BUILD.txt" "$base/OFL.txt" "$base/omr" | sort)
[ "$listing" = "$expected" ] || die "the archive holds other entries than expected: $listing"
# The program as a user unpacks it: its signature still valid (both halves; running it checks
# only this Mac's), and still executable.
mkdir "$work/unpacked"
tar -C "$work/unpacked" -xzf "$tgz"
codesign --verify --strict --verbose=2 "$work/unpacked/$base/omr"
"$work/unpacked/$base/omr" --version

ls -l "$dmg" "$tgz"
