# Build Ludgic Builder

Install [Rust with rustup](https://rustup.rs/) and run the commands for your OS
from the repository root. Keep `Cargo.lock` and the checked-in `assets` directory
in place. Cargo uses the locked dependency versions, including GPUI 0.2.2 and
gpui-component 0.5.1. The first build needs internet access to fetch crates.
The executable embeds the catalog, sample decks, artwork and fonts, so you can
run it outside the repository.

## Windows x64

Install Visual Studio 2022 Build Tools with **Desktop development with C++**,
MSVC x64 build tools, CMake tools and a Windows 10 or 11 SDK. GPUI compiles HLSL
shaders for release builds. In PowerShell, select the SDK's x64 `fxc.exe` explicitly
so GPUI can find it even outside a Developer Command Prompt.

```powershell
rustup toolchain install stable-x86_64-pc-windows-msvc --profile minimal
$env:RUSTUP_TOOLCHAIN = 'stable-x86_64-pc-windows-msvc'
$env:GPUI_FXC_PATH = Get-Item -Path "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\fxc.exe" |
  Sort-Object -Property FullName -Descending |
  Select-Object -First 1 -ExpandProperty FullName
if (-not $env:GPUI_FXC_PATH) { throw 'Install a Windows SDK containing x64\fxc.exe.' }
cargo test --locked
cargo build --release --locked
.\target\release\ludgic-builder.exe
```

## Ubuntu 24.04 x64

The build supports both X11 and Wayland. Launch the app in a graphical session
with a Vulkan-capable driver. The `libvulkan1` package provides the loader.
Install the driver for your GPU separately if needed.

```bash
sudo apt-get update
sudo apt-get install -y --no-install-recommends \
  build-essential clang cmake pkg-config libfontconfig1-dev libfreetype-dev \
  libwayland-dev libx11-dev libxcb1-dev libxkbcommon-dev libxkbcommon-x11-dev libvulkan1
rustup toolchain install stable --profile minimal
export RUSTUP_TOOLCHAIN=stable
cargo test --locked
cargo build --release --locked
./target/release/ludgic-builder
```

To package the release binary on Ubuntu x86_64, run the following with `curl`
installed. The [packaging script](../tools/package-appimage.sh) checks the
SHA-256 hashes of appimagetool 1.9.1 and the 20251108 runtime. It extracts the
finished image and checks the launcher, binary, desktop entry, icon and shared
libraries without FUSE or a graphical session.

```bash
bash tools/package-appimage.sh target/release/ludgic-builder-linux-x86_64.AppImage
```

## macOS

Install the full Xcode app and open it once to finish setup. GPUI uses Xcode's
`metal` and `metallib` to compile shaders. On Xcode 26 and later you may need
Apple's [optional Metal toolchain](https://developer.apple.com/documentation/xcode/downloading-and-installing-additional-xcode-components).
Adjust the Xcode path below if you installed it elsewhere.

```bash
sudo xcode-select --switch /Applications/Xcode.app/Contents/Developer
if ! xcrun -sdk macosx metal --version; then
  xcodebuild -downloadComponent metalToolchain
  xcrun -sdk macosx metal --version
fi
xcrun -sdk macosx --find metallib
rustup toolchain install stable --profile minimal
export RUSTUP_TOOLCHAIN=stable
cargo test --locked
cargo build --release --locked
./target/release/ludgic-builder
```

The commands above build a native executable for your Mac. To also create a
Finder app locally, install `jq`, set `export GITHUB_RUN_NUMBER=1 ARTIFACT=ludgic-builder-macos.zip`,
then run the Bash commands from the **Bundle and ad hoc sign the macOS app**
step in the [build workflow](../.github/workflows/build.yml). Launch it with
`open "target/release/Ludgic Builder.app"`.

## Download a test build

Open **Actions → Build** on GitHub, select the run for your commit and scroll to
**Artifacts**. The workflow runs on pushes, pull requests and manual starts.
Each successful job uploads a standalone file and an archive for testing.
The workflow has read-only repository access and never publishes a GitHub Release.

| Standalone download | How to run |
| --- | --- |
| `ludgic-builder-windows-x64.exe` | Open the executable directly on Windows x64. |
| `ludgic-builder-linux-x86_64.AppImage` | Run `chmod +x ludgic-builder-linux-x86_64.AppImage`, then `./ludgic-builder-linux-x86_64.AppImage`. |
| `ludgic-builder-macos-arm64.dmg` | On Apple silicon, open the disk image, drag **Ludgic Builder** onto **Applications**, then eject the image. |

The AppImage bundles the XKB keyboard libraries. It still needs a compatible
Linux desktop and Vulkan driver. If FUSE is unavailable, run
`./ludgic-builder-linux-x86_64.AppImage --appimage-extract-and-run`.

The DMG and ZIP contain the same ad hoc signed app. CI verifies the disk image,
mounts it read-only and checks the Applications link, signature and arm64 binary.
Apple has not notarized the app. If Gatekeeper blocks it, use the local build
instructions above.

| Archive download | How to run |
| --- | --- |
| `ludgic-builder-windows-x64.zip` | Extract the ZIP and open `ludgic-builder.exe`. |
| `ludgic-builder-linux-x64.tar.gz` | Run `tar -xzf ludgic-builder-linux-x64.tar.gz` and then `./ludgic-builder` on a compatible Linux desktop. |
| `ludgic-builder-macos-arm64.zip` | On Apple silicon, extract the ZIP in Finder and open `Ludgic Builder.app`. |

Linux builds target Ubuntu 24.04. If the binary from the tarball fails to launch,
run `ldd ./ludgic-builder` to identify missing libraries. On Ubuntu, install
`libxkbcommon-x11-0` if `libxkbcommon-x11.so.0` is missing. For older distributions,
build locally.
