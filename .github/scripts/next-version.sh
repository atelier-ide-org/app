#!/usr/bin/env bash
# Prints the version the change files of `.changeset/` give to the next release, from the one of
# Cargo.toml and the highest level they name (`default: major`, `minor` or `patch`):
# - from 1.0.0 on: `major` gives X+1.0.0, `minor` X.Y+1.0 and `patch` X.Y.Z+1;
# - before 1.0.0: `major` and `minor` both give 0.Y+1.0, and `patch` 0.Y.Z+1. Leaving 0.x is a
#   decision: start the Release workflow by hand with its version (1.0.0).
#
# Knope alone takes every level one step down before 1.0.0 (`minor` gives 0.Y.Z+1): the Release
# workflow gives it this version (`knope prepare-release --override-version`).
set -euo pipefail

current="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1 | tr -d '\r')"
IFS=. read -r major minor patch <<< "$current"
if ! [[ "$major" =~ ^[0-9]+$ && "$minor" =~ ^[0-9]+$ && "$patch" =~ ^[0-9]+$ ]]; then
  echo "The version of Cargo.toml is not X.Y.Z: $current" >&2
  exit 1
fi

# 0: patch (and the levels that are not one of the three), 1: minor, 2: major.
level=0
found=false
for file in .changeset/*.md; do
  [ -e "$file" ] || continue
  found=true
  # The values of the front matter: the lines between the first two `---`.
  values="$(awk '/^---[[:space:]]*$/ { fences++; next } fences == 1 { sub(/^[^:]*:/, ""); print }' "$file" | tr -d ' \t\r"'"'")"
  for value in $values; do
    case "$value" in
      major) level=2 ;;
      minor) [ "$level" -lt 1 ] && level=1 ;;
    esac
  done
done
if [ "$found" = false ]; then
  echo "No change file in .changeset/: there is no next version." >&2
  exit 1
fi

if [ "$major" = 0 ]; then
  if [ "$level" -ge 1 ]; then
    echo "0.$((minor + 1)).0"
  else
    echo "0.$minor.$((patch + 1))"
  fi
else
  case "$level" in
    2) echo "$((major + 1)).0.0" ;;
    1) echo "$major.$((minor + 1)).0" ;;
    *) echo "$major.$minor.$((patch + 1))" ;;
  esac
fi
