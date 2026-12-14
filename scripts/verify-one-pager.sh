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
# Usage: scripts/verify-one-pager.sh [--source <path>] [--notices <path>]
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
#   4. no banned pattern: a 64-hex digest, a versioned AppImage or Windows zip
#      filename, `sudo`, a sandbox-disabling instruction, or a placeholder
#      `Contact:`
#   5. every relative repository path cited in backticks exists on disk
#   6. every shell block (info string sh, bash, shell, zsh, dash, or ksh)
#      passes `bash -n`; every fence starts in column 0, a line closes a fence
#      only with at least the opening backtick count and nothing but spaces or
#      tabs after it, and the number of shell fences seen equals the number of
#      blocks handed to `bash -n`
#   7. the notices file carries exactly one `Alpha position:` line, and the
#      page carries that line whole
#   8. on success, print the summary line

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
  'Windows x64'
  'Windows 10/11 x64'
  'WebView2'
  'Visual C++'
  '%APPDATA%\io.darticus.heicconverter\settings.json'
  'Get-FileHash'
  '### Windows'
)

usage() {
  cat <<'EOF'
Usage: scripts/verify-one-pager.sh [--source <path>] [--notices <path>]
       scripts/verify-one-pager.sh --selftest

Check the IT one-pager's text rules: line cap, the eight headings, the required
phrases, the banned patterns (a 64-hex digest, a versioned AppImage or Windows
zip filename, sudo, a sandbox-disabling instruction, a placeholder Contact:),
backticked repository paths, fenced shell blocks, and the notices'
`Alpha position:` line.

  --source <path>   Check this file instead of IT-ONE-PAGER.md at the repository
                    root. The default is resolved from this script's location,
                    not the caller's working directory
  --notices <path>  Read the `Alpha position:` line from this file instead of
                    THIRD-PARTY-NOTICES.md at the repository root
  --selftest        Write a minimal page and notices file that satisfy the rules
                    in a temp directory, prove the pair passes, then prove
                    twenty cases behave as named (one passing fixture and
                    nineteen mutations): a removed heading, a ninth `## `
                    section, a removed required phrase, removed `WebView2`,
                    every `### Windows` deleted, an added `sudo` line, a page
                    one line over the cap, a missing or mismatched
                    `Alpha position:` line, a backticked path that does not
                    exist, an indented fence, an unterminated shell fence, a
                    fence-looking line inside a block, `sh extra`, `bash`, and
                    `SH` language aliases, an appended versioned Windows zip
                    filename, and an unterminated non-shell fence must fail by
                    rule name; a closing fence with trailing spaces, and a
                    four-backtick close of a three-backtick block, must still
                    pass
  -h, --help        Show this help and exit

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
      if (value == "" || value ~ /^</ || lower ~ /tbd/ || lower ~ /todo/ || lower ~ /example/) {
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

  # 64 hex characters in any case, with any run of whitespace between byte
  # pairs — two spaces, tabs, and a line break included.
  local digest_re='([0-9a-fA-F]{2}[[:space:]]*){32}'
  local flattened
  flattened="$(tr '\n' ' ' <"$file")"
  if grep -qE -- "$digest_re" <<<"$flattened"; then
    fail "banned pattern" "$label contains a 64-hex digest; refer to the .sha256 file that came with the build instead"
  fi

  local artifact_re='heic-image-converter-[0-9][0-9]*\.[0-9][0-9]*\.[0-9][0-9]*-x86_64\.AppImage'
  if grep -qE -- "$artifact_re" "$file"; then
    fail "banned pattern" "$label contains a versioned artifact filename; refer to the version in the file name instead"
  fi

  local windows_zip_re='heic-image-converter-[0-9]+\.[0-9]+\.[0-9]+-windows-x64\.zip'
  if grep -qE -- "$windows_zip_re" "$file"; then
    fail "banned pattern" "$label contains a versioned Windows zip filename; refer to the version in the file name instead"
  fi

  local sudo_re='(^|[^[:alnum:]_])sudo([^[:alnum:]_]|$)'
  if grep -qiE -- "$sudo_re" "$file"; then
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

check_backticked_paths() {
  local file=$1 label=$2 token path

  while IFS= read -r token; do
    path=${token%%[[:space:]]*}
    case "$path" in
      docs/* | scripts/* | src-tauri/*)
        if [[ ! -e "$repo_root/$path" ]]; then
          fail "repository path" "$label cites '$path' in backticks, but $repo_root/$path does not exist"
        fi
        ;;
    esac
  done < <(grep -oE '`[^`]+`' "$file" | sed 's/^`//; s/`$//' || true)
}

SHELL_BLOCK_COUNT=0

check_shell_blocks() {
  local file=$1 label=$2
  local tmp list kind arg1 arg2 count=0 sh_fences=0 parse_status detail

  tmp="$(mktemp -d "${TMPDIR:-/tmp}/verify-one-pager.XXXXXX")"
  list="$tmp/blocks.list"

  # A fence line is deliberately allowed only in column 0. Markdown treats one
  # to three leading spaces as a valid fence and four or more as an indented
  # code block; in every case a renderer shows code this script did not parse,
  # so an indented fence is a page defect rather than a block to skip. The open
  # fence is tracked (language and backtick count) so a block that never closes
  # fails at EOF naming the line it opened on, and so a line starting with
  # backticks only closes when it carries at least as many backticks as the
  # opening fence and nothing but spaces or tabs after them. Shell languages are
  # sh, bash, shell, zsh, dash, and ksh, taken from the first word of the info
  # string and lowercased; anything else is prose. The count of shell fences
  # seen is compared with the blocks actually handed to `bash -n`.
  if ! awk -v outdir="$tmp" '
    function defect(rule, lineno, detail) {
      printf "ERROR\t%s\t%d\t%s\n", rule, lineno, detail
      errors = 1
    }
    function tick_count(s,   n) {
      n = 0
      while (substr(s, n + 1, 1) == "`") n++
      return n
    }
    function closes_fence(s, ticks,   n) {
      n = tick_count(s)
      if (n < ticks) return 0
      return (substr(s, n + 1) ~ /^[ \t]*$/)
    }
    function info_word(s,   w) {
      sub(/^[ \t]+/, "", s)
      w = s
      sub(/[ \t].*$/, "", w)
      return tolower(w)
    }
    function is_shell(word) {
      return (word == "sh" || word == "bash" || word == "shell" || word == "zsh" || word == "dash" || word == "ksh")
    }
    BEGIN { inblock = 0; lang = ""; isshell = 0; start = 0; fence_ticks = 3; blockpath = "" }
    {
      if (!inblock) {
        if ($0 ~ /^[[:space:]]+```/) {
          defect("fence indent", NR, "an indented fence; fenced blocks must start in column 0")
          next
        }
        if ($0 ~ /^```/) {
          inblock = 1
          start = NR
          fence_ticks = tick_count($0)
          lang = info_word(substr($0, fence_ticks + 1))
          isshell = is_shell(lang)
          if (isshell) {
            printf "FENCE\t%d\n", NR
            blockpath = outdir "/block-" NR ".sh"
            printf "" > blockpath
          }
          next
        }
        next
      }
      if ($0 ~ /^[[:space:]]+```/) {
        defect("fence indent", NR, "an indented fence while the fence opened at line " start " is still open; fenced blocks must start in column 0")
        next
      }
      if (closes_fence($0, fence_ticks)) {
        if (isshell) {
          close(blockpath)
          printf "BLOCK\t%d\t%s\n", start, blockpath
        }
        inblock = 0
        lang = ""
        isshell = 0
        start = 0
        fence_ticks = 3
        blockpath = ""
        next
      }
      if (isshell) {
        print $0 > blockpath
      }
    }
    END {
      if (inblock) {
        described = (lang == "" ? "fence" : "`" lang "` fence")
        defect("unterminated fence", start, described " opened here is never closed")
      }
      exit errors ? 1 : 0
    }
  ' "$file" >"$list"; then
    while IFS=$'\t' read -r kind arg1 arg2 detail; do
      [[ "$kind" == "ERROR" ]] || continue
      rm -rf -- "$tmp"
      fail "$arg1" "$label: line $arg2: $detail"
    done <"$list"
    rm -rf -- "$tmp"
    fail "shell block" "$label fence extraction failed without naming a rule"
  fi

  while IFS=$'\t' read -r kind arg1 arg2; do
    case "$kind" in
      BLOCK)
        count=$((count + 1))
        parse_status=0
        detail="$(bash -n "$arg2" 2>&1)" || parse_status=$?
        if (( parse_status != 0 )); then
          detail="$(awk 'NF { print; exit }' <<<"$detail")"
          rm -rf -- "$tmp"
          fail "shell block" "$label has a fenced shell block starting at line $arg1 that bash -n cannot parse${detail:+: $detail}"
        fi
        ;;
      FENCE)
        sh_fences=$((sh_fences + 1))
        ;;
    esac
  done <"$list"

  rm -rf -- "$tmp"

  if (( sh_fences != count )); then
    fail "shell block count" "$label has $sh_fences fenced shell blocks but $count reached bash -n; refusing to certify a page with a skipped block"
  fi

  SHELL_BLOCK_COUNT=$count
}

check_alpha_position() {
  local file=$1 label=$2 notices=$3 notices_label=$4
  local count line

  if [[ ! -e "$notices" ]]; then
    fail "alpha position" "notices file $notices_label ($notices) does not exist"
  fi
  if [[ ! -f "$notices" ]]; then
    fail "alpha position" "notices file $notices_label ($notices) is not a regular file"
  fi

  count="$(grep -c '^Alpha position:' "$notices" || true)"
  count="${count:-0}"

  if [[ "$count" -eq 0 ]]; then
    fail "alpha position" "no line beginning 'Alpha position:' in $notices_label ($notices)"
  fi
  if [[ "$count" -gt 1 ]]; then
    fail "alpha position" "$count lines beginning 'Alpha position:' in $notices_label ($notices); exactly one is required"
  fi

  line="$(grep -m1 '^Alpha position:' "$notices")"
  if ! grep -qxF -- "$line" "$file"; then
    fail "alpha position" "the 'Alpha position:' line from $notices_label ($notices) does not appear verbatim in $label"
  fi
}

check_content() {
  local file=$1 label=$2 notices=$3 notices_label=$4
  local lines words

  assert_source_present "$file" "$label"
  assert_headings "$file" "$label"
  assert_required_phrases "$file" "$label"
  assert_banned_patterns "$file" "$label"
  check_backticked_paths "$file" "$label"
  check_shell_blocks "$file" "$label"
  check_alpha_position "$file" "$label" "$notices" "$notices_label"

  lines="$(awk 'END { print NR }' "$file")"
  words="$(wc -w <"$file" | tr -d '[:space:]')"
  printf 'one-pager: %s sections, %s lines, %s words, %s shell blocks\n' \
    "${#REQUIRED_HEADINGS[@]}" "$lines" "$words" "$SHELL_BLOCK_COUNT"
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
entirely on the machine. This build is for Linux x86-64 and Windows x64 and is
an alpha; it is not a public release.

Contact: the departmental IT team

## What it does

It reads HEIC photos, walks folder trees recursively, mirrors the structure, and
offers four plain-language quality presets.

## What it writes and where

Outputs go next to the originals. The originals are not modified, moved, or
deleted. Settings live in
${XDG_CONFIG_HOME:-~/.config}/io.darticus.heicconverter/settings.json. On
Windows they live in %APPDATA%\io.darticus.heicconverter\settings.json.

## The network claim

The app has no upload path and opens no AF_INET or AF_INET6 socket during a
conversion; the full capture is in docs/verification/2026-12-08/NETWORK.md.

## Licences

The application is GPL-3.0-or-later, and the notice set travels inside the file
under /usr/share/doc/heic-image-converter/.

Alpha position: fixture alpha line, copied verbatim from the notices file.

## How to run it

Make it executable and run it; no admin password is needed. The fallback when
FUSE is absent is --appimage-extract-and-run on x86-64 Linux with glibc 2.39.

### Windows

Extract the zip and double-click the exe on Windows 10/11 x64. WebView2
Evergreen and the Microsoft Visual C++ 2015–2022 Redistributable (x64) are
required.

## How to check it yourself

Compare the file's sha256sum with the .sha256 file that came with it.

```sh
sha256sum --version
```

### Windows

Compare the zip's Get-FileHash output with the .sha256 file that came with it:

```powershell
$hash = (Get-FileHash -Path C:\Users\staff\Downloads\heic-image-converter-windows-x64.zip -Algorithm SHA256).Hash
```

## What this build does not promise

Linux only, no installer, and no auto-update.
PAGE

  cat >"$dir/notices.md" <<'NOTICES'
Fixture third-party notices.

Alpha position: fixture alpha line, copied verbatim from the notices file.

That line is the fixture's licence position.
NOTICES

  cat >"$dir/notices-no-marker.md" <<'NOTICES'
Fixture third-party notices with no position marker.

The position line is missing on purpose.
NOTICES

  awk '$0 != "## Licences"' "$dir/page.md" >"$dir/removed-heading.md"
  {
    cat "$dir/page.md"
    printf '\n## Extra section\n\nThis section should not be here.\n'
  } >"$dir/ninth-section.md"
  sed 's/not modified/unmodified/' "$dir/page.md" >"$dir/removed-phrase.md"
  sed 's/WebView2//g' "$dir/page.md" >"$dir/removed-webview2.md"
  awk '$0 != "### Windows"' "$dir/page.md" >"$dir/removed-windows-heading.md"
  {
    cat "$dir/page.md"
    printf '\nRun it: sudo ./heic-image-converter.AppImage\n'
  } >"$dir/added-sudo.md"
  {
    cat "$dir/page.md"
    printf '\nDownload heic-image-converter-0.1.0-windows-x64.zip\n'
  } >"$dir/versioned-windows-zip.md"

  local base_lines pad
  base_lines="$(awk 'END { print NR }' "$dir/page.md")"
  {
    cat "$dir/page.md"
    for ((pad = base_lines; pad < MAX_LINES + 1; pad++)); do
      printf 'Filler line %d.\n' "$pad"
    done
  } >"$dir/over-cap.md"

  sed 's/copied verbatim from/copied word-for-word from/' \
    "$dir/page.md" >"$dir/wrong-position.md"

  {
    cat "$dir/page.md"
    printf '\nThis page cites `docs/this-path-does-not-exist.md` for detail.\n'
  } >"$dir/missing-path.md"

  awk '
    /^```sh$/ {
      print " ```sh"
      print "this is not valid shell (("
      next
    }
    { print }
  ' "$dir/page.md" >"$dir/indented-fence.md"

  awk '/^```$/ { next } { print }' \
    "$dir/page.md" >"$dir/unterminated-fence.md"

  awk '
    /^sha256sum --version$/ {
      print "echo harmless"
      print "```sh"
      print "this is not valid shell (("
      next
    }
    { print }
  ' "$dir/page.md" >"$dir/backticks-in-block.md"

  local entry name fence
  local -a language_mutations=(
    'sh-extra:```sh extra'
    'bash:```bash'
    'upper-SH:```SH'
  )
  for entry in "${language_mutations[@]}"; do
    name=${entry%%:*}
    fence=${entry#*:}
    awk -v open="$fence" '
      /^```sh$/ { print open; next }
      /^sha256sum --version$/ { print "this is not valid shell (("; next }
      { print }
    ' "$dir/page.md" >"$dir/$name.md"
  done

  awk '/^```$/ { print "```   "; next } { print }' \
    "$dir/page.md" >"$dir/closing-trailing-spaces.md"

  awk '/^```$/ { print "````"; next } { print }' \
    "$dir/page.md" >"$dir/closing-four-backticks.md"

  awk '{ print } END { print "```text" }' \
    "$dir/page.md" >"$dir/unclosed-text-fence.md"

  local cases=0

  observed_for() {
    local file=$1 notices=$2
    local -n observed_ref=$3 raw_ref=$4
    local status=0 rule=""

    raw_ref="$(check_content "$file" "selftest fixture" "$notices" "$notices" 2>&1)" || status=$?
    if [[ "$status" -eq 0 ]]; then
      observed_ref="pass"
    else
      rule="$(awk '
        /^one-pager: / {
          line = $0
          sub(/^one-pager: /, "", line)
          sub(/:.*/, "", line)
          print line
          exit
        }
      ' <<<"$raw_ref")"
      observed_ref="fail(rule=${rule:-unknown})"
    fi
  }

  run_case() {
    local name=$1 expect=$2 file=$3
    local observed raw

    observed_for "$file" "$dir/notices.md" observed raw

    cases=$((cases + 1))
    if [[ "$observed" != "$expect" ]]; then
      printf '%s\n' "$raw" >&2
      printf 'selftest: %s expected %s, observed %s\n' "$name" "$expect" "$observed" >&2
      exit 1
    fi
    printf 'selftest: %s expect=%s observed=%s\n' "$name" "$expect" "$observed"
  }

  run_licence_case() {
    local expect='fail(rule=alpha position)'
    local observed_a raw_a observed_b raw_b

    observed_for "$dir/page.md" "$dir/notices-no-marker.md" observed_a raw_a
    observed_for "$dir/wrong-position.md" "$dir/notices.md" observed_b raw_b

    cases=$((cases + 1))
    if [[ "$observed_a" != "$expect" || "$observed_b" != "$expect" ]]; then
      printf '%s\n%s\n' "$raw_a" "$raw_b" >&2
      printf 'selftest: alpha-position expected %s for both a notices file without the marker and a page whose line differs; observed %s and %s\n' \
        "$expect" "$observed_a" "$observed_b" >&2
      exit 1
    fi
    printf 'selftest: alpha-position expect=%s observed=%s (notices without marker; page line differs from notices)\n' \
      "$expect" "$expect"
  }

  run_case fixture pass "$dir/page.md"
  run_case removed-heading 'fail(rule=headings)' "$dir/removed-heading.md"
  run_case ninth-section 'fail(rule=headings)' "$dir/ninth-section.md"
  run_case removed-phrase 'fail(rule=required phrase)' "$dir/removed-phrase.md"
  run_case removed-webview2 'fail(rule=required phrase)' "$dir/removed-webview2.md"
  run_case removed-windows-heading 'fail(rule=required phrase)' "$dir/removed-windows-heading.md"
  run_case added-sudo 'fail(rule=banned pattern)' "$dir/added-sudo.md"
  run_case versioned-windows-zip 'fail(rule=banned pattern)' "$dir/versioned-windows-zip.md"
  run_case over-cap 'fail(rule=line cap)' "$dir/over-cap.md"
  run_licence_case
  run_case missing-path 'fail(rule=repository path)' "$dir/missing-path.md"
  run_case indented-fence 'fail(rule=fence indent)' "$dir/indented-fence.md"
  run_case unterminated-fence 'fail(rule=unterminated fence)' "$dir/unterminated-fence.md"
  run_case backticks-in-block 'fail(rule=shell block)' "$dir/backticks-in-block.md"
  run_case sh-extra 'fail(rule=shell block)' "$dir/sh-extra.md"
  run_case bash 'fail(rule=shell block)' "$dir/bash.md"
  run_case upper-SH 'fail(rule=shell block)' "$dir/upper-SH.md"
  run_case closing-trailing-spaces pass "$dir/closing-trailing-spaces.md"
  run_case closing-four-backticks pass "$dir/closing-four-backticks.md"
  run_case unclosed-text-fence 'fail(rule=unterminated fence)' "$dir/unclosed-text-fence.md"

  printf 'selftest: %s cases passed\n' "$cases"
  echo "selftest: PASS"
)

source_path=""
notices_path=""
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
    --notices)
      if [[ "$#" -lt 2 || -z "$2" ]]; then
        printf 'one-pager: --notices needs a path\n' >&2
        usage >&2
        exit 2
      fi
      notices_path=$2
      shift 2
      ;;
    --notices=*)
      notices_path=${1#--notices=}
      if [[ -z "$notices_path" ]]; then
        printf 'one-pager: --notices needs a path\n' >&2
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
  if [[ -n "$source_path" || -n "$notices_path" ]]; then
    printf 'one-pager: --selftest takes no --source or --notices; it writes its own fixtures\n' >&2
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

if [[ -z "$notices_path" ]]; then
  notices_label="THIRD-PARTY-NOTICES.md"
  notices_path="$repo_root/$notices_label"
else
  notices_label="$notices_path"
fi

check_content "$source_path" "$source_label" "$notices_path" "$notices_label"
