#!/usr/bin/env bash
# After bun run build:fixtures. Runs the actual mobile runner with private DO
# storage per suite. Keep going after a failed suite so every failure is visible.
set -eu
umask 077
cd "$(dirname "$0")/.."
unset SEED_AUTH_SESSIONS_FILE EDAYA_SCHOOL_ID EDAYA_TEACHER_EMAIL EDAYA_ACADEMIC_YEAR_ID EDAYA_CLASS_GROUP_ID
export EDAYA_CALENDAR_REFERENCE_DATE=2026-09-17
root="$PWD/.local/app-integration"
mobile=$(python3 scripts/client_workspace.py mobile)
if ! command -v dart >/dev/null || ! command -v flutter >/dev/null; then
  sdk=$(python3 -c 'import json,sys,urllib.parse; print(urllib.parse.unquote(urllib.parse.urlparse(json.load(open(sys.argv[1]))["flutterRoot"]).path))' "$mobile/.dart_tool/package_config.json")
  export PATH="$sdk/bin:$PATH"
fi
all=false
if [ "$#" -eq 0 ]; then
  all=true
  set -- api guardian_v2 teacher_v2
fi
failed=0
for suite in "$@"; do
  case "$suite" in
    api) port=14988 ;;
    guardian_v2) port=14989 ;;
    teacher_v2) port=14990 ;;
    *) echo "Unknown suite $suite" >&2; exit 2 ;;
  esac
  if (
    dir="$root/mobile-$suite"
    export EDAYA_API_URL="http://127.0.0.1:$port"
    export EDAYA_TEST_OTP_FILE="$dir/otp.jsonl" EDAYA_TEST_CLOCK_FILE="$dir/clock" EDAYA_TEST_POLICY_FILE="$dir/subjects.json"
    node tests/client-worker.mjs "mobile-$suite" "$port" --demo-ci >"$root/mobile-$suite.log" 2>&1 &
    server=$!
    trap 'kill "$server" 2>/dev/null || true; wait "$server" || true' EXIT
    trap 'exit 130' INT TERM
    for ((i=0; i<120; i++)); do
      kill -0 "$server" 2>/dev/null || exit 2
      if grep -q '^Ready ' "$root/mobile-$suite.log"; then break; fi
      sleep 1
    done
    grep -q '^Ready ' "$root/mobile-$suite.log" || exit 2
    echo "Running $suite on $EDAYA_API_URL"
    cd "$mobile" || exit 2
    dart run edaya_repo:repo test integration "$suite"
  ); then
    echo "$suite passed"
  else
    echo "$suite failed"
    failed=1
  fi
done
if [ "$all" = true ]; then
  (cd "$mobile" && dart run edaya_repo:repo ci validate-integration) || failed=1
fi
exit "$failed"
