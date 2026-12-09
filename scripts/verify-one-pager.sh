#!/usr/bin/env bash
#
# Content check for the IT one-pager, "HEIC Image Converter".
#
# The one-pager is the page university central IT reads before it allows the
# binary on staff machines. This script checks the committed text alone: it
# needs no artifact and no network. It fails closed on the first broken rule and
# names the rule, so a drifted page is a named failure rather than a diff to
# read. scripts/ci.sh trust is expected to call it.
#
# Usage: scripts/verify-one-pager.sh [--source <path>]
#        scripts/verify-one-pager.sh --selftest
#
# Exit: 0 when every rule passes, 1 on the first failed rule, 2 on a usage
# error. A usage error is exit 2 so a mistyped command is never mistaken for a
# page that failed a rule.
#
# Assertions, in spec order (feature 06 §3):
#   1. source exists, is a regular file, and is at most 130 lines
#   2. exactly eight `## ` headings, each §1 heading exactly once
#   3. every required phrase present as literal plain text
#   4. no banned pattern: a 64-hex digest, a versioned artifact filename,
#      `sudo`, a sandbox-disabling instruction, or a placeholder `Contact:`
#
# Assertions 5–8 (backticked paths, fenced `sh` blocks, the notices' `Alpha
# position:` line, and the success summary) belong to a later task; they slot
# into check_content below, in the same order.

set -euo pipefail

script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd -- "$script_dir/.." && pwd)"

MAX_LINES=130

REQUIRED_HEADINGS=(
  'What this is'
  'What it does'
  'What it writes and where'
  'The network claim'
  'Licences'
  'How to run it'
  'How to check it yourself'
  'What this build does not promise'
)

REQUIRED_PHRASES=(
  'io.darticus.heicconverter'
  'next to the originals'
  'not modified'
  'AF_INET'
  'AF_INET6'
  'docs/verification/2026-12-08/NETWORK.md'
  'GPL-3.0-or-later'
  '/usr/share/doc/heic-image-converter/'
  '--appimage-extract-and-run'
  'sha256sum'
  'no admin'
  'x86-64'
  '2.39'
  'not a public release'
  'Contact:'
)

usage() {
  cat <<'EOF'
Usage: scripts/verify-one-pager.sh [--source <path>]
       scripts/verify-one-pager.sh --selftest

Check the IT one-pager's text rules: line cap, the eight headings, the required
phrases, and the banned patterns (a 64-hex digest, a versioned artifact
filename, sudo, a sandbox-disabling instruction, a placeholder Contact:).

  --source <path>  Check this file instead of IT-ONE-PAGER.md at the repository
                   root. The default is resolved from this script's location,
                   not the caller's working directory
  --selftest       Write a minimal page that satisfies the rules in a temp
                   directory, prove it passes, then prove four mutations fail
                   by rule name: a removed heading, a ninth `## ` section, a
                   removed required phrase, and an added `sudo` line
  -h, --help       Show this help and exit

The check reads committed text only; it needs no artifact and no network.
Exit 0 passes, 1 fails a rule naming it, 2 is a usage error.
EOF
}

fail() {
  printf 'one-pager: %s: %s\n' "$1" "$2" >&2
  exit 1
}

assert_source_present() {
  local file=$1 label=$2 lines

  if [[ ! -e "$file" ]]; then
    fail "source" "$label does not exist (looked at $file)"
  fi
  if [[ ! -f "$file" ]]; then
    fail "source" "$label is not a regular file ($file)"
  fi

  lines="$(awk 'END { print NR }' "$file")"
  if (( lines > MAX_LINES )); then
    fail "line cap" "$label has $lines lines; the cap is $MAX_LINES"
  fi
}

