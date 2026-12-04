#!/usr/bin/env bash
# Compare the known-answer lines of a report (board log or host output)
# with the independently produced expected.txt.
#
# Usage: compare.sh <expected.txt> <report>
# Exit 0 only when every expected line appears exactly once in the report,
# no expected name is missing, and the report has no extra known-answer name.
set -euo pipefail

expected=${1:?expected.txt}
report=${2:?report}

n=$(grep -c '=' "$expected")
[ "$n" -ge 20 ] || { echo "expected file has only $n lines" >&2; exit 2; }

names_re=$(cut -d= -f1 "$expected" | sed 's/\./\\./g' | paste -sd'|')
got=$(grep -E "^($names_re)=" "$report" | sort || true)
want=$(sort "$expected")

if [ "$got" = "$want" ]; then
  echo "known-answer: $n of $n lines equal"
else
  echo "known-answer: MISMATCH" >&2
  diff <(echo "$want") <(echo "$got") >&2 || true
  exit 1
fi
