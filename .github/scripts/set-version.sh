#!/usr/bin/env bash
#
# Writes a version number into Cargo.toml and Cargo.lock.
#
# Usage: set-version.sh [--check] <version>
#
# With --check, only checks that the version number is valid.

set -euo pipefail

check=false
if [[ "${1:-}" == --check ]]; then
  check=true
  shift
fi
version="${1:-}"

number='(0|[1-9][0-9]*)'
identifier='(0|[1-9][0-9]*|[0-9]*[A-Za-z-][0-9A-Za-z-]*)'
if [[ ! "$version" =~ ^$number\.$number\.$number(-$identifier(\.$identifier)*)?$ ]]; then
  echo "::error::\"$version\" is not a version number such as 1.2.0 or 1.2.0-rc.1 (without a leading v)."
  exit 1
fi
if [[ "$check" == true ]]; then
  exit 0
fi

cd "$(dirname "$0")/../.."
# Only the first match is replaced, which is the version of the package.
NEW_VERSION="$version" perl -0pi -e 's/^version = "[^"]*"/version = "$ENV{NEW_VERSION}"/m' Cargo.toml
cargo update --workspace
