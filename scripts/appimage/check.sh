#!/usr/bin/env bash
set -euo pipefail

script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd -- "$script_dir/../.." && pwd)"

glibc_ceiling="2.39"
min_bytes=$((60 * 1000 * 1000))
max_bytes=$((250 * 1000 * 1000))
check_tmp=""
trap '[[ -z "$check_tmp" ]] || rm -rf -- "$check_tmp"' EXIT

notice_doc_dir="usr/share/doc/heic-image-converter"
notice_files=(
  LICENSE
  THIRD-PARTY-NOTICES.md
  THIRD-PARTY-DEPENDENCIES.md
  licenses/README.md
  licenses/SHA256SUMS
  licenses/Apache-2.0.txt
  licenses/GPL-2.0.txt
  licenses/LGPL-3.0.txt
)

usage() {
  cat <<'EOF'
Usage: scripts/appimage/check.sh <path-to-AppImage>
       scripts/appimage/check.sh --dir <extracted-root>
       scripts/appimage/check.sh --csp <file>
       scripts/appimage/check.sh --selftest

Check a built AppImage against the packaging contract: file type, runtime
version, desktop entry, icon, bundled program, host library floor, size,
filename version, the bundled licence set, the bundled one-pager, and the
embedded content-security policies.

  --dir <root>  Run the desktop-entry, licence, one-pager, and embedded-policy
                assertions against a tree already extracted with
                --appimage-extract (the directory that holds
                usr/share/doc/heic-image-converter, usually squashfs-root). No
                extraction and no artifact identity checks.
  --csp <file>  Run only the embedded-policy assertion against the named file,
                normally an extracted usr/bin/heic-image-converter. No artifact
                identity checks and no extraction.
  --selftest    Exercise the glibc sweep over the committed readelf captures in
                scripts/appimage/tests/, the licence checks against the committed
                HEAD documents and four mutations, and the policy check against a
                dev-only file, a production-plus-dev file, and a policy mutation
                for every banned-source rule.
EOF
}

die() {
  printf '%s\n' "$*" >&2
  exit 1
}

glibc_gt() {
  awk -v a="${1#GLIBC_}" -v b="${2#GLIBC_}" 'BEGIN {
    na = split(a, pa, "."); nb = split(b, pb, ".")
    n = (na > nb ? na : nb)
    for (i = 1; i <= n; i++) {
      va = (i <= na ? pa[i] + 0 : 0); vb = (i <= nb ? pb[i] + 0 : 0)
      if (va > vb) exit 0
      if (va < vb) exit 1
    }
    exit 1
  }'
}

glibc_sweep_text() {
  local source=$1 ceiling=$2 text versions v
  if [[ "$source" == "-" ]]; then
    text="$(cat)"
  else
    [[ -f "$source" ]] || die "check: missing readelf capture: $source"
    text="$(cat -- "$source")"
  fi
  versions="$(grep -oE 'GLIBC_2\.[0-9]+(\.[0-9]+)?' <<<"$text" | sort -u || true)"
  local -a too_new=()
  GLIBC_SWEEP_LARGEST=""
  GLIBC_SWEEP_TOO_NEW=""
  while IFS= read -r v; do
    [[ -n "$v" ]] || continue
    if glibc_gt "$v" "GLIBC_$ceiling"; then
      too_new+=("$v")
    fi
    if [[ -z "$GLIBC_SWEEP_LARGEST" ]] || glibc_gt "$v" "$GLIBC_SWEEP_LARGEST"; then
      GLIBC_SWEEP_LARGEST=$v
    fi
  done <<<"$versions"
  GLIBC_SWEEP_TOO_NEW="${too_new[*]:-}"
  [[ "${#too_new[@]}" -eq 0 ]]
}

