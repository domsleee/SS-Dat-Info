# Agent guidelines

## Comments

Do not write comments in code or config files (no `//`, `///`, `//!`, `/* */`, or `#` comments). Express intent through clear names, types, and structure instead. Only keep comments or docstrings that tooling or runtime actually reads (e.g. shebangs, `#Requires`, or `argparse(description=__doc__)`).

## Checks

- TAS offline gate (tests, Python/PowerShell tools, x86 C++ policy suites, `cargo fmt`, `cargo clippy`): `just check_all`
- TAS DLL release build: `just tas_dll`
