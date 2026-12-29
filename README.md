# maclike-win10

A lightweight, pure-Rust desktop shell overlay bringing macOS-inspired UI and workflows to **Windows 10** (Top Status Bar, Dock, Spotlight-style Launcher, and native Win10 Acrylic blur).

## Architecture

```text
maclike/
├── Cargo.toml                 # Cargo workspace
├── config/default.toml        # Default configuration
└── crates/
    ├── maclike-core/          # Win32 system layer (window tracking, taskbar, acrylic blur)
    └── maclike-app/           # Native GPU UI host (Top Bar, Dock) & configuration loader
```

## Prerequisites (Windows 10)

- [Rust toolchain](https://rustup.rs/) (`stable-x86_64-pc-windows-msvc`)
- Visual Studio 2022 Build Tools (Desktop development with C++)

## Getting Started

```powershell
cargo run --package maclike-app
```

Check / lint:

```powershell
cargo check --workspace
cargo clippy --workspace
```

## License

[MIT](LICENSE)