selftest() {
  local dir="$script_dir/tests"
  local too_new="$dir/glibc-too-new.txt"
  local at_ceiling="$dir/glibc-2.39.txt"

  [[ -f "$too_new" ]] || die "selftest: missing capture: $too_new"
  [[ -f "$at_ceiling" ]] || die "selftest: missing capture: $at_ceiling"

  if glibc_sweep_text "$too_new" "$glibc_ceiling"; then
    die "selftest: $too_new was accepted against GLIBC_$glibc_ceiling; the capture must be rejected"
  fi
  case " $GLIBC_SWEEP_TOO_NEW " in
    *" GLIBC_2.44 "*) ;;
    *) die "selftest: GLIBC_2.44 was not reported as rejected; rejected: ${GLIBC_SWEEP_TOO_NEW:-none}" ;;
  esac
  echo "selftest: rejected $GLIBC_SWEEP_TOO_NEW against ceiling GLIBC_$glibc_ceiling"

  if ! glibc_sweep_text "$at_ceiling" "$glibc_ceiling"; then
    die "selftest: $at_ceiling was rejected ($GLIBC_SWEEP_TOO_NEW); it sits at GLIBC_$glibc_ceiling and must pass"
  fi
  echo "selftest: accepted $at_ceiling (largest $GLIBC_SWEEP_LARGEST)"

  grep -qE 'GLIBC_2\.4([^0-9]|$)' "$at_ceiling" \
    || die "selftest: $at_ceiling lacks GLIBC_2.4; numeric ordering is not exercised"
  if glibc_gt "GLIBC_2.4" "GLIBC_2.39"; then
    die "selftest: GLIBC_2.4 compared above GLIBC_2.39; comparison is not numeric"
  fi
  echo "selftest: numeric order GLIBC_2.4 < GLIBC_2.39"
  selftest_notices
  selftest_csp
  echo "selftest: PASS"
}

desktop_field() {
  awk -v key="$2" 'index($0, key "=") == 1 { print substr($0, length(key) + 2); exit }' "$1" | tr -d '\r'
}

inventory_heading_count() {
  awk -v want="$2" '
    index($0, "## " want " (") == 1 {
      s = $0
      sub(/^## [^(]*\(/, "", s)
      sub(/\).*/, "", s)
      print s
      exit
    }' "$1"
}

inventory_row_count() {
  awk -v want="$2" '
    /^## / { in_section = (index($0, "## " want " (") == 1) }
    in_section && /^\| / {
      n = split($0, f, "|")
      comp = f[2]
      gsub(/^[ \t]+|[ \t]+$/, "", comp)
      if (comp == "Component" || comp ~ /^-+$/) next
      count++
    }
    END { print count + 0 }' "$1"
}

inventory_license() {
  awk -v want="$2" '
    /^\| / {
      n = split($0, f, "|")
      if (n < 5) next
      comp = f[2]
      gsub(/^[ \t]+|[ \t]+$/, "", comp)
      if (comp != want) next
      lic = f[4]
      gsub(/^[ \t]+|[ \t]+$/, "", lic)
      print lic
      exit
    }' "$1"
}

