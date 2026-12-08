#!/usr/bin/env bash
set -euo pipefail

script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"

usage() {
  cat <<'EOF'
Usage: scripts/appimage/network-audit.sh <trace-file>
       scripts/appimage/network-audit.sh --selftest

Decide a no-network run from a strace -f -qq -e trace=network,execve -o
capture. The audit passes only when the trace covered the app, followed a
WebKit child, and recorded no IP socket or connection.

  --selftest  Run the parser over the committed captures in
              scripts/appimage/tests/ and require each case's verdict.
EOF
}

fail() {
  printf 'network audit: FAIL — %s\n' "$*" >&2
}

die() {
  printf '%s\n' "$*" >&2
  exit 1
}

classify() {
  case "$1" in
    *"trace is empty"*) printf 'empty\n' ;;
    *"app binary"*) printf 'app_execve\n' ;;
    *"WebKit helper"*) printf 'webkit_helper\n' ;;
    *"(AF_INET6)"* | *"(AF_INET/AF_INET6)"*) printf 'af_inet6\n' ;;
    *"(AF_INET)"*) printf 'af_inet\n' ;;
    *) printf 'unknown\n' ;;
  esac
}

audit() {
  local trace=$1

  if [[ ! -e "$trace" ]]; then
    fail "trace file does not exist: $trace"
    return 1
  fi
  if [[ ! -f "$trace" ]]; then
    fail "trace path is not a regular file: $trace"
    return 1
  fi
  if [[ ! -s "$trace" ]]; then
    fail "trace is empty: $trace"
    return 1
  fi

  local summary counts_line offenders
  if ! summary="$(awk '
    {
      lines++
      if ($0 ~ /socket\(AF_INET6([^0-9]|$)/ || $0 ~ /sa_family=AF_INET6([^0-9]|$)/) {
        inet6++
        if (off_n < 20) off[off_n++] = $0
        off_total++
      } else if ($0 ~ /socket\(AF_INET([^0-9]|$)/ || $0 ~ /sa_family=AF_INET([^0-9]|$)/) {
        inet4++
        if (off_n < 20) off[off_n++] = $0
        off_total++
      }
      if ($0 ~ /AF_UNIX/) unix++
      if ($0 ~ /AF_NETLINK/) netlink++
      if ($0 ~ /execve\(/) {
        execve++
        if ($0 ~ /\/heic-image-converter"/) app++
        if ($0 ~ /WebKit(NetworkProcess|WebProcess)/) helper++
      }
    }
    END {
      printf "counts %d %d %d %d %d %d %d %d %d\n", \
        inet4, inet6, unix, netlink, execve, app, helper, lines, off_total
      for (i = 0; i < off_n; i++) print off[i]
    }
  ' "$trace")"; then
    fail "trace could not be parsed: $trace"
    return 1
  fi

  counts_line="${summary%%$'\n'*}"
  if [[ "$summary" == *$'\n'* ]]; then
    offenders="${summary#*$'\n'}"
  else
    offenders=""
  fi

  local tag af_inet af_inet6 af_unix af_netlink execve_count app_execve helper_count line_count offenders_total
  read -r tag af_inet af_inet6 af_unix af_netlink execve_count app_execve helper_count line_count offenders_total <<<"$counts_line"

  if [[ "$app_execve" -eq 0 ]]; then
    fail "no execve of the app binary (.../heic-image-converter) in trace; the trace did not cover the app"
    return 1
  fi
  if [[ "$helper_count" -eq 0 ]]; then
    fail "no WebKit helper execve (WebKitNetworkProcess or WebKitWebProcess) in trace; -f did not follow children"
    return 1
  fi
  if [[ "$offenders_total" -gt 0 ]]; then
    local families=""
    [[ "$af_inet" -eq 0 ]] || families="AF_INET"
    [[ "$af_inet6" -eq 0 ]] || families="${families:+$families/}AF_INET6"
    fail "$offenders_total IP socket record(s) in trace ($families)"
    [[ -z "$offenders" ]] || printf '%s\n' "$offenders" >&2
    return 1
  fi

  printf 'network audit: PASS (af_inet=%d af_inet6=%d af_unix=%d af_netlink=%d execve=%d webkit_helpers=%d lines=%d)\n' \
    "$af_inet" "$af_inet6" "$af_unix" "$af_netlink" "$execve_count" "$helper_count" "$line_count"
}

selftest() {
  local dir="$script_dir/tests"
  local -a cases=(
    "trace-clean.txt:pass"
    "trace-injected.txt:af_inet"
    "trace-no-execve.txt:app_execve"
    "trace-no-helper.txt:webkit_helper"
    "trace-empty.txt:empty"
    "trace-netlink.txt:pass"
    "trace-socket.txt:af_inet6"
  )
  local entry name file expect observed status output
  for entry in "${cases[@]}"; do
    name="${entry%:*}"
    expect="${entry##*:}"
    file="$dir/$name"
    [[ -f "$file" ]] || die "selftest: missing capture: $file"

    status=0
    output="$(audit "$file" 2>&1)" || status=$?
    if [[ "$status" -eq 0 ]]; then
      observed=pass
    else
      observed="$(classify "$output")"
    fi

    if [[ "$observed" != "$expect" ]]; then
      printf '%s\n' "$output" >&2
      die "selftest: $name expected $expect but observed $observed"
    fi
    if [[ "$expect" == "af_inet" ]] && ! grep -qF 'sin_addr=inet_addr("1.1.1.1")' <<<"$output"; then
      printf '%s\n' "$output" >&2
      die "selftest: $name did not name the injected connect"
    fi
    if [[ "$expect" == "af_inet6" ]] && ! grep -qF 'socket(AF_INET6,' <<<"$output"; then
      printf '%s\n' "$output" >&2
      die "selftest: $name did not name the AF_INET6 socket"
    fi

    printf 'selftest: %s expect=%s observed=%s\n' "$name" "$expect" "$observed"
  done
  echo "selftest: PASS"
}

if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then
  case "${1-}" in
    --selftest)
      [[ "$#" -eq 1 ]] || { usage >&2; exit 2; }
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
      printf 'network-audit: unknown option: %s\n' "$1" >&2
      usage >&2
      exit 2
      ;;
    *)
      if [[ "$#" -ne 1 ]]; then
        printf 'network-audit: expected exactly one trace path\n' >&2
        usage >&2
        exit 2
      fi
      audit "$1"
      ;;
  esac
fi
