#!/usr/bin/env bash
# Build/update the local `gh-pages` orphan branch directly from target/demo-site/
# without switching branches or touching the current working tree or index.
#
# Usage:
#   scripts/publish_gh_pages.sh          # update local gh-pages branch only
#   scripts/publish_gh_pages.sh --push   # update and force-push origin gh-pages

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SITE_DIR="$ROOT/target/demo-site"
TEMPLATE="$ROOT/scripts/demo_template.html"

if [[ ! -f "$SITE_DIR/demo.cast" || ! -f "$SITE_DIR/chapters.json" ]]; then
  echo "error: $SITE_DIR/demo.cast not found; run 'python3 scripts/record_demo.py' first." >&2
  exit 1
fi

if [[ -f "$TEMPLATE" ]]; then
  cp "$TEMPLATE" "$SITE_DIR/index.html"
fi
touch "$SITE_DIR/.nojekyll"

TMP_INDEX="$(mktemp -u)"
cleanup() { rm -f "$TMP_INDEX"; }
trap cleanup EXIT

export GIT_INDEX_FILE="$TMP_INDEX"

cd "$ROOT"
# Add every file under target/demo-site/ as top-level paths in the temporary index
while IFS= read -r -d '' file; do
  rel="${file#"$SITE_DIR/"}"
  blob="$(git hash-object -w "$file")"
  git update-index --add --cacheinfo 100644,"$blob","$rel"
done < <(find "$SITE_DIR" -type f -print0 | sort -z)

tree="$(git write-tree)"
commit="$(git commit-tree "$tree" -m "chore(demo): publish ait-tui demo site to gh-pages")"
git update-ref refs/heads/gh-pages "$commit"

echo "Updated local branch 'gh-pages' -> $commit"
git ls-tree -r --name-only gh-pages | sed 's/^/  /'

if [[ "${1:-}" == "--push" ]]; then
  git push --force-with-lease origin gh-pages:gh-pages
  echo "Pushed origin/gh-pages. Enable GitHub Pages from branch 'gh-pages' / root."
else
  echo "Run 'git push -u origin gh-pages' (or pass --push) to publish."
fi
