#!/usr/bin/env bash
set -euo pipefail

script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd -- "$script_dir/../.." && pwd)"
inventory="$repo_root/THIRD-PARTY-DEPENDENCIES.md"
work=""
trap '[[ -z "$work" ]] || rm -rf -- "$work"' EXIT

usage() {
  cat <<'EOF'
Usage: scripts/appimage/dependencies.sh --write
       scripts/appimage/dependencies.sh --check [path]
       scripts/appimage/dependencies.sh --write-target <triple> <output-path>

Generate THIRD-PARTY-DEPENDENCIES.md, the committed inventory of the Rust
normal-dependency graph and the npm production tree.

  --write         Regenerate the committed inventory in place.
  --check [path]  Regenerate to a temporary file and compare it with the
                  committed inventory, or with path when given. Exits
                  non-zero on any difference.
  --write-target <triple> <output-path>
                  Generate an inventory for another target and write it to
                  output-path, leaving the committed inventory untouched.
                  Supported triples: x86_64-unknown-linux-gnu and
                  x86_64-pc-windows-msvc.
EOF
}

die() {
  printf '%s\n' "$*" >&2
  exit 1
}

platform_for_target() {
  case "$1" in
    x86_64-unknown-linux-gnu) printf 'linux\n' ;;
    x86_64-pc-windows-msvc) printf 'windows\n' ;;
    *) return 1 ;;
  esac
}