assert_headings() {
  local file=$1 label=$2 count heading occurrence

  count="$(awk '/^## / { n++ } END { print n + 0 }' "$file")"
  if [[ "$count" -ne "${#REQUIRED_HEADINGS[@]}" ]]; then
    fail "headings" "$label has $count '## ' headings; expected exactly ${#REQUIRED_HEADINGS[@]}"
  fi

  for heading in "${REQUIRED_HEADINGS[@]}"; do
    occurrence="$(awk -v want="## $heading" '$0 == want { n++ } END { print n + 0 }' "$file")"
    if [[ "$occurrence" -ne 1 ]]; then
      fail "headings" "$label must contain the heading '## $heading' exactly once; found $occurrence"
    fi
  done
}

assert_required_phrases() {
  local file=$1 label=$2 phrase

  for phrase in "${REQUIRED_PHRASES[@]}"; do
    if ! grep -qF -- "$phrase" "$file"; then
      fail "required phrase" "$label is missing the required text \"$phrase\""
    fi
  done
}

assert_contact_not_placeholder() {
  local file=$1 label=$2

  if ! awk '
    /Contact:/ {
      value = $0
      sub(/.*Contact:[[:space:]]*/, "", value)
      lower = tolower(value)
      if (lower ~ /tbd/ || lower ~ /todo/ || lower ~ /example/ || value ~ /<[^>]*>/) {
        bad = 1
      }
    }
    END { exit bad ? 1 : 0 }
  ' "$file"; then
    fail "banned pattern" "$label has a placeholder Contact: value; name the person or team handing the build over"
  fi
}

assert_banned_patterns() {
  local file=$1 label=$2

  # 64 hex characters in any case, with an optional space between each byte pair.
  local digest_re='([0-9a-fA-F]{2} ?){32}'
  if grep -qE -- "$digest_re" "$file"; then
    fail "banned pattern" "$label contains a 64-hex digest; refer to the .sha256 file that came with the build instead"
  fi

  local artifact_re='heic-image-converter-[0-9][0-9]*\.[0-9][0-9]*\.[0-9][0-9]*-x86_64\.AppImage'
  if grep -qE -- "$artifact_re" "$file"; then
    fail "banned pattern" "$label contains a versioned artifact filename; refer to the version in the file name instead"
  fi

  local sudo_re='(^|[^[:alnum:]_])sudo([^[:alnum:]_]|$)'
  if grep -qE -- "$sudo_re" "$file"; then
    fail "banned pattern" "$label contains a sudo invocation; the app needs no admin rights"
  fi

  if grep -qF -- 'WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS' "$file"; then
    fail "banned pattern" "$label contains WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS"
  fi

  if grep -qF -- '--no-sandbox' "$file"; then
    fail "banned pattern" "$label contains --no-sandbox"
  fi

  assert_contact_not_placeholder "$file" "$label"
}

check_content() {
  local file=$1 label=$2

  assert_source_present "$file" "$label"
  assert_headings "$file" "$label"
  assert_required_phrases "$file" "$label"
  assert_banned_patterns "$file" "$label"

  # Assertions 5–8 land here in Task 2, in spec order:
  #   check_backticked_paths "$file" "$label"
  #   check_shell_blocks "$file" "$label"
  #   check_alpha_position "$file" "$label" "$notices"
  #   printf 'one-pager: 8 sections, %s lines, %s words, %s shell blocks\n' ...
}