check_notices() {
  local root=$1
  local docdir="$root/$notice_doc_dir"
  local rel pkg committed actual

  command -v git >/dev/null 2>&1 \
    || die "check: notices: git is required to compare the packaged files against HEAD"

  for rel in "${notice_files[@]}"; do
    pkg="$docdir/$rel"
    [[ -e "$pkg" ]] || die "check: notices: missing $rel at $notice_doc_dir/$rel"
    [[ ! -L "$pkg" ]] || die "check: notices: $rel is a symlink; the artifact must carry a regular file"
    [[ -f "$pkg" ]] || die "check: notices: $rel is not a regular file"
    [[ -s "$pkg" ]] || die "check: notices: $rel is empty"
    if ! committed="$(git -C "$repo_root" show "HEAD:$rel" | sha256sum | awk '{ print $1 }')"; then
      die "check: notices: $rel is not committed at HEAD; the artifact claim must tie to committed bytes"
    fi
    actual="$(sha256sum -- "$pkg" | awk '{ print $1 }')"
    [[ "$actual" == "$committed" ]] || die "check: notices: $rel is $actual; HEAD has $committed"
  done

  local sums_out bad
  if ! sums_out="$( cd "$docdir" && sha256sum -c licenses/SHA256SUMS 2>&1 )"; then
    printf '%s\n' "$sums_out" >&2
    bad="$(awk -F': ' '/: FAILED$/ { print $1; exit }' <<<"$sums_out")"
    die "check: notices: packaged licenses/SHA256SUMS does not verify${bad:+ ($bad)}"
  fi

  local license="$docdir/LICENSE"
  grep -qF 'GNU GENERAL PUBLIC LICENSE' "$license" \
    || die "check: notices: LICENSE does not contain \"GNU GENERAL PUBLIC LICENSE\""
  grep -qF 'Version 3' "$license" \
    || die "check: notices: LICENSE does not contain \"Version 3\""

  local notices="$docdir/THIRD-PARTY-NOTICES.md" name
  for name in libheif libde265 x265 heif-rs; do
    grep -qF -- "$name" "$notices" \
      || die "check: notices: THIRD-PARTY-NOTICES.md does not name \"$name\""
  done

  local inv="$docdir/THIRD-PARTY-DEPENDENCIES.md"
  local first rust rust_rows npm npm_rows comp lic
  first="$(head -n 1 -- "$inv")"
  [[ "$first" == "# Third-party dependencies" ]] \
    || die "check: notices: THIRD-PARTY-DEPENDENCIES.md starts with \"$first\", not \"# Third-party dependencies\""
  rust="$(inventory_heading_count "$inv" Rust)"
  npm="$(inventory_heading_count "$inv" npm)"
  [[ "$rust" =~ ^[0-9]+$ ]] \
    || die "check: notices: THIRD-PARTY-DEPENDENCIES.md has no \"## Rust (N)\" heading (read \"$rust\")"
  [[ "$npm" =~ ^[0-9]+$ ]] \
    || die "check: notices: THIRD-PARTY-DEPENDENCIES.md has no \"## npm (M)\" heading (read \"$npm\")"
  rust_rows="$(inventory_row_count "$inv" Rust)"
  npm_rows="$(inventory_row_count "$inv" npm)"
  [[ "$rust_rows" -eq "$rust" ]] \
    || die "check: notices: THIRD-PARTY-DEPENDENCIES.md claims $rust rust rows but lists $rust_rows"
  [[ "$npm_rows" -eq "$npm" ]] \
    || die "check: notices: THIRD-PARTY-DEPENDENCIES.md claims $npm npm rows but lists $npm_rows"
  for comp in tauri image rayon heif-rs react; do
    lic="$(inventory_license "$inv" "$comp")"
    [[ -n "$lic" ]] || die "check: notices: THIRD-PARTY-DEPENDENCIES.md has no row for \"$comp\""
    [[ "${lic,,}" != "unknown" ]] \
      || die "check: notices: THIRD-PARTY-DEPENDENCIES.md license for \"$comp\" is \"$lic\""
  done

  echo "check: notices: $notice_doc_dir has ${#notice_files[@]} files; sha256sum -c licenses/SHA256SUMS passed"
  echo "licences: ${#notice_files[@]} files, $rust rust + $npm npm"
}

check_one_pager() {
  local root=$1
  local pkg="$root/$notice_doc_dir/IT-ONE-PAGER.md"
  local committed actual

  [[ -e "$pkg" ]] || die "check: one-pager: missing IT-ONE-PAGER.md at $notice_doc_dir/IT-ONE-PAGER.md"
  [[ ! -L "$pkg" ]] || die "check: one-pager: IT-ONE-PAGER.md is a symlink; the artifact must carry a regular file"
  [[ -f "$pkg" ]] || die "check: one-pager: IT-ONE-PAGER.md is not a regular file"
  [[ -s "$pkg" ]] || die "check: one-pager: IT-ONE-PAGER.md is empty"

  command -v git >/dev/null 2>&1 \
    || die "check: one-pager: git is required to compare the packaged file against HEAD"
  if ! committed="$(git -C "$repo_root" show "HEAD:IT-ONE-PAGER.md" | sha256sum | awk '{ print $1 }')"; then
    die "check: one-pager: IT-ONE-PAGER.md is not committed at HEAD; the artifact claim must tie to committed bytes"
  fi
  actual="$(sha256sum -- "$pkg" | awk '{ print $1 }')"
  [[ "$actual" == "$committed" ]] \
    || die "check: one-pager: IT-ONE-PAGER.md is $actual; HEAD has $committed"

  echo "one-pager: present, byte-identical to HEAD"
}

csp_policy() {
  local key=$1 json match
  json="$(git -C "$repo_root" show HEAD:src-tauri/tauri.conf.json | tr -d '\n')" \
    || die "check: csp: cannot read src-tauri/tauri.conf.json from HEAD"
  match="$(grep -oE "\"$key\"[[:space:]]*:[[:space:]]*\"[^\"]*\"" <<<"$json" | head -n 1 || true)"
  [[ -n "$match" ]] || die "check: csp: no \"$key\" string in src-tauri/tauri.conf.json at HEAD"
  match="${match#*:}"
  match="${match#"${match%%[![:space:]]*}"}"
  match="${match#\"}"
  match="${match%\"}"
  printf '%s' "$match"
}

