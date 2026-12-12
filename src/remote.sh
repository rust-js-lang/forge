# Executed over the operator's existing SSH connection. Keep stdout JSON-only.
set -eu
# Read the entire SSH script before any child can consume its input.
worker() {
mode=$1
run=$2
export PATH="$HOME/.cargo/bin:$HOME/.bun/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
for tool in node git rustup cargo rustc bun; do
  command -v "$tool" >/dev/null || { echo "$tool missing from non-interactive PATH" >&2; exit 1; }
done
store="$HOME/.cache/rust-js-forge"
source_url="https://github.com/rust-js-lang/rust-js.git"
case "$(uname -s)" in
  Darwin) boot=$(sysctl -n kern.bootsessionuuid) ;;
  Linux) boot=$(cat /proc/sys/kernel/random/boot_id) ;;
  *) echo "Unsupported worker OS" >&2; exit 1 ;;
esac
test -n "$boot"
machine=$(node -e 'process.stdout.write(require("crypto").createHash("sha256").update(process.argv.slice(1).join(":")).digest("hex"))' "$run" "$boot")
if [ "$mode" = probe ]; then
  if [ -e "$store/active" ]; then echo "Forge workspace busy" >&2; exit 1; fi
  if [ -e "$store/source" ]; then
    cd "$store/source"
    origin=$(git remote get-url origin)
    test "$origin" = "$source_url" || { echo "unexpected worker origin" >&2; exit 1; }
    changes=$(git --no-optional-locks status --porcelain --untracked-files=all)
    test -z "$changes" || { echo "dirty or incomplete worker checkout" >&2; exit 1; }
  fi
  bun_version=$(bun --version)
  node -e 'console.log(JSON.stringify({machine:process.argv[1],bun:process.argv[2],arch:process.platform+"-"+process.arch,node:process.version}))' "$machine" "$bun_version"
  exit
fi
test "$mode" = run
revision=$3
part=$4
test "$machine" = "$5" || { echo "worker changed since probe" >&2; exit 1; }
mkdir -p "$store"
cd "$store"
mkdir active || { echo 'Forge workspace busy, inspect ~/.cache/rust-js-forge/active' >&2; exit 1; }
trap 'rmdir "$store/active"' EXIT
{
  if [ -e source ]; then
    changes=$(git -C source status --porcelain --untracked-files=all)
    test -z "$changes" || { echo "worker checkout changed after probe" >&2; exit 1; }
  else
    git clone --no-checkout --depth 1 "$source_url" source
  fi
  cd source
  test "$(git remote get-url origin)" = "$source_url"
  git fetch --depth 1 origin "$revision"
  git checkout --detach "$revision"
  head=$(git rev-parse HEAD)
  test "$head" = "$revision"
  changes=$(git status --porcelain --untracked-files=all)
  test -z "$changes"
  rustup show active-toolchain
  bun install --frozen-lockfile
  mkdir -p target
  output="target/worker-$$.json"
  unset FORGE_BINARY_SHA256
  bun scripts/forgeRun.ts "$part" "$output"
  head=$(git rev-parse HEAD)
  test "$head" = "$revision"
  changes=$(git status --porcelain --untracked-files=all)
  test -z "$changes"
} >&2
node -e '
  const [file,commit,run,machine]=process.argv.slice(1);
  const receipt=JSON.parse(require("fs").readFileSync(file,"utf8"));
  console.log(JSON.stringify({...receipt,commit,run,machine}));
' "$output" "$head" "$run" "$machine"
unlink "$output"
}
worker "$@" </dev/null
