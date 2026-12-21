#!/bin/sh
# Makes the identity this Mac signs its builds of the browser with, once:
#
#   scripts/make-signing-identity-macos.sh
#
# A build signed for no one in particular is known to the keychain by a
# fingerprint of its code, which every build changes: each one is asked
# for the keys of the profile again, and "Always Allow" lasts until the
# next. Signed by a certificate, a build is known by that certificate and
# its name: "Always Allow" holds for every build after. The certificate is
# made here, signed by itself: it is trusted by this Mac's keychain only,
# and means nothing to another Mac or to Gatekeeper. Releases are another
# matter (an Apple Developer ID).
#
# It is kept in a keychain of its own, not in the user's login keychain,
# whose password the scripts do not know: this one's is a random one, kept
# in a file only the user's account can read, so scripts/bundle-macos.sh
# can open it and sign without asking anything. Run again, it does nothing
# while the identity is there.
set -eu

name="Navi local signing"
keychain="$HOME/Library/Keychains/navi-signing.keychain-db"
secret="$HOME/.config/navi/signing-keychain-password"

if [ -f "$keychain" ] && [ -f "$secret" ]; then
    security unlock-keychain -p "$(cat "$secret")" "$keychain"
    if security find-certificate -c "$name" "$keychain" >/dev/null 2>&1; then
        echo "the identity \"$name\" is already there, in $keychain"
        exit 0
    fi
fi
if [ -e "$keychain" ]; then
    echo "$keychain is there but cannot be used: delete it, then run this again" >&2
    exit 1
fi

mkdir -p "$(dirname "$secret")"
chmod 700 "$(dirname "$secret")"
umask 077
# LibreSSL's, as macOS ships it: what it writes, `security import` reads.
openssl=/usr/bin/openssl
"$openssl" rand -hex 32 >"$secret"
password="$(cat "$secret")"

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
cat >"$work/request.cnf" <<EOF
[req]
distinguished_name = subject
x509_extensions = extensions
prompt = no
[subject]
CN = $name
[extensions]
basicConstraints = critical, CA:false
keyUsage = critical, digitalSignature
extendedKeyUsage = critical, codeSigning
subjectKeyIdentifier = hash
EOF
"$openssl" req -x509 -newkey rsa:3072 -nodes -days 3650 -sha256 \
    -config "$work/request.cnf" -keyout "$work/key.pem" -out "$work/cert.pem" 2>/dev/null
"$openssl" pkcs12 -export -inkey "$work/key.pem" -in "$work/cert.pem" \
    -name "$name" -passout "pass:$password" -out "$work/identity.p12"

security create-keychain -p "$password" "$keychain"
# Open until the session ends, as the login keychain is.
security set-keychain-settings "$keychain"
security unlock-keychain -p "$password" "$keychain"
security import "$work/identity.p12" -k "$keychain" -P "$password" -T /usr/bin/codesign >/dev/null
# codesign may use the key without asking.
security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$password" "$keychain" >/dev/null

echo "made the identity \"$name\" in $keychain"
echo "scripts/bundle-macos.sh signs with it from now on"
