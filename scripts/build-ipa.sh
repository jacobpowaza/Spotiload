#!/usr/bin/env bash
# Builds an unsigned Spotiload.ipa on x86-64 Linux, without Xcode.
#
# The first run downloads about 1.2 GB (Rust, Swift and an iOS SDK) into $SPOTILOAD_TOOLS, and
# touches nothing else on the system. Later runs take about a minute. Needs node, git, curl, gcc
# and python3. On a Mac, use Tauri's normal flow instead: npm run ios:init && npm run ios:build
set -euo pipefail

SWIFT_VERSION=6.4.3
SWIFT_SHA=9456e95bcbf73849dde44c90e94c6e4f747f72b35f70891eb7ea8562a2aea202
SDK_SHA=5e0fd3f01266cce4ce012d4a99b38eb56578fca40d09edc81cd83dee958202fb
MIN_IOS=16.0

cd "$(dirname "$0")/.."
ROOT=$PWD
TOOLS=${SPOTILOAD_TOOLS:-${XDG_CACHE_HOME:-$HOME/.cache}/spotiload-ios}
SWIFT=$TOOLS/swift
SDK=$TOOLS/iPhoneOS16.5.sdk
RES=$TOOLS/swift-ios-resources
OBJ=$TOOLS/obj
BIN=$TOOLS/bin
mkdir -p "$OBJ" "$BIN" "$TOOLS/lib"

step() { printf '\n\033[1m%s\033[0m\n' "$*"; }

# fetch URL SHA256 FILE
fetch() {
  curl -fL --progress-bar "$1" -o "$3.part"
  echo "$2  $3.part" | sha256sum -c --quiet
  mv "$3.part" "$3"
}

# ---------------------------------------------------------------- tools
export RUSTUP_HOME=$TOOLS/rustup CARGO_HOME=$TOOLS/cargo PATH=$TOOLS/cargo/bin:$PATH
if [ ! -x "$CARGO_HOME/bin/cargo" ]; then
  step "Installing Rust"
  curl -fsSL https://sh.rustup.rs | sh -s -- -y --no-modify-path --profile minimal
fi
rustup target add aarch64-apple-ios

if [ ! -x "$SWIFT/usr/bin/swiftc" ]; then
  step "Installing Swift $SWIFT_VERSION"
  fetch "https://download.swift.org/swift-$SWIFT_VERSION-release/ubuntu2404/swift-$SWIFT_VERSION-RELEASE/swift-$SWIFT_VERSION-RELEASE-ubuntu24.04.tar.gz" "$SWIFT_SHA" "$TOOLS/swift.tar.gz"
  mkdir -p "$SWIFT" && tar xzf "$TOOLS/swift.tar.gz" -C "$SWIFT" --strip-components=1 && rm "$TOOLS/swift.tar.gz"
fi
if [ ! -d "$SDK" ]; then
  step "Installing the iOS SDK"
  fetch https://github.com/theos/sdks/releases/download/master-146e41f/iPhoneOS16.5.sdk.tar.xz "$SDK_SHA" "$TOOLS/sdk.tar.xz"
  tar xJf "$TOOLS/sdk.tar.xz" -C "$TOOLS" && rm "$TOOLS/sdk.tar.xz"
fi
if [ ! -d "$TOOLS/swift-rs" ]; then
  git -c advice.detachedHead=false clone -q --depth 1 --branch 1.0.9 https://github.com/Brendonovich/swift-rs "$TOOLS/swift-rs"