write_inventory() {
  local out=$1 triple=${2:-x86_64-unknown-linux-gnu} out_tmp platform
  local tool
  platform="$(platform_for_target "$triple")" \
    || die "dependencies: unsupported target: $triple (supported: x86_64-unknown-linux-gnu, x86_64-pc-windows-msvc)"
  for tool in cargo npm node; do
    command -v "$tool" >/dev/null 2>&1 || die "dependencies: required tool not found on PATH: $tool"
  done

  [[ -n "$work" ]] || work="$(mktemp -d "${TMPDIR:-/tmp}/heic-deps.XXXXXX")"
  local tree_file metadata_file npm_ls_file
  tree_file="$work/rust-tree.txt"
  metadata_file="$work/cargo-metadata.json"
  npm_ls_file="$work/npm-ls.json"

  if ! ( cd -- "$repo_root/src-tauri" && cargo tree --color never --locked --target "$triple" -e normal --prefix none ) >"$tree_file"; then
    die "dependencies: cargo tree failed in src-tauri"
  fi
  if ! ( cd -- "$repo_root/src-tauri" && cargo metadata --locked --format-version 1 ) >"$metadata_file"; then
    die "dependencies: cargo metadata failed in src-tauri"
  fi
  if ! ( cd -- "$repo_root" && npm ls --omit=dev --all --json ) >"$npm_ls_file"; then
    die "dependencies: npm ls failed in the repository root"
  fi

  out_tmp="$work/THIRD-PARTY-DEPENDENCIES.md"
  node - "$tree_file" "$metadata_file" "$npm_ls_file" "$repo_root" "$out_tmp" "$platform" "$triple" <<'NODE'
const fs = require('fs');
const path = require('path');

const [treePath, metadataPath, npmLsPath, repoRoot, outPath, platform, target] = process.argv.slice(2);

function fail(message) {
  process.stderr.write('dependencies: ' + message + '\n');
  process.exit(1);
}

function cmp(a, b) {
  return a < b ? -1 : a > b ? 1 : 0;
}

function isDigits(value) {
  return /^[0-9]+$/.test(value);
}

function cmpVersion(a, b) {
  const pa = a.split('.');
  const pb = b.split('.');
  const length = Math.max(pa.length, pb.length);
  for (let i = 0; i < length; i++) {
    if (pa[i] === undefined) return -1;
    if (pb[i] === undefined) return 1;
    if (isDigits(pa[i]) && isDigits(pb[i])) {
      const diff = Number(pa[i]) - Number(pb[i]);
      if (diff !== 0) return diff < 0 ? -1 : 1;
    } else {
      const diff = cmp(pa[i], pb[i]);
      if (diff !== 0) return diff;
    }
  }
  return 0;
}

function cmpRow(a, b) {
  return cmp(a.name, b.name) || cmpVersion(a.version, b.version);
}

function cell(value) {
  return String(value).trim().replace(/\|/g, '\\|');
}

function requireLicense(value, label) {
  const license = String(value == null ? '' : value).trim();
  if (license === '' || /^(unknown|noassertion)$/i.test(license)) {
    fail('no license identifier for ' + label);
  }
  return license;
}

const metadata = JSON.parse(fs.readFileSync(metadataPath, 'utf8'));
const packages = new Map();
for (const pkg of metadata.packages) {
  const key = pkg.name + '\u0000' + pkg.version;
  if (!packages.has(key)) packages.set(key, pkg);
}

const rootId = metadata.resolve && metadata.resolve.root;
const rootPackage = rootId ? metadata.packages.find((pkg) => pkg.id === rootId) : null;

const rust = new Map();
for (const raw of fs.readFileSync(treePath, 'utf8').split('\n')) {
  const line = raw.trim();
  if (line === '') continue;
  const match = /^(\S+) v([^\s(]+)(?:\s+\([^)]*\))*$/.exec(line);
  if (!match) fail('unexpected cargo tree line: ' + raw);
  const name = match[1];
  const version = match[2];
  if (rootPackage && name === rootPackage.name && version === rootPackage.version) continue;

  const key = name + '\u0000' + version;
  if (rust.has(key)) continue;

  const pkg = packages.get(key);
  if (!pkg) fail('Rust component ' + name + ' v' + version + ' is in the cargo tree but not in cargo metadata');
  const license = requireLicense(typeof pkg.license === 'string' ? pkg.license : '',
    'Rust component ' + name + ' v' + version);
  const source = (pkg.repository || pkg.homepage || '').trim()
    || 'https://crates.io/crates/' + name + '/' + version;
  rust.set(key, { name, version, license, source });
}

const ls = JSON.parse(fs.readFileSync(npmLsPath, 'utf8'));
const npmNames = new Set();
(function walk(dependencies) {
  if (!dependencies) return;
  for (const name of Object.keys(dependencies)) {
    npmNames.add(name);
    walk(dependencies[name].dependencies);
  }
})(ls.dependencies);

function npmLicense(pkg) {
  if (typeof pkg.license === 'string' && pkg.license.trim() !== '') return pkg.license.trim();
  if (pkg.license && typeof pkg.license === 'object'
      && typeof pkg.license.type === 'string' && pkg.license.type.trim() !== '') {
    return pkg.license.type.trim();
  }
  if (Array.isArray(pkg.licenses)) {
    const types = pkg.licenses
      .map((entry) => (typeof entry === 'string' ? entry : entry && entry.type))
      .filter((entry) => typeof entry === 'string' && entry.trim() !== '');
    if (types.length > 0) return types.map((entry) => entry.trim()).join(' OR ');
  }
  return '';
}

function npmSource(pkg) {
  const repository = pkg.repository;
  if (typeof repository === 'string' && repository.trim() !== '') return repository.trim();
  if (repository && typeof repository === 'object'
      && typeof repository.url === 'string' && repository.url.trim() !== '') {
    return repository.url.trim();
  }
  if (typeof pkg.homepage === 'string' && pkg.homepage.trim() !== '') return pkg.homepage.trim();
  return '';
}

const npm = [];
for (const name of Array.from(npmNames).sort(cmp)) {
  const pkgPath = path.join(repoRoot, 'node_modules', ...name.split('/'), 'package.json');
  let pkg;
  try {
    pkg = JSON.parse(fs.readFileSync(pkgPath, 'utf8'));
  } catch (error) {
    fail('cannot read ' + pkgPath + ' for npm component ' + name);
  }
  const license = requireLicense(npmLicense(pkg), 'npm component ' + name + '@' + pkg.version);
  const source = npmSource(pkg) || 'https://www.npmjs.com/package/' + name + '/v/' + pkg.version;
  npm.push({ name, version: pkg.version, license, source });
}

const rustRows = Array.from(rust.values()).sort(cmpRow);
npm.sort(cmpRow);

const headers = {
  linux: [
    'This file inventories every third-party component in the Linux build: the',
    'Rust normal-dependency graph (`cargo tree --locked -e normal`) and the npm',
    'production tree (`npm ls --omit=dev`). It is an inventory, not a bundle of',
    'each package\'s licence text. It excludes build-only tools, and it does not',
    'inventory or reproduce the texts of the GTK/WebKit runtime libraries that',
    'linuxdeploy bundles into the AppImage; those make up most of the artifact\'s',
    'size and carry their own licences.',
    '',
    'Generated by `scripts/appimage/dependencies.sh --write`. Do not edit by hand.',
    '',
  ],
  windows: [
    'This file inventories every third-party component in the Windows build for',
    '`' + target + '`: the Rust normal-dependency graph (`cargo tree --locked',
    '-e normal`) and the npm production tree (`npm ls --omit=dev`). It is an',
    'inventory, not a bundle of each package\'s licence text. It excludes',
    'build-only tools. It also excludes the Microsoft Edge WebView2 Runtime and',
    'the Microsoft Visual C++ 2015-2022 Redistributable: both are supplied by',
    'the operating system, and this repository does not ship either of them.',
    '',
    'Generated by `scripts/appimage/dependencies.sh --write-target ' + target + ' <output-path>`. Do not edit by hand.',
    '',
  ],
};

const header = headers[platform];
if (!header) fail('unknown platform: ' + platform);

const lines = [];
lines.push('# Third-party dependencies');
lines.push('');
for (const line of header) lines.push(line);
lines.push('## Rust (' + rustRows.length + ')');
lines.push('');
lines.push('| Component | Version | License | Source |');
lines.push('| --- | --- | --- | --- |');
for (const row of rustRows) {
  lines.push('| ' + cell(row.name) + ' | ' + cell(row.version) + ' | ' + cell(row.license) + ' | ' + cell(row.source) + ' |');
}
lines.push('');
lines.push('## npm (' + npm.length + ')');
lines.push('');
lines.push('| Component | Version | License | Source |');
lines.push('| --- | --- | --- | --- |');
for (const row of npm) {
  lines.push('| ' + cell(row.name) + ' | ' + cell(row.version) + ' | ' + cell(row.license) + ' | ' + cell(row.source) + ' |');
}
lines.push('');

fs.writeFileSync(outPath, lines.join('\n'));
process.stdout.write('dependencies: ' + rustRows.length + ' rust + ' + npm.length + ' npm components\n');
NODE

  chmod 0644 "$out_tmp"
  mv -f -- "$out_tmp" "$out"
  printf 'dependencies: wrote %s\n' "$out"
}

