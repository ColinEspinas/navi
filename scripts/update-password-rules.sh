#!/bin/sh
# Takes the latest list of what sites ask of a password from Apple's
# password-manager-resources, with its licence, into vendor/. Run the tests
# of browser-core after it: they read every rule of the list.
set -eu
cd "$(dirname "$0")/../vendor/password-manager-resources"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
git clone --quiet --depth 1 https://github.com/apple/password-manager-resources.git "$work/repo"
cp "$work/repo/quirks/password-rules.json" password-rules.json
cp "$work/repo/LICENSE.md" LICENSE.md
git -C "$work/repo" rev-parse HEAD > COMMIT
echo "The list is of $(cat COMMIT). Now: cargo test -p browser-core password"