fi
if [ ! -f "$RES/apinotes/os.apinotes" ]; then
  # The Linux toolchain's own resources include Linux's Dispatch, which clashes with Apple's.
  # iOS builds need only the compiler's shims and headers, plus API notes Linux builds leave out.
  mkdir -p "$RES/iphoneos" "$RES/apinotes"
  for d in shims clang host pm; do ln -sfn "$(readlink -f "$SWIFT/usr/lib/swift/$d")" "$RES/$d"; done
  cp "$SWIFT"/usr/lib/swift/apinotes/* "$RES/apinotes/"
  for f in Dispatch os; do
    curl -fsSL "https://raw.githubusercontent.com/swiftlang/swift/swift-$SWIFT_VERSION-RELEASE/apinotes/$f.apinotes" -o "$RES/apinotes/$f.apinotes"
  done
fi
# Distributions such as Arch ship only the wide-character ncurses, which is compatible.
if ! ldconfig -p | grep -q 'libncurses\.so\.6'; then
  ln -sf "$(ldconfig -p | awk '/libncursesw\.so\.6/ { print $NF; exit }')" "$TOOLS/lib/libncurses.so.6"
fi

# Swift's bundled lld refuses to link for iOS; the one that comes with Rust doesn't.
LLD=$(find "$RUSTUP_HOME/toolchains" -name rust-lld -type f | head -1)
wrapper() { printf '#!/bin/sh\nexport LD_LIBRARY_PATH="%s"\nexec %s "$@"\n' "$TOOLS/lib" "$2" > "$BIN/$1" && chmod +x "$BIN/$1"; }
# The last matching prefix wins, so the home folder goes first. Keeps your user name out of the app.
CLANG_FLAGS="-target arm64-apple-ios$MIN_IOS -isysroot $SDK -ffile-prefix-map=$HOME=/build -ffile-prefix-map=$TOOLS=/tools"
wrapper ld64.lld "$LLD -flavor darwin"
wrapper cc "$SWIFT/usr/bin/clang $CLANG_FLAGS"
wrapper cxx "$SWIFT/usr/bin/clang++ $CLANG_FLAGS"
wrapper ar "$SWIFT/usr/bin/llvm-ar"
wrapper swiftc "$SWIFT/usr/bin/swiftc -target arm64-apple-ios$MIN_IOS -sdk $SDK -resource-dir $RES -module-cache-path $TOOLS/modules -runtime-compatibility-version none -file-prefix-map $HOME=/build"

# ---------------------------------------------------------------- build
step "Building the interface"
[ -d node_modules ] || npm ci
npm run build

step "Building Rust"
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME=/build"$'\x1f'"--remap-path-prefix=$TOOLS=/tools"$'\x1f'"--remap-path-prefix=$ROOT=/spotiload"
export SDKROOT=$SDK IPHONEOS_DEPLOYMENT_TARGET=$MIN_IOS CRATE_CC_NO_DEFAULTS=1 CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$TOOLS/target}
export CC_aarch64_apple_ios=$BIN/cc CXX_aarch64_apple_ios=$BIN/cxx AR_aarch64_apple_ios=$BIN/ar
cargo rustc -p spotiload --lib --release --target aarch64-apple-ios --features tauri/custom-protocol --crate-type staticlib
TAURI=$(cargo metadata --format-version 1 --filter-platform aarch64-apple-ios | node -e 'let s="";process.stdin.on("data",d=>s+=d).on("end",()=>console.log(JSON.parse(s).packages.find(p=>p.name==="tauri").manifest_path.replace("/Cargo.toml","")))')

step "Building Swift"
module() { # NAME OBJECT SOURCES...
  local name=$1 out=$2; shift 2
  "$BIN/swiftc" -swift-version 5 -O -wmo -parse-as-library -emit-module -emit-object -module-name "$name" \
    -I "$OBJ" -o "$OBJ/$out" -emit-module-path "$OBJ/$name.swiftmodule" "$@"
}
mapfile -d '' TAURI_SWIFT < <(find "$TAURI/mobile/ios-api/Sources" -name '*.swift' -print0)
module SwiftRs SwiftRs.o "$TOOLS/swift-rs/src-swift/lib.swift"
module Tauri Tauri.o "${TAURI_SWIFT[@]}"
module SpotiloadBridge Bridge.o "$ROOT"/crates/ios-bridge/ios/Sources/*.swift

step "Linking"
echo 'extern void start_app(void); int main(void) { start_app(); return 0; }' > "$OBJ/main.c"
"$BIN/cc" -c "$OBJ/main.c" -o "$OBJ/main.o"
# From `rustc --print native-static-libs`, plus what the Swift plugin uses. Rust looks classes up by name at
# run time, so the linker can't tell these are needed: never add -dead_strip_dylibs here.
FRAMEWORKS=(CloudKit CoreData CoreFoundation CoreGraphics CoreImage CoreLocation CoreText Foundation QuartzCore
  SafariServices Security UIKit UniformTypeIdentifiers UserNotifications WebKit)
"$BIN/cc" -fuse-ld="$BIN/ld64.lld" -mlinker-version=1000 -o "$OBJ/Spotiload" \
  "$OBJ"/{main,Bridge,Tauri,SwiftRs}.o "$CARGO_TARGET_DIR/aarch64-apple-ios/release/libspotiload_lib.a" \
  -L"$SDK/usr/lib/swift" -lc++ -lobjc -liconv "${FRAMEWORKS[@]/#/-Wl,-framework,}" \
  -Wl,-S,-dead_strip,-adhoc_codesign,-headerpad,0x4000,-rpath,/usr/lib/swift

for f in "${FRAMEWORKS[@]}"; do
  "$SWIFT/usr/bin/llvm-objdump" --macho --dylibs-used "$OBJ/Spotiload" | grep -q "/$f.framework/" || { echo "$f is not linked" >&2; exit 1; }
done

# ---------------------------------------------------------------- package
step "Packaging"
conf() { node -p "require('./src-tauri/tauri.conf.json').$1"; }
rm -rf build && mkdir -p build/Payload/Spotiload.app
APP=build/Payload/Spotiload.app
install -m 755 "$OBJ/Spotiload" "$APP/Spotiload"
printf 'APPL????' > "$APP/PkgInfo"
ICONS=src-tauri/icons/ios
for pair in 20x20@2x:20x20@2x 20x20@3x:20x20@3x 29x29@2x:29x29@2x 29x29@3x:29x29@3x 40x40@2x:40x40@2x 40x40@3x:40x40@3x \
  60x60@2x:60x60@2x 60x60@3x:60x60@3x 76x76@2x:76x76@2x~ipad 83.5x83.5@2x:83.5x83.5@2x~ipad; do
  cp "$ICONS/AppIcon-${pair%%:*}.png" "$APP/AppIcon${pair##*:}.png"
done
cat > "$APP/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key><string>en</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleExecutable</key><string>Spotiload</string>
  <key>CFBundleName</key><string>$(conf productName)</string>
  <key>CFBundleDisplayName</key><string>$(conf productName)</string>
  <key>CFBundleIdentifier</key><string>$(conf identifier)</string>
  <key>CFBundleShortVersionString</key><string>$(conf version)</string>
  <key>CFBundleVersion</key><string>$(conf version)</string>
  <key>CFBundleSupportedPlatforms</key><array><string>iPhoneOS</string></array>
  <key>DTPlatformName</key><string>iphoneos</string>
  <key>DTSDKName</key><string>iphoneos16.5</string>
  <key>MinimumOSVersion</key><string>$MIN_IOS</string>
  <key>LSRequiresIPhoneOS</key><true/>
  <key>UIDeviceFamily</key><array><integer>1</integer><integer>2</integer></array>
  <key>UIRequiredDeviceCapabilities</key><array><string>arm64</string></array>
  <key>UILaunchScreen</key><dict/>
  <key>UIRequiresFullScreen</key><true/>
  <key>CFBundleIcons</key>
  <dict><key>CFBundlePrimaryIcon</key><dict><key>CFBundleIconFiles</key><array>
    <string>AppIcon20x20</string><string>AppIcon29x29</string><string>AppIcon40x40</string><string>AppIcon60x60</string>
  </array></dict></dict>
  <key>CFBundleIcons~ipad</key>
  <dict><key>CFBundlePrimaryIcon</key><dict><key>CFBundleIconFiles</key><array>
    <string>AppIcon20x20</string><string>AppIcon29x29</string><string>AppIcon40x40</string><string>AppIcon76x76</string><string>AppIcon83.5x83.5</string>
  </array></dict></dict>
$(sed -n '/<dict>/,/<\/dict>/p' src-tauri/Info.ios.plist | sed '1d;$d')
</dict>
</plist>
PLIST
python3 - <<'PY'
import os, zipfile
# zipfile keeps Unix modes, so the executable stays executable.
with zipfile.ZipFile("build/Spotiload.ipa", "w", zipfile.ZIP_DEFLATED, compresslevel=9) as ipa:
    for folder, _, files in os.walk("build/Payload"):
        ipa.write(folder, os.path.relpath(folder, "build"))
        for f in sorted(files):
            path = os.path.join(folder, f)
            ipa.write(path, os.path.relpath(path, "build"))
PY
rm -rf build/Payload
step "Built $(du -h build/Spotiload.ipa | cut -f1) build/Spotiload.ipa (unsigned)"
