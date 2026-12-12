# Run over the operator's existing SSH connection on a trusted Mac.
# stdout is reserved for the JSON receipt. The coordinator supplies only
# a verified commit hash and a numeric shard.
set -eu
revision=$1
part=$2
export PATH="$HOME/.cargo/bin:$HOME/.bun/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
command -v node >/dev/null || { echo 'node missing from non-interactive PATH' >&2; exit 1; }
store="$HOME/.cache/rust-js-forge"
mkdir -p "$store"
cd "$store"
mkdir active || { echo 'Forge workspace busy, inspect ~/.cache/rust-js-forge/active' >&2; exit 1; }
trap 'rmdir "$store/active"' EXIT
source_url=https://github.com/rust-js-lang/rust-js.git
{
  if [ ! -e source ]; then git clone --no-checkout --depth 1 "$source_url" source; fi
  cd source
  test "$(git remote get-url origin)" = "$source_url"
  if [ -f .git/forge-ready ]; then
    test -z "$(git status --porcelain --untracked-files=all)"
  fi
  git fetch --depth 1 origin "$revision"
  git checkout --detach "$revision"
  touch .git/forge-ready
  test "$(git rev-parse HEAD)" = "$revision"
  test -z "$(git status --porcelain --untracked-files=all)"
  rustup show active-toolchain
  bun install --frozen-lockfile
  mkdir -p target
  output="target/worker-$$.json"
  unset FORGE_BINARY_SHA256
  bun scripts/forgeRun.ts "$part" "$output"
  test "$(git rev-parse HEAD)" = "$revision"
  test -z "$(git status --porcelain --untracked-files=all)"
} >&2
cat "$output"
unlink "$output"
