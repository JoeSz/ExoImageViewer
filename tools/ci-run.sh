#!/usr/bin/env bash
# Runs a command on GitHub. If it fails, the lines that say why also become a note ("annotation") on the page of the
# run: it can be read without signing in, the log cannot.
#
# Usage: ci-run.sh COMMAND [ARGUMENT ...]

set -uo pipefail

readonly LOG="${RUNNER_TEMP:-/tmp}/ci-run.log"

# What went wrong, without colours: errors of the compiler, tests that failed, else simply the end.
reasons() {
    local plain
    plain="$(sed -E $'s/\x1b\\[[0-9;]*[A-Za-z]//g' "$LOG")"
    grep -E -A 12 '^(error|failures:|---- .* stdout|thread .* panicked)|panicked at|: undefined reference|FAILED$' \
        <<< "$plain" | tail -n 90
    echo "--- the last lines:"
    tail -n 25 <<< "$plain"
}

main() {
    "$@" 2>&1 | tee "$LOG"
    local code="${PIPESTATUS[0]}"
    if [[ "$code" -ne 0 ]]; then
        # GitHub keeps about 4000 characters of a note; a line break inside one is written as %0A.
        reasons | cut -c 1-300 | split -b 3500 - "$LOG.part-"
        local part text
        for part in "$LOG".part-*; do
            text="$(< "$part")"
            text="${text//'%'/%25}"
            text="${text//$'\r'/%0D}"
            echo "::error title=$1 ${2:-}::${text//$'\n'/%0A}"
        done
    fi
    return "$code"
}

main "$@"