csp_count() {
  local needle=$1 binary=$2
  LC_ALL=C grep -aoF -- "$needle" "$binary" | wc -l | awk '{ print $1 }' || true
}

# The shell mirror of src-tauri/src/production_csp.rs's directive parse and
# banned-source scan. The two must agree: the config test and the artifact check
# are the same policy question asked of different bytes.
#
# Splits the policy on `;`, each directive at its first space, and its sources on
# whitespace. Prints one line per violation, naming the directive and the rule;
# prints nothing when the policy may ship. A repeated directive is a violation
# because the Rust parse rejects it too.
csp_violations() {
  local policy=$1
  local directive name sources source reason
  local -a directives=() words=()
  local -A seen=()

  # `;` separates directives; the delimiter form keeps a line break inside a
  # directive, as the Rust split(';') does, instead of truncating at it.
  mapfile -d ';' -t directives <<<"$policy"
  for directive in "${directives[@]}"; do
    directive="${directive#"${directive%%[![:space:]]*}"}"
    directive="${directive%"${directive##*[![:space:]]}"}"
    [[ -n "$directive" ]] || continue

    if [[ "$directive" == *" "* ]]; then
      name="${directive%% *}"
      sources="${directive#* }"
    else
      name=$directive
      sources=""
    fi

    if [[ -n "${seen[$name]+set}" ]]; then
      printf 'the policy repeats the `%s` directive\n' "$name"
    fi
    seen[$name]=1

    words=()
    while IFS= read -r source; do
      [[ -n "$source" ]] || continue
      words+=("$source")
    done < <(printf '%s\n' "$sources" | tr -s '[:space:]' '\n')
    for source in "${words[@]}"; do
      if [[ "$name" == "connect-src" && "$source" == "http://ipc.localhost" ]]; then
        continue
      fi
      if [[ "$source" == *localhost* ]]; then
        reason="the development host \`$source\`"
      elif [[ "$source" == *127.0.0.1* || "$source" == *::1* ]]; then
        reason="the loopback address \`$source\`"
      elif [[ "$source" == "'unsafe-eval'" ]]; then
        reason="\`$source\`"
      elif [[ "$source" == *'*'* ]]; then
        reason="the wildcard \`$source\`"
      elif [[ "$source" == ws:* || "$source" == wss:* ]]; then
        reason="the websocket origin \`$source\`"
      elif [[ "$source" == http:* || "$source" == https:* ]]; then
        reason="the network origin \`$source\`"
      elif [[ "$source" == data:* && "$name" != "img-src" ]]; then
        reason="\`$source\` outside \`img-src\`"
      else
        continue
      fi
      printf '%s allows %s\n' "$name" "$reason"
    done
  done
  return 0
}

csp_reject_development_origins() {
  local policy=$1 label=$2 out line
  out="$(csp_violations "$policy")"
  if [[ -n "$out" ]]; then
    while IFS= read -r line; do
      printf 'check: csp: %s\n' "$line" >&2
    done <<<"$out"
    die "check: csp: the $label names a development or network origin"
  fi
}

check_csp() {
  local binary=$1
  local prod dev want count_prod count_dev

  [[ -e "$binary" ]] || die "check: csp: missing file: $binary"
  [[ ! -L "$binary" ]] || die "check: csp: $binary is a symlink, not the file the check names"
  [[ -f "$binary" ]] || die "check: csp: not a regular file: $binary"
  [[ -r "$binary" ]] || die "check: csp: not readable: $binary"

  prod="$(csp_policy csp)"
  dev="$(csp_policy devCsp)"

  csp_reject_development_origins "$prod" "production policy"

  case "$dev" in
    "$prod"*) want=2 ;;
    *) want=1 ;;
  esac

  count_prod="$(csp_count "$prod" "$binary")"
  count_dev="$(csp_count "$dev" "$binary")"

  [[ "$count_dev" -eq 1 ]] \
    || die "check: csp: dev policy count in $binary is $count_dev; wanted 1"
  [[ "$count_prod" -eq "$want" ]] \
    || die "check: csp: production policy count in $binary is $count_prod; wanted $want"
  echo "csp: production x$count_prod, dev x$count_dev embedded, no dev origins"
}

