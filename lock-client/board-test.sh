#!/bin/bash
# Test phones against a real lock, with one person at the button.
#
#   board-test.sh <lock-client program> <file with the lock's live log>
#
# Keep the servo off any lock. The lock must have no phones yet. The results go
# to board-test.txt beside the log. They leave out the setup code and invites.
set -u
client=$1
log=$2
results=$(dirname "$log")/board-test.txt
failed=0
: >"$results"

say() { printf '\n\033[1m%s\033[0m\n' "$*"; }
note() { echo "$*" | tee -a "$results"; }

# try <text that must appear> <name> <arguments...>
try() {
    local expected=$1 name=$2 output
    shift 2
    output=$("$client" "$@" 2>&1)
    if grep -q "$expected" <<<"$output"; then
        note "ok      $name"
    else
        failed=$((failed + 1))
        note "FAILED  $name: $(tail -1 <<<"$output")"
    fi
}

from_log() { sed -n "s/.*$1//p" "$log" | tail -1 | tr -d '[] \r'; }
id_of() { "$client" phones 2>/dev/null | awk -v name="$1" '$NF == name {print $1}'; }

code=$(from_log 'SETUP CODE: ')
if [ -z "$code" ]; then
    echo "The log has no setup code. Does the lock already have phones?"
    exit 1
fi

try "isn't open for pairing" "pairing without the button is refused" pair "$code"

for attempt in 1 2 3; do
    say "Hold the lock's button for about 4 seconds, let go, then press Enter here."
    read -r
    [[ $("$client" --name mac pair "$code" 2>&1) == *Paired* ]] && break
    [ "$attempt" = 3 ] && note "FAILED  pairing" && exit 1
done
note "ok      pairing with the button and the setup code"

try "The lock is" "status" status
try "Unlocked" "unlock" unlock
try "Locked" "lock" lock

invite=$("$client" invite member 2>/dev/null | tail -1)
try "Paired" "a second phone joins by invite" --as second --name second pair "$invite"
try "Unlocked" "the second phone unlocks" --as second unlock
try "Renamed" "rename" rename "$(id_of second)" renamed
try "renamed" "the phone list shows the new name" phones
try "emoved" "remove" remove "$(id_of renamed)"

say "Now press the button briefly, about once a second, until the next message."
"$client" time 2>&1 | tail -1 | tee -a "$results"

say "Thanks, stop pressing. The attacks take about 5 minutes. Leave this running."
"$client" attack 2>&1 | tee "$results.attack" | grep -v "^Look\|^Found"
grep "FAILED\|refused," "$results.attack" >>"$results"

say "Last step: add the lock in Apple Home, with this code: $(from_log 'PairingCode: ')"
echo "This keeps connecting meanwhile. Press Enter once Home shows the lock."
(while :; do "$client" time 2>&1 | tail -1 >>"$results"; done) &
loop=$!
read -r
kill $loop 2>/dev/null
wait $loop 2>/dev/null
sleep 12
grep "MEMORY" "$log" | tail -1 >>"$results"

say "Done. $failed of the first checks failed. Results: $results"
