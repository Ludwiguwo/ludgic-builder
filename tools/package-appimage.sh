#!/usr/bin/env bash
# Run from the repository root after cargo build --release --locked on Ubuntu x86_64.
set -euo pipefail

output=$(realpath "${1:?Usage: bash tools/package-appimage.sh OUTPUT.AppImage}")
binary=target/release/ludgic-builder
test -x "$binary"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

app="$work/AppDir"
install -Dm755 "$binary" "$app/usr/bin/ludgic-builder"
install -Dm644 assets/ludgic.png "$app/usr/share/icons/hicolor/256x256/apps/ludgic-builder.png"
ln -s usr/share/icons/hicolor/256x256/apps/ludgic-builder.png "$app/ludgic-builder.png"
mkdir -p "$app/usr/share/applications"
cat > "$app/usr/share/applications/ludgic-builder.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=Ludgic Builder
Comment=Build Magic: The Gathering Commander decks
Exec=ludgic-builder
Icon=ludgic-builder
Terminal=false
Categories=Game;CardGame;
EOF
ln -s usr/share/applications/ludgic-builder.desktop "$app/ludgic-builder.desktop"

# GPUI links the X11 keyboard libraries even on Wayland-only desktops.
install -Dm644 -t "$app/usr/lib" \
  /usr/lib/x86_64-linux-gnu/{libxkbcommon.so.0,libxkbcommon-x11.so.0,libxcb-xkb.so.1}
for package in libxkbcommon0 libxkbcommon-x11-0 libxcb-xkb1; do
  install -Dm644 "/usr/share/doc/$package/copyright" "$app/usr/share/doc/$package/copyright"
done
cat > "$app/AppRun" <<'EOF'
#!/bin/sh
dir=$(dirname "$(readlink -f "$0")")
export LD_LIBRARY_PATH="$dir/usr/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
exec "$dir/usr/bin/ludgic-builder" "$@"
EOF
chmod +x "$app/AppRun"

# Pin the runtime too, otherwise appimagetool downloads a moving build.
cd "$work"
curl -fsSL --retry 3 -o appimagetool \
  https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage
curl -fsSL --retry 3 -o runtime \
  https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64
sha256sum --check <<'EOF'
ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0  appimagetool
2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d  runtime
EOF
chmod +x appimagetool
ARCH=x86_64 ./appimagetool --appimage-extract-and-run --no-appstream \
  --runtime-file "$work/runtime" "$app" "$output"

# Exercise the shipped runtime without requiring FUSE or a graphical session.
"$output" --appimage-extract > /dev/null
test -x squashfs-root/AppRun
test -x squashfs-root/usr/bin/ludgic-builder
sh -n squashfs-root/AppRun
cmp "$app/usr/bin/ludgic-builder" squashfs-root/usr/bin/ludgic-builder
cmp "$app/ludgic-builder.desktop" squashfs-root/ludgic-builder.desktop
cmp "$app/ludgic-builder.png" squashfs-root/.DirIcon
diff -r "$app/usr/lib" squashfs-root/usr/lib
/lib64/ld-linux-x86-64.so.2 --library-path squashfs-root/usr/lib --list squashfs-root/usr/bin/ludgic-builder
