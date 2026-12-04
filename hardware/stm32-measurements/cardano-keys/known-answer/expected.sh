#!/usr/bin/env bash
# Produce, with independent Cardano tools only, every line the board prints
# in its known-answer section, in the same "name=value" format.
#
#   CARDANO_ADDRESS  path to cardano-address (tested: 4.1.0 release binary)
#   CARDANO_CLI      path to cardano-cli     (tested: 11.7.0.0 release binary)
#
# Usage: expected.sh <work directory>
# Writes <work>/expected.txt and <work>/txid.txt (the message the board signs).
set -euo pipefail

work=${1:?work directory}
mkdir -p "$work"
ca=${CARDANO_ADDRESS:?path to cardano-address}
cli=${CARDANO_CLI:?path to cardano-cli}

cip3_phrase="eight country switch draw meat scout mystery blade tip drift useless good keep usage title"
golden_phrase="test walk nut penalty hip pave soap entry language right filter choice"

# extended_key || chain_code, hex, of a bech32 private key read on stdin
xsk_hex() { "$ca" key inspect | jq -r '.extended_key + .chain_code'; }

out="$work/expected.txt"
: >"$out"

printf 'cip3.master=%s\n' \
  "$(echo "$cip3_phrase" | "$ca" key from-recovery-phrase Icarus | xsk_hex)" >>"$out"
printf 'foo' >"$work/passphrase-foo"
printf 'cip3.master.passphrase-foo=%s\n' \
  "$(echo "$cip3_phrase" | "$ca" key from-recovery-phrase Icarus \
      --passphrase from-utf8 --from-file "$work/passphrase-foo" | xsk_hex)" >>"$out"

root=$(echo "$golden_phrase" | "$ca" key from-recovery-phrase Shelley)
acct0=$(echo "$root" | "$ca" key child 1852H/1815H/0H)
acct1=$(echo "$root" | "$ca" key child 1852H/1815H/1H)
stake=$(echo "$acct0" | "$ca" key child 2/0 | "$ca" key public --with-chain-code)
{
  printf 'root_xsk=%s\n' "$root"
  printf 'acct_xsk.0=%s\n' "$acct0"
  printf 'acct_xsk.1=%s\n' "$acct1"
  printf 'acct_xvk.0=%s\n' "$(echo "$acct0" | "$ca" key public --with-chain-code)"
  printf 'stake_xvk.0=%s\n' "$stake"
} >>"$out"

for ix in 0 1 1442; do
  xsk=$(echo "$acct0" | "$ca" key child "0/$ix")
  xvk=$(echo "$xsk" | "$ca" key public --with-chain-code)
  ent=$(echo "$xvk" | "$ca" address payment --network-tag testnet)
  base=$(echo "$ent" | "$ca" address delegation "$stake")
  {
    printf 'addr_xsk.0.%s=%s\n' "$ix" "$xsk"
    printf 'addr_xvk.0.%s=%s\n' "$ix" "$xvk"
    printf 'enterprise.testnet.0.%s=%s\n' "$ix" "$ent"
    printf 'base.testnet.0.%s.stake.0=%s\n' "$ix" "$base"
  } >>"$out"
  [ "$ix" = 0 ] && { echo "$xsk" >"$work/addr.0.0.xsk"; echo "$ent" >"$work/enterprise.0.0"; }
done

# A fixed, never-submitted testnet transaction paying the 0/0 enterprise
# address from a made-up input; its id is the message the board signs.
"$cli" conway transaction build-raw \
  --tx-in "$(printf '%064d' 0)#0" \
  --tx-out "$(cat "$work/enterprise.0.0")+1000000" \
  --fee 200000 \
  --out-file "$work/tx.body"
"$cli" conway transaction txid --tx-body-file "$work/tx.body" --output-text >"$work/txid.txt"
"$cli" key convert-cardano-address-key --shelley-payment-key \
  --signing-key-file "$work/addr.0.0.xsk" --out-file "$work/addr.0.0.skey"
"$cli" conway transaction witness --tx-body-file "$work/tx.body" \
  --signing-key-file "$work/addr.0.0.skey" --out-file "$work/addr.0.0.witness"

# Key witness CBOR as cardano-cli 11.7 writes it: 82 5820 <vkey> 5840 <signature>
w=$(jq -r .cborHex "$work/addr.0.0.witness")
case "$w" in
  825820*) ;;
  *) echo "unexpected witness encoding: $w" >&2; exit 1 ;;
esac
{
  printf 'witness.0.0.vkey=%s\n' "${w:6:64}"
  [ "${w:70:4}" = 5840 ] || { echo "unexpected signature header in $w" >&2; exit 1; }
  printf 'witness.0.0.signature=%s\n' "${w:74:128}"
  printf 'witness.0.0.verifies=true\n'
} >>"$out"