check_desktop() {
  local root=$1
  local label
  label="$(basename -- "$root")"

  local -a desktops=()
  local entry
  while IFS= read -r -d '' entry; do
    desktops+=("$entry")
  done < <(find "$root" -maxdepth 1 -name '*.desktop' -print0)
  if [[ "${#desktops[@]}" -ne 1 ]]; then
    die "check: $label extraction has ${#desktops[@]} .desktop entries at the AppDir root; expected exactly 1"
  fi
  local desktop="${desktops[0]}"
  local d_name d_terminal d_categories d_exec d_icon
  d_name="$(desktop_field "$desktop" Name)"
  d_terminal="$(desktop_field "$desktop" Terminal)"
  d_categories="$(desktop_field "$desktop" Categories)"
  d_exec="$(desktop_field "$desktop" Exec)"
  d_icon="$(desktop_field "$desktop" Icon)"

  [[ "$d_name" == "HEIC Image Converter" ]] || die "check: desktop Name is \"$d_name\"; expected \"HEIC Image Converter\""
  [[ "$d_terminal" == "false" ]] || die "check: desktop Terminal is \"$d_terminal\"; expected false"
  tr ';' '\n' <<<"$d_categories" | sed 's/^[[:space:]]*//; s/[[:space:]]*$//' | grep -qx 'Utility' \
    || die "check: desktop Categories \"$d_categories\" does not contain Utility"
  [[ -n "$d_exec" ]] || die "check: desktop Exec is empty"
  [[ -n "$d_icon" ]] || die "check: desktop Icon is empty"
  echo "check: desktop: Name=$d_name Terminal=$d_terminal Categories=$d_categories Exec=$d_exec Icon=$d_icon"

  local exec_prog exec_name
  read -r exec_prog _ <<<"$d_exec"
  exec_prog="${exec_prog%\"}"
  exec_prog="${exec_prog#\"}"
  exec_name="$(basename -- "$exec_prog")"
  [[ -f "$root/usr/bin/$exec_name" ]] || die "check: desktop Exec names $exec_prog; $root/usr/bin/$exec_name does not exist"

  [[ -f "$root/usr/bin/heic-image-converter" ]] || die "check: missing $root/usr/bin/heic-image-converter"
  [[ -x "$root/usr/bin/heic-image-converter" ]] || die "check: not executable: $root/usr/bin/heic-image-converter"

  local icon_found=0 icon
  while IFS= read -r -d '' icon; do
    if file -b -- "$icon" | grep -q 'PNG image data'; then
      icon_found=1
      break
    fi
  done < <(find "$root" -maxdepth 1 \( -name '*.png' -o -name '.DirIcon' \) -print0)
  if [[ "$icon_found" -eq 0 ]]; then
    die "check: no PNG icon at the AppDir root under $root"
  fi
  echo "check: icon: PNG at AppDir root"
}

check_glibc_tree() {
  local root=$1 work=$2
  local count=0 largest="" f rel vfile errfile ftype status err_text out
  vfile="$work/version-info.txt"
  errfile="$work/readelf.err"
  while IFS= read -r -d '' f; do
    rel="${f#"$root"/}"
    if ! ftype="$(file -b -- "$f")"; then
      die "check: file could not read $rel; refusing to skip it"
    fi
    grep -q 'ELF' <<<"$ftype" || continue
    status=0
    out="$(readelf --version-info "$f" 2>"$errfile")" || status=$?
    err_text="$(cat -- "$errfile")"
    if [[ "$status" -ne 0 ]]; then
      die "check: readelf --version-info failed on $rel (exit $status): ${err_text:-no stderr}; refusing to certify it"
    fi
    if [[ -n "$err_text" ]]; then
      die "check: readelf --version-info reported an error on $rel: $err_text"
    fi
    printf '%s\n' "$out" > "$vfile"
    count=$((count + 1))
    if ! glibc_sweep_text "$vfile" "$glibc_ceiling"; then
      die "check: $rel requires $GLIBC_SWEEP_TOO_NEW; the ceiling is GLIBC_$glibc_ceiling"
    fi
    if [[ -n "$GLIBC_SWEEP_LARGEST" ]] && { [[ -z "$largest" ]] || glibc_gt "$GLIBC_SWEEP_LARGEST" "$largest"; }; then
      largest=$GLIBC_SWEEP_LARGEST
    fi
  done < <(find "$root/usr" -type f -print0)
  if [[ "$count" -eq 0 ]]; then
    die "check: no ELF files found under $root/usr; the bundle is empty or not extracted"
  fi
  echo "check: glibc: $count ELFs inspected, ceiling GLIBC_$glibc_ceiling, largest ${largest:-none}"
}

