# Agent guidelines

## Comments

Do not write comments in code or config files (no `//`, `///`, `//!`, `/* */`, or `#` comments). Express intent through clear names, types, and structure instead. Only keep comments or docstrings that tooling or runtime actually reads (e.g. shebangs, `#Requires`, or `argparse(description=__doc__)`).
