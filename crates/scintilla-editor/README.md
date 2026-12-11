# Scintilla Windows adapter

Private, thread-affine adapter for the experimental SQL editor. Scintilla and
Lexilla's SQL lexer are statically linked; no runtime editor DLL is required.
Other platforms keep the egui editor.

Unmodified upstream source archives (including their license notices):

| Archive | Source | SHA-256 |
|---|---|---|
| `scintilla570.zip` | https://www.scintilla.org/scintilla570.zip | `3c295e5d84694b35e5cb7094b78fad617fcc0287390935e381ec2b66d09bb32e` |
| `lexilla560.zip` | https://www.scintilla.org/lexilla560.zip | `141f6b226e537205ae42ebbc847d912884aff7b6dc3a0b2b63a1225348ac2fb9` |

Both use the permissive Scintilla license, reproduced in `LICENSE` for inclusion
with binary distributions. The notices also remain in each archive's `License.txt`.
Updating these archives requires reviewing the
upstream Win32 build source list and rerunning the native interaction tests.

Windows builds need the MSVC C++ desktop tools and Windows SDK in addition to
the Rust toolchain.