check_artifact() {
  local artifact=$1
  local base
  base="$(basename -- "$artifact")"

  selftest

  [[ -e "$artifact" ]] || die "check: path does not exist: $artifact"
  [[ ! -L "$artifact" ]] || die "check: path is a symlink, not the artifact itself: $artifact"
  [[ -f "$artifact" ]] || die "check: path is not a regular file: $artifact"
  [[ -x "$artifact" ]] || die "check: path is not executable: $artifact"
  [[ "$base" == *.AppImage ]] || die "check: not an AppImage: $artifact (the name must end .AppImage)"

  local artifact_abs size size_mib file_out needed needed_list work
  artifact_abs="$(realpath -m -- "$artifact")"
  size="$(stat -c %s -- "$artifact_abs")"
  size_mib="$(awk -v b="$size" 'BEGIN { printf "%.1f", b / 1048576 }')"

  work="$(mktemp -d "${TMPDIR:-/tmp}/heic-check.XXXXXX")"
  check_tmp=$work

  if ! file_out="$(file -b -- "$artifact_abs")"; then
    die "check: file could not read $base"
  fi
  grep -q 'ELF 64-bit' <<<"$file_out" || die "check: $base is not a 64-bit ELF: $file_out"
  grep -q 'x86-64' <<<"$file_out" || die "check: $base is not x86-64: $file_out"
  grep -qi 'pie executable' <<<"$file_out" || die "check: $base is not a PIE executable: $file_out"
  echo "check: file: $file_out"

  local dyn_out dyn_err dyn_status
  dyn_status=0
  dyn_out="$(readelf -d -- "$artifact_abs" 2>"$work/readelf-d.err")" || dyn_status=$?
  dyn_err="$(cat -- "$work/readelf-d.err")"
  if [[ "$dyn_status" -ne 0 ]]; then
    die "check: readelf -d failed on $base (exit $dyn_status): ${dyn_err:-no stderr}; cannot tell an empty NEEDED list from an unreadable dynamic section"
  fi
  if [[ -n "$dyn_err" ]]; then
    die "check: readelf -d reported an error on $base: $dyn_err"
  fi
  needed="$(awk -F'[][]' '/\(NEEDED\)/ { print $2 }' <<<"$dyn_out")"
  if [[ -n "$needed" ]]; then
    needed_list="$(tr '\n' ' ' <<<"$needed" | sed 's/ *$//')"
    echo "check: needed: $needed_list"
    if grep -qx 'libfuse\.so\.2' <<<"$needed"; then
      die "check: $base links libfuse.so.2; the bundled runtime must not need libfuse2"
    fi
  else
    echo "check: needed: none"
  fi

  local runtime
  if ! runtime="$("$artifact_abs" --appimage-version 2>&1)"; then
    die "check: $base --appimage-version failed: $runtime"
  fi
  [[ -n "$runtime" ]] || die "check: $base --appimage-version printed nothing"
  echo "check: runtime: $runtime"

  if (( size < min_bytes || size > max_bytes )); then
    die "check: $base is $size bytes ($size_mib MiB); expected between $min_bytes and $max_bytes bytes (60-250 MB)"
  fi
  echo "check: size: $size bytes ($size_mib MiB)"

  local version
  version="$(awk '
    /^\[package\]$/ { inside = 1; next }
    /^\[/ { inside = 0 }
    inside && /^version = / { gsub(/"/, "", $3); print $3; exit }
  ' "$repo_root/src-tauri/Cargo.toml")"
  [[ -n "$version" ]] || die "check: cannot read the [package] version from src-tauri/Cargo.toml"
  [[ "$base" == *"$version"* ]] || die "check: $base does not contain the Cargo.toml package version $version"
  echo "check: version: $base contains $version"

  if ! ( cd "$work" && "$artifact_abs" --appimage-extract ) >"$work/extract.log" 2>&1; then
    tail -n 20 "$work/extract.log" >&2 || true
    die "check: $base --appimage-extract failed"
  fi
  local root="$work/squashfs-root"
  [[ -d "$root" ]] || die "check: $base extraction produced no squashfs-root"

  check_desktop "$root"
  check_notices "$root"
  check_one_pager "$root"
  check_csp "$root/usr/bin/heic-image-converter"

  check_glibc_tree "$root" "$work"
  echo "check: PASS (artifact: $artifact_abs)"
}

check_extracted() {
  local root=$1
  [[ -e "$root" ]] || die "check: --dir path does not exist: $root"
  [[ -d "$root" ]] || die "check: --dir path is not a directory: $root"
  root="$(cd -- "$root" && pwd)"
  [[ -d "$root/$notice_doc_dir" ]] \
    || die "check: --dir tree has no $notice_doc_dir; point it at an extracted AppDir"

  check_desktop "$root"
  check_notices "$root"
  check_one_pager "$root"
  check_csp "$root/usr/bin/heic-image-converter"
  echo "check: PASS (--dir: $root)"
}

notice_selftest_stage() {
  local docdir=$1 rel
  for rel in "${notice_files[@]}"; do
    mkdir -p -- "$docdir/$(dirname -- "$rel")"
    git -C "$repo_root" show "HEAD:$rel" > "$docdir/$rel" \
      || die "selftest: cannot stage HEAD:$rel"
  done
}

notice_selftest_expect_failure() {
  local root=$1 label=$2 expected=$3
  local out status=0
  out="$(check_notices "$root" 2>&1)" || status=$?
  if [[ "$status" -eq 0 ]]; then
    die "selftest: $label mutation was accepted; it must fail"
  fi
  case "$out" in
    *"$expected"*) ;;
    *) die "selftest: $label mutation failed without naming $expected: $out" ;;
  esac
  echo "selftest: notices: rejected $label, naming $expected"
}

selftest_notices() {
  command -v git >/dev/null 2>&1 || die "selftest: git is required to stage HEAD:<path>"

  local work docdir out status=0
  local prev_tmp="$check_tmp"
  work="$(mktemp -d "${TMPDIR:-/tmp}/heic-notices.XXXXXX")"
  check_tmp="$work"
  docdir="$work/$notice_doc_dir"

  notice_selftest_stage "$docdir"
  out="$(check_notices "$work" 2>&1)" || status=$?
  if [[ "$status" -ne 0 ]]; then
    printf '%s\n' "$out" >&2
    die "selftest: the staged HEAD notice set was rejected"
  fi
  grep -qx "licences: ${#notice_files[@]} files, [0-9]* rust + [0-9]* npm" <<<"$out" \
    || die "selftest: the staged notice check did not print the licences line: $out"
  echo "selftest: notices: accepted the staged HEAD set of ${#notice_files[@]} files"

  rm -f -- "$docdir/THIRD-PARTY-NOTICES.md"
  notice_selftest_expect_failure "$work" "removed THIRD-PARTY-NOTICES.md" "THIRD-PARTY-NOTICES.md"
  notice_selftest_stage "$docdir"

  printf 'x' >> "$docdir/LICENSE"
  notice_selftest_expect_failure "$work" "altered LICENSE" "LICENSE"
  notice_selftest_stage "$docdir"

  : > "$docdir/THIRD-PARTY-DEPENDENCIES.md"
  notice_selftest_expect_failure "$work" "truncated THIRD-PARTY-DEPENDENCIES.md" "THIRD-PARTY-DEPENDENCIES.md"
  notice_selftest_stage "$docdir"

  rm -f -- "$docdir/licenses/Apache-2.0.txt"
  ln -s -- ../LICENSE "$docdir/licenses/Apache-2.0.txt"
  notice_selftest_expect_failure "$work" "symlinked licenses/Apache-2.0.txt" "licenses/Apache-2.0.txt"
  notice_selftest_stage "$docdir"

  rm -rf -- "$work"
  check_tmp="$prev_tmp"
  echo "selftest: notices: all 4 mutations rejected"
}

selftest_csp_add_source() {
  local policy=$1 want=$2 extra=$3
  awk -v want="$want" -v extra="$extra" '{
    n = split($0, parts, ";")
    joined = ""
    for (i = 1; i <= n; i++) {
      d = parts[i]
      sub(/^[ \t]+/, "", d); sub(/[ \t]+$/, "", d)
      if (d == "") continue
      if (d == want || substr(d, 1, length(want) + 1) == want " ") d = d " " extra
      joined = (joined == "" ? d : joined "; " d)
    }
    print joined
  }' <<<"$policy"
}

