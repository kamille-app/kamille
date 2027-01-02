#!/usr/bin/env bash
# Give the tested images of a tagged commit their version. Builds nothing, so
# the version has the same digests as the commit. Only release.yml runs this.
set -euo pipefail
version=${1#v}
revision=$(git rev-parse HEAD)
images=(ghcr.io/kamille-app/kamille-api ghcr.io/kamille-app/kamille-web)
notes=$(mktemp)
trap 'rm -f "$notes"' EXIT
sh scripts/release-notes.sh "$version" >"$notes"
if ! git merge-base --is-ancestor "$revision" origin/main; then
  echo "$revision is not on main" >&2
  exit 1
fi
digest() { docker buildx imagetools inspect --format '{{.Manifest.Digest}}' "$1" 2>/dev/null; }
# Check both images before changing either.
for image in "${images[@]}"; do
  if ! tested=$(digest "$image:$revision"); then
    echo "$image has no image for $revision. Wait for Publish images, then run this again." >&2
    exit 1
  fi
  if published=$(digest "$image:$version") && [[ "$published" != "$tested" ]]; then
    echo "$image:$version already names another image. Use a new version." >&2
    exit 1
  fi
done
# An older version, such as a repeated run, must not take latest back.
newest=$(git tag --list 'v[0-9]*' --sort=-v:refname | head -n 1)
for image in "${images[@]}"; do
  tags=(--tag "$image:$version")
  if [[ "$newest" == "v$version" ]]; then tags+=(--tag "$image:latest"); fi
  docker buildx imagetools create "${tags[@]}" "$image:$revision"
done
if ! gh release view "v$version" >/dev/null 2>&1; then
  latest=false
  if [[ "$newest" == "v$version" ]]; then latest=true; fi
  {
    cat "$notes"
    printf '\nImages of commit `%s`:\n\n' "$revision"
    for image in "${images[@]}"; do
      printf -- '- `%s@%s`\n' "$image:$version" "$(digest "$image:$version")"
    done
  } | gh release create "v$version" --verify-tag --title "Kamille $version" --latest="$latest" --notes-file -
fi
