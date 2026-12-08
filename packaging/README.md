# Packaging Korangar for players

`package.sh` produces a single folder (and a zip of it) that contains:

```
Korangar/
├── Korangar.app        macOS application bundle
├── korangar.exe        Windows executable
├── dxcompiler.dll      DirectX Shader Compiler (Windows)
├── dxil.dll            DirectX Shader Compiler (Windows)
├── archive/            client configuration, fonts, textures, ...
├── data.grf            game data
├── rdata.grf           game data
├── licenses/           third-party license notices
└── README.txt          player instructions
```

Both clients load the shared `archive/`, `data.grf` and `rdata.grf` from the
package root, so the game data is only included once.

## Server configuration

The server the client connects to is configured in
`korangar/archive/data/sclientinfo.xml`. This file is not part of the
repository, so that every build can use its own server. Copy the template and
enter the address of the login server:

```bash
cp korangar/archive/data/sclientinfo.xml.dist korangar/archive/data/sclientinfo.xml
```

`package.sh` stops with an error if the file is missing. The copied file is
included in the package as-is; `SERVER_ADDRESS` and `SERVER_PORT` can be used
to overwrite the address for a single package.

## Windows shader compiler

The client uses wgpu's DX12 backend, which needs the DirectX Shader Compiler at
runtime. The package script downloads the official DXC release and places
`dxcompiler.dll` and `dxil.dll` next to `korangar.exe`. This is why the
`static-dxc` wgpu feature is not enabled: its prebuilt library depends on
Visual Studio's ATL (`atls.lib`), which is not available when cross-compiling
with `cargo-xwin` on macOS. The redistributable DLLs are the portable
alternative and work on any Windows 10/11 installation.

## Build requirements

- The Rust nightly toolchain pinned in `rust-toolchain.toml`.
- `slangc` in `PATH` (see `wiki/Installation.md`).
- For the Windows executable, built on macOS:
  - `cargo-xwin` (https://github.com/rust-cross/cargo-xwin/releases)
  - `nasm` (https://www.nasm.us/pub/nasm/releasebuilds/)
  - the `x86_64-pc-windows-msvc` Rust target (`rustup target add x86_64-pc-windows-msvc`)

Run `packaging/setup-windows-cross.sh` once to install the Rust target, the
LLVM tools, `cargo-xwin`, `nasm`, and the `clang-cl`/`lld-link` shims that
`cargo-xwin` needs. It installs everything under `~/.local` and does not touch
the repository.

Alternatively, run the packaging on each platform natively. The project's
`.github/workflows/release.yml` shows how the upstream project builds the
Windows binary on a Windows runner.

## Usage

```bash
packaging/package.sh
```

The result is `dist/Korangar/` and `dist/Korangar-<version>.zip`.

Useful options:

```bash
SKIP_WINDOWS=1 packaging/package.sh                  # macOS-only package
SKIP_MACOS=1 packaging/package.sh                    # Windows-only package
SKIP_GAME_DATA=1 packaging/package.sh                # small package, no GRF files
SERVER_ADDRESS=203.0.113.10 SERVER_PORT=6900 packaging/package.sh
ZIP_METHOD=deflate packaging/package.sh              # smaller but much slower
```

By default the zip **stores** files without recompressing them. `data.grf` and
`rdata.grf` already contain compressed entries, so deflate would add a lot of
packaging time for almost no size reduction.

## Notes

- The macOS bundle is ad-hoc signed, not notarized. Players must right-click
  the app and choose **Open** the first time (or remove the quarantine
  attribute). The README inside the package explains this.
- The Windows executable is unsigned; SmartScreen may show a warning.
- The Windows executable statically links the MSVC runtime, so it does not
  require the Visual C++ Redistributable. It does target `x86-64-v3` (AVX2),
  matching the project's `.cargo/config.toml`; players on older CPUs need a
  build with a lower `target_cpu`.
- The macOS build produced on Apple Silicon is arm64-only.
- The client writes settings and its asset cache to `client/` and `cache/`
  next to the package root, so the folder must be writable.
- Redistributing Gravity's original `data.grf`/`rdata.grf` may violate their
  license. Check that you are allowed to distribute the game data you use.