run_selftest() (
  set -euo pipefail

  local dir
  dir="$(mktemp -d "${TMPDIR:-/tmp}/verify-one-pager.XXXXXX")"
  trap 'rm -rf -- "$dir"' EXIT

  cat >"$dir/page.md" <<'PAGE'
# HEIC Image Converter — the IT one-pager

## What this is

HEIC Image Converter converts HEIC photos to JPEG from a desktop app that runs
entirely on the machine. This build is for Linux x86-64 and is an alpha; it is
not a public release.

Contact: the departmental IT team

## What it does

It reads HEIC photos, walks folder trees recursively, mirrors the structure, and
offers four plain-language quality presets.

## What it writes and where

Outputs go next to the originals. The originals are not modified, moved, or
deleted. Settings live in
${XDG_CONFIG_HOME:-~/.config}/io.darticus.heicconverter/settings.json.

## The network claim

The app has no upload path and opens no AF_INET or AF_INET6 socket during a
conversion; the full capture is in docs/verification/2026-12-08/NETWORK.md.

## Licences

The application is GPL-3.0-or-later, and the notice set travels inside the file
under /usr/share/doc/heic-image-converter/.

## How to run it

Make it executable and run it; no admin password is needed. The fallback when
FUSE is absent is --appimage-extract-and-run on x86-64 Linux with glibc 2.39.

## How to check it yourself

Compare the file's sha256sum with the .sha256 file that came with it.

## What this build does not promise

Linux only, no installer, and no auto-update.
PAGE

  awk '$0 != "## Licences"' "$dir/page.md" >"$dir/removed-heading.md"
  {
    cat "$dir/page.md"
    printf '\n## Extra section\n\nThis section should not be here.\n'
  } >"$dir/ninth-section.md"
  sed 's/not modified/unmodified/' "$dir/page.md" >"$dir/removed-phrase.md"
  {
    cat "$dir/page.md"
    printf '\nRun it: sudo ./heic-image-converter.AppImage\n'
  } >"$dir/added-sudo.md"

  local cases=0

  run_case() {
    local name=$1 expect=$2 file=$3
    local output status=0 rule="" observed

    output="$(check_content "$file" "selftest fixture" 2>&1)" || status=$?
    if [[ "$status" -eq 0 ]]; then
      observed="pass"
    else
      rule="$(awk '
        /^one-pager: / {
          line = $0
          sub(/^one-pager: /, "", line)
          sub(/:.*/, "", line)
          print line
          exit
        }
      ' <<<"$output")"
      observed="fail(rule=${rule:-unknown})"
    fi

    cases=$((cases + 1))
    if [[ "$observed" != "$expect" ]]; then
      printf '%s\n' "$output" >&2
      printf 'selftest: %s expected %s, observed %s\n' "$name" "$expect" "$observed" >&2
      exit 1
    fi
    printf 'selftest: %s expect=%s observed=%s\n' "$name" "$expect" "$observed"
  }

  run_case fixture pass "$dir/page.md"
  run_case removed-heading 'fail(rule=headings)' "$dir/removed-heading.md"
  run_case ninth-section 'fail(rule=headings)' "$dir/ninth-section.md"
  run_case removed-phrase 'fail(rule=required phrase)' "$dir/removed-phrase.md"
  run_case added-sudo 'fail(rule=banned pattern)' "$dir/added-sudo.md"

  printf 'selftest: %s cases passed\n' "$cases"
  echo "selftest: PASS"
)

source_path=""
selftest_requested=0

while [[ "$#" -gt 0 ]]; do
  case "$1" in
    --source)
      if [[ "$#" -lt 2 || -z "$2" ]]; then
        printf 'one-pager: --source needs a path\n' >&2
        usage >&2
        exit 2
      fi
      source_path=$2
      shift 2
      ;;
    --source=*)
      source_path=${1#--source=}
      if [[ -z "$source_path" ]]; then
        printf 'one-pager: --source needs a path\n' >&2
        usage >&2
        exit 2
      fi
      shift
      ;;
    --selftest)
      selftest_requested=1
      shift
      ;;
    -h | --help)
      usage
      exit 0
      ;;
    *)
      printf 'one-pager: unknown argument: %s\n' "$1" >&2
      usage >&2
      exit 2
      ;;
  esac
done

if [[ "$selftest_requested" -eq 1 ]]; then
  if [[ -n "$source_path" ]]; then
    printf 'one-pager: --selftest takes no --source; it writes its own fixture\n' >&2
    usage >&2
    exit 2
  fi
  run_selftest
  exit 0
fi

if [[ -z "$source_path" ]]; then
  source_label="IT-ONE-PAGER.md"
  source_path="$repo_root/$source_label"
else
  source_label="$source_path"
fi

check_content "$source_path" "$source_label"