selftest_csp_expect_reject() {
  local label=$1 expected=$2 policy=$3
  local out status=0
  out="$(csp_reject_development_origins "$policy" "mutated production policy" 2>&1)" || status=$?
  if [[ "$status" -eq 0 ]]; then
    die "selftest: csp: $label was accepted; the directive parse must reject it"
  fi
  case "$out" in
    *"$expected"*) ;;
    *) die "selftest: csp: $label failed without naming $expected: $out" ;;
  esac
  echo "selftest: csp: rejected $label, naming $expected"
}

selftest_csp() {
  command -v git >/dev/null 2>&1 || die "selftest: git is required to read HEAD:src-tauri/tauri.conf.json"
  local prod dev work out status
  local mutation source directive expected
  local prev_tmp="$check_tmp"
  prod="$(csp_policy csp)"
  dev="$(csp_policy devCsp)"

  work="$(mktemp -d "${TMPDIR:-/tmp}/heic-csp.XXXXXX")"
  check_tmp="$work"

  printf '%s' "$dev" > "$work/dev-only.bin"
  status=0
  out="$(check_csp "$work/dev-only.bin" 2>&1)" || status=$?
  if [[ "$status" -eq 0 ]]; then
    die "selftest: csp: the dev-only file was accepted; a stale artifact must fail"
  fi
  case "$out" in
    *"is 1; wanted 2"*) ;;
    *) die "selftest: csp: the dev-only file failed without naming the count: $out" ;;
  esac
  echo "selftest: csp: rejected the dev-only policy as stale (production count 1, wanted 2)"

  printf '%s%s' "$prod" "$dev" > "$work/prod-then-dev.bin"
  status=0
  out="$(check_csp "$work/prod-then-dev.bin" 2>&1)" || status=$?
  if [[ "$status" -ne 0 ]]; then
    printf '%s\n' "$out" >&2
    die "selftest: csp: the production-plus-dev file was rejected"
  fi
  grep -qx 'csp: production x2, dev x1 embedded, no dev origins' <<<"$out" \
    || die "selftest: csp: the accepted file did not print the csp line: $out"
  echo "selftest: csp: accepted the production-plus-dev file (production x2, dev x1)"

  # Every banned-source rule gets a mutation of the shipped production policy,
  # so a rule that stops firing fails the selftest by name.
  local -a mutations=(
    'connect-src|http://127.0.0.1:8080|the loopback address `http://127.0.0.1:8080`'
    'connect-src|http://[::1]:9090|the loopback address `http://[::1]:9090`'
    'connect-src|wss://localhost:5000|the development host `wss://localhost:5000`'
    'connect-src|wss://relay.example.test:5000|the websocket origin `wss://relay.example.test:5000`'
    'connect-src|https://cdn.example.test|the network origin `https://cdn.example.test`'
    'img-src|*|the wildcard `*`'
    "script-src|'unsafe-eval'|'unsafe-eval'"
    'script-src|data:|`data:` outside `img-src`'
  )
  for mutation in "${mutations[@]}"; do
    IFS='|' read -r directive source expected <<<"$mutation"
    selftest_csp_expect_reject "$directive $source" "$expected" \
      "$(selftest_csp_add_source "$prod" "$directive" "$source")"
  done

  selftest_csp_expect_reject "a repeated connect-src" "repeats the \`connect-src\` directive" \
    "$prod; connect-src 'self'"

  selftest_csp_expect_reject "a connect-src split across lines" \
    'the loopback address `http://127.0.0.1:8080`' \
    $'default-src \'self\'; connect-src \'self\'\nhttp://127.0.0.1:8080'

  rm -rf -- "$work"
  check_tmp="$prev_tmp"
}

if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then
  case "${1-}" in
    --dir)
      [[ "$#" -eq 2 ]] || die "check: --dir takes exactly one extracted-root path"
      check_extracted "$2"
      ;;
    --csp)
      [[ "$#" -eq 2 ]] || die "check: --csp takes exactly one file path"
      check_csp "$2"
      ;;
    --selftest)
      [[ "$#" -eq 1 ]] || die "selftest: takes no other arguments"
      selftest
      ;;
    -h | --help)
      usage
      exit 0
      ;;
    "")
      usage >&2
      exit 2
      ;;
    -*)
      die "check: unknown option: $1"
      ;;
    *)
      [[ "$#" -eq 1 ]] || die "check: expected exactly one artifact path"
      check_artifact "$1"
      ;;
  esac
fi
