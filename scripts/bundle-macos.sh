#!/bin/sh
# Makes Navi.app from a build, on a Mac.
#
#   scripts/bundle-macos.sh [release|debug]
#
# macOS runs Chromium only from an application bundle: the framework sits in
# it, and each kind of helper process is a small application inside it. This
# lays the bundle out, from what `cargo build` left in the target directory
# and the CEF download, and signs it for this machine.
set -eu

profile="${1:-release}"
root="$(cd "$(dirname "$0")/.." && pwd)"
target="${CARGO_TARGET_DIR:-$root/target}/$profile"
cef="${CEF_PATH:-$root/.cef}"
app="$root/dist/Navi.app"

name="Navi"
# Names the application to the system. Changing it makes it another
# application as far as macOS is concerned: its permissions are asked again.
identifier="com.colinespinas.navi"
version="$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/Cargo.toml" | head -1)"

for program in navi-app navi-helper; do
    if [ ! -x "$target/$program" ]; then
        echo "missing $target/$program: build first, with cargo build --$profile" >&2
        exit 1
    fi
done
framework="$(find "$cef" -maxdepth 4 -type d -name 'Chromium Embedded Framework.framework' | head -1)"
if [ -z "$framework" ]; then
    echo "no Chromium Embedded Framework.framework under $cef: the build downloads it" >&2
    exit 1
fi

# The Info.plist of the application, or of one of its helpers.
#   plist <file> <executable> <identifier> <helper: yes|no>
plist() {
    role_keys=""
    if [ "$4" = "yes" ]; then
        # A helper has no icon in the Dock and no menu bar.
        role_keys="    <key>LSUIElement</key>
    <string>1</string>"
    else
        # The application is a browser: the system offers it for web links
        # and for pages saved as files, and lists it among the browsers in
        # its settings.
        role_keys="    <key>CFBundleIconFile</key>
    <string>navi</string>
    <key>CFBundleURLTypes</key>
    <array>
        <dict>
            <key>CFBundleURLName</key>
            <string>Web site URL</string>
            <key>CFBundleTypeRole</key>
            <string>Viewer</string>
            <key>CFBundleURLSchemes</key>
            <array>
                <string>http</string>
                <string>https</string>
            </array>
        </dict>
    </array>
    <key>CFBundleDocumentTypes</key>
    <array>
        <dict>
            <key>CFBundleTypeName</key>
            <string>Web page</string>
            <key>CFBundleTypeRole</key>
            <string>Viewer</string>
            <key>LSHandlerRank</key>
            <string>Alternate</string>
            <key>LSItemContentTypes</key>
            <array>
                <string>public.html</string>
                <string>public.xhtml</string>
            </array>
        </dict>
    </array>"
    fi
    cat > "$1" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key>
    <string>$name</string>
    <key>CFBundleDisplayName</key>
    <string>$name</string>
    <key>CFBundleExecutable</key>
    <string>$2</string>
    <key>CFBundleIdentifier</key>
    <string>$3</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>$version</string>
    <key>CFBundleVersion</key>
    <string>$version</string>
    <key>CFBundleDevelopmentRegion</key>
    <string>en</string>
    <key>LSMinimumSystemVersion</key>
    <string>12.0</string>
    <key>LSEnvironment</key>
    <dict>
        <key>MallocNanoZone</key>
        <string>0</string>
    </dict>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSSupportsAutomaticGraphicsSwitching</key>
    <true/>
    <key>NSCameraUsageDescription</key>
    <string>A site you allowed asks to use the camera.</string>
    <key>NSMicrophoneUsageDescription</key>
    <string>A site you allowed asks to use the microphone.</string>
    <key>NSLocationUsageDescription</key>
    <string>A site you allowed asks where you are.</string>
    <key>NSBluetoothAlwaysUsageDescription</key>
    <string>Finds your phone nearby when you sign in with a passkey it keeps, and the devices a site you allowed asks for.</string>
$role_keys
</dict>
</plist>
EOF
}

rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Frameworks" "$app/Contents/Resources"

cp "$target/navi-app" "$app/Contents/MacOS/$name"

# The icon, written again by the system's own tool from the one in the
# repository: what is in the bundle is then a file macOS made, in the kinds
# it reads, and a source it cannot read stops the build here rather than
# leaving the application with the system's blank icon.
icon_work="$(mktemp -d)"
trap 'rm -rf "$icon_work"' EXIT
iconset="$icon_work/navi.iconset"
iconutil -c iconset -o "$iconset" "$root/crates/app/assets/icon/navi.icns"
large="$iconset/icon_512x512@2x.png"
if [ ! -f "$large" ]; then
    echo "the icon has no 1024 px picture: make it again with tools/icons" >&2
    exit 1
fi
# Each picture the set must have, by its name and its size in pixels; one
# missing is drawn from the largest.
for entry in 16x16:16 16x16@2x:32 32x32:32 32x32@2x:64 128x128:128 \
    128x128@2x:256 256x256:256 256x256@2x:512 512x512:512; do
    picture="$iconset/icon_${entry%%:*}.png"
    if [ ! -f "$picture" ]; then
        pixels="${entry##*:}"
        sips -z "$pixels" "$pixels" "$large" --out "$picture" >/dev/null
    fi
done
iconutil -c icns -o "$app/Contents/Resources/navi.icns" "$iconset"

plist "$app/Contents/Info.plist" "$name" "$identifier" no

# Symbolic links inside the framework are kept as they are.
cp -R "$framework" "$app/Contents/Frameworks/"

# Chromium looks for each helper by the application's name and this suffix.
for suffix in "" " (GPU)" " (Renderer)" " (Plugin)" " (Alerts)"; do
    helper="$name Helper$suffix"
    bundle="$app/Contents/Frameworks/$helper.app"
    mkdir -p "$bundle/Contents/MacOS"
    cp "$target/navi-helper" "$bundle/Contents/MacOS/$helper"
    kind="$(printf '%s' "$suffix" | tr -d ' ()' | tr '[:upper:]' '[:lower:]')"
    plist "$bundle/Contents/Info.plist" "$helper" "$identifier.helper${kind:+.$kind}" yes
done

# Signed by this Mac's own identity where it has one (see
# scripts/make-signing-identity-macos.sh): the keychain then knows every
# build as the same program, and does not ask for the profile's keys again
# after each. Otherwise, as on the machines that build releases, signed for
# no one in particular: enough for the machine that built it, and for
# another once its owner has said the download may run.
signing_keychain="$HOME/Library/Keychains/navi-signing.keychain-db"
signing_secret="$HOME/.config/navi/signing-keychain-password"
signer=-
if [ -f "$signing_keychain" ] && [ -f "$signing_secret" ] \
    && security unlock-keychain -p "$(cat "$signing_secret")" "$signing_keychain" 2>/dev/null \
    && security find-certificate -c "Navi local signing" "$signing_keychain" >/dev/null 2>&1; then
    signer="Navi local signing"
fi
if [ "$signer" = - ]; then
    codesign --force --deep --sign - "$app" >/dev/null 2>&1
else
    codesign --force --deep --keychain "$signing_keychain" --sign "$signer" "$app" >/dev/null 2>&1
fi || {
    echo "the application could not be signed" >&2
    exit 1
}

echo "made $app ($(du -sh "$app" | cut -f1))"
