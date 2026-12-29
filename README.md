# Nosih OS dock

A standalone Rust launcher for 64-bit Windows. It sits above the taskbar on the primary display. Windows Explorer and the taskbar stay intact.

Click to launch or focus a pinned executable. Drag between slots to reorder. Right-click to pin an EXE, unpin or quit. Up to 16 paths are saved in %LOCALAPPDATA%\NosihOS\pins.txt. Exit and remove that file to restore defaults.

Dots match visible windows by executable path. Packaged apps and launchers that start a different process may have no dot. The translucent panel uses cached graphics, without live desktop capture.

## Build

With the MSVC Rust toolchain and Visual Studio C++ build tools, run cargo build --release --locked. For the GNU toolchain, run rustup toolchain install stable-x86_64-pc-windows-gnu --profile minimal and then .\build.ps1 in PowerShell.

The portable output is target/release/nosih-os.exe. GitHub Actions uploads it as nosih-os-windows-x64 after tests on each push. The Rust build uses Cargo.toml, Cargo.lock and src. It does not package the separate BubuOS installer, website or assets.

Run with --smoke-test to exercise hidden rendering, or --idle-test for a seven-second hidden message loop that exits automatically.
