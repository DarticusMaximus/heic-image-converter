#!/usr/bin/env bash
set -euo pipefail

script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"

usage() {
  cat <<'EOF'
Usage: scripts/appimage/network-audit.sh <trace-file>
       scripts/appimage/network-audit.sh --selftest

Decide a no-network run from an strace -f -qq capture. The parser is an
allowlist by record: the first argument of every socket()/socketpair() call and
every sa_family= value must be exactly AF_UNIX or AF_NETLINK. Whatever the record
names — an AF_* symbol, a hex or decimal number, `0x2e /* AF_??? */`, any other
token, or nothing — is taken as the family and fails unless it is one of the two
allowed. An io_uring ring submission also fails: the operation handed to the ring
cannot be verified from the trace, so no family can be ruled out.

The audit passes only when the trace covered the app, followed a WebKit child,
and named no family outside the two allowed ones.

  --selftest  Run the parser over the committed captures in
              scripts/appimage/tests/ plus synthetic family and io_uring
              records, and require each case's verdict.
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
    *"no execve of the app binary"*) printf 'app_execve\n' ;;
    *"no WebKit helper"*) printf 'webkit_helper\n' ;;
    *"io_uring ring submission"*) printf 'io_uring\n' ;;
    *"family outside the allowlist"*)
      local family
      family="$(sed -n 's/.*got: //p' <<<"$1" | head -n 1)"
      family="${family%%,*}"
      family="${family#"${family%%[![:space:]]*}"}"
      family="${family%"${family##*[![:space:]]}"}"
      case "$family" in
        [0-9]*) printf 'numeric\n' ;;
        AF_*) printf '%s\n' "${family,,}" ;;
        *) printf 'other\n' ;;
      esac
      ;;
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

  local summary counts_line bad_line offenders bad_families
  if ! summary="$(awk '
    function trim(s) {
      sub(/^[ \t]+/, "", s)
      sub(/[ \t]+$/, "", s)
      return s
    }
    function note_family(value,   family) {
      family = trim(value)
      if (family == "") family = "<empty>"
      if (family == "AF_UNIX") { unix++; return 0 }
      if (family == "AF_NETLINK") { netlink++; return 0 }
      if (family == "AF_INET") inet4++
      else if (family == "AF_INET6") inet6++
      if (!(family in bad_seen)) {
        bad_seen[family] = 1
        bad_list = bad_list (bad_list == "" ? "" : ", ") family
      }
      bad_total++
      return 1
    }
    function note_first_argument(prefix, line,   start, value) {
      if (!match(line, prefix)) return
      start = RSTART + RLENGTH
      value = substr(line, start)
      if (!sub(/,.*/, "", value)) sub(/\).*/, "", value)
      if (note_family(value)) line_off = 1
    }
    function note_sa_families(line,   rest, start, value) {
      rest = line
      while (match(rest, /sa_family=/)) {
        start = RSTART + RLENGTH
        value = substr(rest, start)
        sub(/[,}].*/, "", value)
        if (note_family(value)) line_off = 1
        rest = substr(rest, start)
      }
    }
    {
      lines++
      line_off = 0

      if ($0 ~ /io_uring_setup\(/ || $0 ~ /io_uring_enter\(/) {
        ring_total++
        line_off = 1
      }

      note_first_argument("socketpair\\(", $0)
      note_first_argument("socket\\(", $0)
      note_sa_families($0)

      if (line_off && off_n < 20) off[off_n++] = $0

      if ($0 ~ /execve\(/) {
        execve++
        if ($0 ~ /\/heic-image-converter"/) app++
        if ($0 ~ /WebKit(NetworkProcess|WebProcess)/) helper++
      }
    }
    END {
      printf "counts %d %d %d %d %d %d %d %d %d %d\n", \
        inet4, inet6, unix, netlink, execve, app, helper, lines, bad_total, ring_total
      printf "bad %s\n", bad_list
      for (i = 0; i < off_n; i++) print off[i]
    }
  ' "$trace")"; then
    fail "trace could not be parsed: $trace"
    return 1
  fi

  counts_line="${summary%%$'\n'*}"
  local rest="${summary#*$'\n'}"
  bad_line="${rest%%$'\n'*}"
  if [[ "$rest" == *$'\n'* ]]; then
    offenders="${rest#*$'\n'}"
  else
    offenders=""
  fi
  bad_families="${bad_line#bad }"

  local tag af_inet af_inet6 af_unix af_netlink execve_count app_execve helper_count line_count offenders_total io_uring_total
  read -r tag af_inet af_inet6 af_unix af_netlink execve_count app_execve helper_count line_count offenders_total io_uring_total <<<"$counts_line"

  if [[ "$app_execve" -eq 0 ]]; then
    fail "no execve of the app binary (.../heic-image-converter) in trace; the trace did not cover the app"
    return 1
  fi
  if [[ "$helper_count" -eq 0 ]]; then
    fail "no WebKit helper execve (WebKitNetworkProcess or WebKitWebProcess) in trace; -f did not follow children"
    return 1
  fi
  if [[ "$offenders_total" -gt 0 ]]; then
    fail "$offenders_total socket/sockaddr record(s) name a family outside the allowlist (AF_UNIX, AF_NETLINK); got: $bad_families"
    [[ -z "$offenders" ]] || printf '%s\n' "$offenders" >&2
    return 1
  fi
  if [[ "$io_uring_total" -gt 0 ]]; then
    fail "$io_uring_total io_uring ring submission record(s) (io_uring_setup/io_uring_enter); the operation submitted to the ring cannot be verified from the trace, so no socket/sockaddr family can be ruled out"
    [[ -z "$offenders" ]] || printf '%s\n' "$offenders" >&2
    return 1
  fi

  printf 'network audit: PASS (af_inet=%d af_inet6=%d af_unix=%d af_netlink=%d execve=%d webkit_helpers=%d lines=%d io_uring=%d)\n' \
    "$af_inet" "$af_inet6" "$af_unix" "$af_netlink" "$execve_count" "$helper_count" "$line_count" "$io_uring_total"
}

run_case() {
  local name=$1 file=$2 expect=$3 must=${4-}
  local status=0 output observed
  [[ -f "$file" ]] || die "selftest: missing capture: $file"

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
  if [[ -n "$must" ]] && ! grep -qF -- "$must" <<<"$output"; then
    printf '%s\n' "$output" >&2
    die "selftest: $name did not name $must"
  fi

  printf 'selftest: %s expect=%s observed=%s\n' "$name" "$expect" "$observed"
}

selftest() {
  local dir="$script_dir/tests"
  local tmpdir

  run_case trace-clean.txt "$dir/trace-clean.txt" pass
  run_case trace-injected.txt "$dir/trace-injected.txt" af_inet 'sin_addr=inet_addr("1.1.1.1")'
  run_case trace-no-execve.txt "$dir/trace-no-execve.txt" app_execve
  run_case trace-no-helper.txt "$dir/trace-no-helper.txt" webkit_helper
  run_case trace-empty.txt "$dir/trace-empty.txt" empty
  run_case trace-netlink.txt "$dir/trace-netlink.txt" pass
  run_case trace-socket.txt "$dir/trace-socket.txt" af_inet6 'socket(AF_INET6,'
  run_case trace-io-uring.txt "$dir/trace-io-uring.txt" io_uring 'io_uring_enter'
  run_case trace-vsock.txt "$dir/trace-vsock.txt" af_vsock 'sa_family=AF_VSOCK'
  run_case trace-af-unknown-numeric.txt "$dir/trace-af-unknown-numeric.txt" numeric '0x2e /* AF_??? */'

  tmpdir="$(mktemp -d "${TMPDIR:-/tmp}/hic-audit-selftest.XXXXXX")"
  trap 'rm -rf -- "$tmpdir"' EXIT

  cat > "$tmpdir/base.trace" <<'TRACE'
 1240 execve("/tmp/.mount_heicimQ4xT2/usr/bin/heic-image-converter", ["/tmp/.mount_heicimQ4xT2/usr/bin/heic-image-converter"], 0x7ffdd00d2e88 /* 68 vars */) = 0
 1240 socket(AF_UNIX, SOCK_STREAM|SOCK_CLOEXEC, 0) = 3
 1240 connect(3, {sa_family=AF_UNIX, sun_path="/run/user/1000/bus"}, 110) = 0
 1240 socket(AF_NETLINK, SOCK_RAW|SOCK_CLOEXEC, NETLINK_ROUTE) = 5
 1240 bind(5, {sa_family=AF_NETLINK, nl_pid=0, nl_groups=00000000}, 12) = 0
 1367 execve("/usr/bin/bwrap", ["bwrap", "--unshare-all"], 0x7fff5c1a0e10 /* 66 vars */) = 0
 1367 execve("/tmp/.mount_heicimQ4xT2/usr/lib/webkit2gtk-4.1/WebKitNetworkProcess", ["WebKitNetworkProcess", "14", "16", "14"], 0x7fff5c1a1120 /* 57 vars */) = 0
 1389 execve("/tmp/.mount_heicimQ4xT2/usr/lib/webkit2gtk-4.1/WebKitWebProcess", ["WebKitWebProcess", "20", "24"], 0x7fff5c1a1450 /* 57 vars */) = 0
TRACE

  inline_case() {
    local name=$1 expect=$2 line=$3 must=${4-}
    local file="$tmpdir/$name.trace"
    cp -- "$tmpdir/base.trace" "$file"
    [[ -z "$line" ]] || printf '%s\n' "$line" >> "$file"
    run_case "$name" "$file" "$expect" "$must"
  }

  inline_case allowlist-pass pass ""
  inline_case socket-af-inet af_inet ' 1240 socket(AF_INET, SOCK_STREAM|SOCK_CLOEXEC, IPPROTO_TCP) = 15'
  inline_case socket-af-inet6 af_inet6 ' 1240 socket(AF_INET6, SOCK_STREAM|SOCK_CLOEXEC, IPPROTO_TCP) = 15'
  inline_case bind-af-inet af_inet ' 1240 bind(15, {sa_family=AF_INET, sin_port=htons(8080), sin_addr=inet_addr("0.0.0.0")}, 16) = 0'
  inline_case connect-af-inet6 af_inet6 ' 1240 connect(15, {sa_family=AF_INET6, sin6_port=htons(443), sin6_flowinfo=htonl(0), sin6_addr=inet_pton(AF_INET6, "2606:4700:4700::1111"), sin6_scope_id=0}, 28) = -1 ENETUNREACH (Network is unreachable)'
  inline_case sendto-af-inet af_inet ' 1240 sendto(15, [{nlmsg_len=1}], 1, MSG_NOSIGNAL, {sa_family=AF_INET, sin_port=htons(53), sin_addr=inet_addr("1.1.1.1")}, 16) = 1'
  inline_case sendmsg-af-packet af_packet ' 1240 sendmsg(15, {msg_name={sa_family=AF_PACKET, sll_family=AF_PACKET, sll_protocol=htons(ETH_P_ALL), sll_ifindex=if_nametoindex("eth0"), sll_hatype=0, sll_pkttype=0, sll_halen=0}, msg_namelen=20, msg_iov=[{iov_base="x", iov_len=1}], msg_iovlen=1, msg_controllen=0, msg_flags=0}, MSG_NOSIGNAL) = 1'
  inline_case recvfrom-af-vsock af_vsock ' 1240 recvfrom(15, [{nlmsg_len=1}], 1, MSG_DONTWAIT, {sa_family=AF_VSOCK, sin_port=htons(1024), svm_cid=2, svm_flags=0}, [16]) = 1'
  inline_case recvmsg-af-xdp af_xdp ' 1240 recvmsg(15, {msg_name={sa_family=AF_XDP, sxdp_family=AF_XDP, sxdp_flags=0, sxdp_queue_id=0, sxdp_shared_umem_fd=0}, msg_namelen=16, msg_iov=[{iov_base="x", iov_len=1}], msg_iovlen=1, msg_controllen=0, msg_flags=0}, 0) = 1'
  inline_case socketpair-af-tipc af_tipc ' 1240 socketpair(AF_TIPC, SOCK_RDM|SOCK_CLOEXEC, 0, [15, 16]) = 0'
  inline_case socket-af-bluetooth af_bluetooth ' 1240 socket(AF_BLUETOOTH, SOCK_RAW|SOCK_CLOEXEC, BTPROTO_HCI) = 15'
  inline_case getsockname-af-packet af_packet ' 1240 getsockname(15, {sa_family=AF_PACKET, sll_family=AF_PACKET, sll_protocol=htons(ETH_P_ALL), sll_ifindex=if_nametoindex("eth0"), sll_hatype=0, sll_pkttype=0, sll_halen=0}, [20]) = 0'
  inline_case socket-hex-comment numeric ' 1241 socket(0x2e /* AF_??? */, SOCK_STREAM|SOCK_CLOEXEC, 0) = -1 EPERM (Operation not permitted)'
  inline_case connect-hex-comment numeric ' 1241 connect(3, {sa_family=0x2e /* AF_??? */, sa_data="...", ...}, 32) = -1 EINVAL (Invalid argument)'
  inline_case socket-dec numeric ' 1242 socket(9999, SOCK_STREAM|SOCK_CLOEXEC, 0) = -1 EPERM (Operation not permitted)'
  inline_case socket-hex numeric ' 1242 socket(0x270f, SOCK_STREAM|SOCK_CLOEXEC, 0) = -1 EPERM (Operation not permitted)'
  inline_case connect-dec numeric ' 1242 connect(3, {sa_family=9999, sa_data="...", ...}, 32) = -1 EINVAL (Invalid argument)'
  inline_case socket-af-unknown 'af_???' ' 1242 socket(AF_??? , SOCK_STREAM|SOCK_CLOEXEC, 0) = -1 EPERM (Operation not permitted)'
  inline_case socket-empty 'other' ' 1242 socket(, SOCK_STREAM|SOCK_CLOEXEC, 0) = -1 EINVAL (Invalid argument)' '<empty>'
  inline_case io-uring io_uring $' 1240 io_uring_setup(8, {flags=0, sq_thread_cpu=0, sq_thread_idle=0, features=0, wq_fd=0, resv=[1, 1, 1]}) = 6\n 1240 io_uring_enter(6, 2, 2, IORING_ENTER_GETEVENTS, NULL, 8) = 2'

  rm -rf -- "$tmpdir"
  trap - EXIT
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
