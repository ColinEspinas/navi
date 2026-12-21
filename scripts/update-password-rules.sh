#!/bin/sh
# Takes the latest lists of what sites ask of a password, which share their
# accounts, and where they change passwords, from Apple's
# password-manager-resources, with its licence, into vendor/. Run the tests
# of browser-core after it: they read every entry of the lists.
set -eu
cd "$(dirname "$0")/../vendor/password-manager-resources"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
git clone --quiet --depth 1 https://github.com/apple/password-manager-resources.git "$work/repo"
for list in password-rules shared-credentials shared-credentials-historical \
    change-password-URLs; do
    cp "$work/repo/quirks/$list.json" "$list.json"
done
cp "$work/repo/LICENSE.md" LICENSE.md
git -C "$work/repo" rev-parse HEAD > COMMIT
echo "The lists are of $(cat COMMIT). Now: cargo test -p browser-core password"
