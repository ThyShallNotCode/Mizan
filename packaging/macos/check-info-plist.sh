#!/usr/bin/env bash
# Checks the Info.plist of Mizan.app, by default its template packaging/macos/Info.plist.in.
# The test the_mac_app_says_why_it_asks_for_files_in_plain_words, in
# crates/shell-slint/tests/req_plain_words.rs, checks the template on every system; build-app.sh
# runs this script on the Info.plist it builds (with plutil, on a Mac). Info.plist.in says why
# each rule matters. It refuses:
# - a missing or empty reason under a key of $reasons: the text macOS shows when it asks whether
#   Mizan may read files in Desktop, Documents or Downloads, on a USB stick or an external disk,
#   or on a network volume. The app shows it, so it is in plain words: no section sign, code
#   quote, double hyphen, "omr" or crate name (as technical() in crates/shell-slint/src/words.rs,
#   but stricter);
# - NSSupportsAutomaticGraphicsSwitching other than true;
# - any key of $never.
# It reads the file as text with POSIX awk (macOS's awk, mawk and gawk alike). Where plutil is
# (on a Mac), it also checks that macOS reads the file and finds the reasons and the graphics key
# where it looks for them. Runs under the bash 3.2 that macOS ships.
#
# usage: packaging/macos/check-info-plist.sh [<Info.plist>]
set -euo pipefail

reasons="NSDesktopFolderUsageDescription NSDocumentsFolderUsageDescription"
reasons="$reasons NSDownloadsFolderUsageDescription NSRemovableVolumesUsageDescription"
reasons="$reasons NSNetworkVolumesUsageDescription"
never="NSSupportsSuddenTermination NSSupportsAutomaticTermination LSUIElement LSBackgroundOnly"

if [ "$#" -gt 1 ]; then
  echo "usage: packaging/macos/check-info-plist.sh [<Info.plist>]" >&2
  exit 2
fi
plist=${1:-$(dirname "$0")/Info.plist.in}
if [ ! -f "$plist" ]; then
  echo "check-info-plist.sh: $plist: no such file" >&2
  exit 1
fi

bad=0
problem() {
  echo "check-info-plist.sh: $plist: $*" >&2
  bad=1
}

# The file as text, its comments left out. The file comes in on stdin and its name through the
# environment, as awk would read a name with "=" as an assignment and -v takes "\" as an escape.
# The section sign comes in as UTF-8 bytes, so this script stays ASCII.
section=$(printf '\302\247')
if ! LC_ALL=C PLIST=$plist awk -v reasons="$reasons" -v never="$never" -v section="$section" '
function problem(msg) {
  print "check-info-plist.sh: " ENVIRON["PLIST"] ": " msg
  bad = 1
}
# The value after <key>name</key>: its kind in `kind` (missing, repeated, string, true or other)
# and, for a string, its text as the result.
function value(name,    tag, i, rest) {
  tag = "<key>" name "</key>"
  i = index(text, tag)
  if (i == 0) { kind = "missing"; return "" }
  rest = substr(text, i + length(tag))
  if (index(rest, tag) > 0) { kind = "repeated"; return "" }
  while (rest != "" && index(" \t\r\n", substr(rest, 1, 1)) > 0)
    rest = substr(rest, 2)
  if (substr(rest, 1, 7) == "<true/>") { kind = "true"; return "" }
  if (substr(rest, 1, 9) == "<string/>") { kind = "string"; return "" }
  if (substr(rest, 1, 8) == "<string>") {
    rest = substr(rest, 9)
    i = index(rest, "</string>")
    if (i > 0) { kind = "string"; return substr(rest, 1, i - 1) }
  }
  kind = "other"
  return ""
}
BEGIN { bad = 0 }
{ raw = raw $0 "\n" }
END {
  while ((i = index(raw, "<!--")) > 0) {
    text = text substr(raw, 1, i - 1)
    raw = substr(raw, i + 4)
    i = index(raw, "-->")
    if (i == 0) {
      problem("a comment never ends")
      raw = ""
    } else {
      raw = substr(raw, i + 3)
    }
  }
  text = text raw
  n = split(reasons, keys, " ")
  for (k = 1; k <= n; k++) {
    s = value(keys[k])
    if (kind == "missing")
      problem("no " keys[k] ": macOS would ask for access without saying why")
    else if (kind == "repeated")
      problem(keys[k] " is there more than once")
    else if (kind != "string")
      problem(keys[k] " is not a string, the reason macOS shows")
    else if (s !~ /[^ \t\r\n]/)
      problem(keys[k] " is empty: macOS would ask for access without saying why")
    else if (index(s, section) > 0 || s ~ /`|--|omr|shell[-_]slint|Q-[0-9]/)
      problem(keys[k] " is not in plain words: " s)
  }
  value("NSSupportsAutomaticGraphicsSwitching")
  if (kind == "missing") {
    m = "a Mac with two graphics chips would run the discrete one while Mizan is open"
    problem("no NSSupportsAutomaticGraphicsSwitching: " m)
  } else if (kind != "true")
    problem("NSSupportsAutomaticGraphicsSwitching is not <true/>")
  n = split(never, keys, " ")
  for (k = 1; k <= n; k++)
    if (index(text, "<key>" keys[k] "</key>") > 0)
      problem("sets " keys[k] ", which Mizan.app must never set")
  exit bad
}' < "$plist" >&2; then
  bad=1
fi

# On a Mac, once the text passes: the same keys as macOS reads them (a key in a nested dict, for
# one, is not where macOS looks).
if [ "$bad" = 0 ] && command -v plutil > /dev/null 2>&1; then
  if ! out=$(plutil -lint "$plist" 2>&1); then
    problem "macOS cannot read it: $out"
  else
    for key in $reasons; do
      if ! out=$(plutil -extract "$key" xml1 -o - "$plist" 2>&1); then
        problem "macOS finds no $key: $out"
      else
        case $out in
          *'<string>'?*'</string>'*) ;;
          *) problem "macOS finds no reason under $key: $out" ;;
        esac
      fi
    done
    if ! out=$(plutil -extract NSSupportsAutomaticGraphicsSwitching xml1 -o - "$plist" 2>&1); then
      problem "macOS finds no NSSupportsAutomaticGraphicsSwitching: $out"
    else
      case $out in
        *'<true/>'*) ;;
        *) problem "macOS does not read NSSupportsAutomaticGraphicsSwitching as true: $out" ;;
      esac
    fi
  fi
fi

if [ "$bad" != 0 ]; then
  exit 1
fi
echo "check-info-plist.sh: $plist: ok"
