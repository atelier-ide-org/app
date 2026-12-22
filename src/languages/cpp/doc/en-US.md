---
name: C/C++
icon: extensions/cpp+cc+cxx+hpp+hh+hxx.svg
summary: Errors, completion, navigation, rename, quick fixes and inlay hints with clangd;
  formatting with clang-format; compile_commands.json for CMake projects.
tags: [c, cpp, c++, clangd, clang-format, cmake, llvm, lsp]
---

# C/C++

`.c`, `.h`, `.cpp`, `.hpp`, `.cc`, `.cxx`, `.hh` and `.hxx` files get a local analysis with tree-sitter as soon as a file opens, then `clangd` when it is installed.

## Without a server

- Syntax errors.
- File structure (**Ctrl+F12**): functions, structs, classes, unions and enums with their members, namespaces, typedefs, macros.
- Occurrences of the name under the caret, and **Ctrl+click** to the declaration in the file.
- Completion of the names of the file, keywords and templates (`main`, `for`, `class`, `inc`, `once`, `guard`…).
- [Reformat code](./formatting) with clang-format, which reads `.clang-format`.

## With clangd

- Completion of members after `.`, `->` and `::`, of the headers, tooltips with types and documentation.
- Compiler errors and clang-tidy checks.
- Navigation through the headers, rename (**Shift+F6**), quick actions (**Alt+Enter**), inlay hints.

Atelier uses the `clangd` of the PATH (also `clangd-18` and the like), then the one of LLVM (`C:\Program Files\LLVM\bin`, Homebrew's `llvm`). **C/C++: Install Language Server** in Search Everywhere downloads the release of clangd from GitHub into the IDE's folder.

clangd needs the flags of the compiler, from `compile_commands.json` at the root of the project or in `build/`. A CMake project without one is told so once; **C/C++: write compile_commands.json** runs `cmake -S . -B build -DCMAKE_EXPORT_COMPILE_COMMANDS=ON`.

## Debugging

A run configuration that starts a program built from C or C++ (`./build/app`, `build\app.exe`) is debugged with codelldb, as Rust is.