check_inventory() {
  local target=$1 display=$1 generated
  if [[ "$target" == "$inventory" ]]; then
    display="THIRD-PARTY-DEPENDENCIES.md"
  fi
  [[ -f "$target" ]] || die "dependencies: inventory not found: $target"

  work="$(mktemp -d "${TMPDIR:-/tmp}/heic-deps-check.XXXXXX")"
  generated="$work/generated-inventory.md"
  write_inventory "$generated" >/dev/null

  if cmp -s -- "$generated" "$target"; then
    printf 'dependencies: inventory is current: %s\n' "$display"
    return 0
  fi

  printf 'dependencies: %s differs from the generated inventory\n' "$display" >&2
  diff -u --label "$display" --label 'generated inventory' -- "$target" "$generated" >&2 || true
  printf '%s\n' 'THIRD-PARTY-DEPENDENCIES.md is stale; run scripts/appimage/dependencies.sh --write' >&2
  return 1
}

write_target_inventory() {
  local triple=$1 out=$2 out_abs=$2
  if [[ "$triple" == */* ]]; then
    die "dependencies: --write-target expects a target triple, not a path: $triple"
  fi
  if [[ -d "$(dirname -- "$out")" ]]; then
    out_abs="$(cd -- "$(dirname -- "$out")" && pwd -P)/$(basename -- "$out")"
  fi
  if [[ "$out_abs" == "$inventory" ]]; then
    die "dependencies: --write-target will not write the committed inventory; use --write"
  fi
  write_inventory "$out" "$triple"
}

case "${1-}" in
  --write)
    [[ "$#" -eq 1 ]] || die "dependencies: --write takes no other arguments"
    write_inventory "$inventory"
    ;;
  --write-target)
    if [[ "$#" -lt 2 || -z "${2-}" ]]; then
      die "dependencies: --write-target requires a target triple and an output path"
    fi
    if [[ "$#" -eq 2 && "$2" == */* ]]; then
      die "dependencies: --write-target requires a target triple, then an output path; got a path: $2"
    fi
    if [[ "$#" -lt 3 || -z "${3-}" ]]; then
      die "dependencies: --write-target requires an output path after the target triple: $2"
    fi
    [[ "$#" -eq 3 ]] || die "dependencies: --write-target takes exactly a target triple and an output path"
    write_target_inventory "$2" "$3"
    ;;
  --check)
    [[ "$#" -le 2 ]] || die "dependencies: --check takes at most one path"
    check_inventory "${2:-$inventory}"
    ;;
  -h | --help)
    usage
    exit 0
    ;;
  "")
    usage >&2
    exit 2
    ;;
  *)
    die "dependencies: unknown argument: $1"
    ;;
esac
