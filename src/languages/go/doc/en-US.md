---
name: Go
icon: extensions/go.svg
summary: Errors, completion, navigation, rename, quick fixes and inlay hints with gopls;
  formatting with gofmt; go test in the Tests window.
tags: [go, golang, gopls, gofmt, delve, lsp]
---

# Go

`.go` files get a local analysis with tree-sitter as soon as a file opens, then `gopls` when it is installed.

## Without a server

- Syntax errors.
- File structure (**Ctrl+F12**): functions, types with their fields and methods, interfaces, constants, variables.
- Occurrences of the name under the caret, and **Ctrl+click** to the declaration in the file.
- Completion of the names of the file, the predeclared names, keywords and templates (`func`, `main`, `test`, `iferr`, `forr`, `st`…).
- [Reformat code](./formatting) with gofmt.

## With gopls

- Completion of members after `.`, of the packages not imported yet, tooltips with types and documentation.
- Compiler errors, `go vet` and staticcheck analyses.
- Navigation in the whole module and its dependencies, rename (**Shift+F6**), quick actions (**Alt+Enter**), inlay hints.

Atelier uses the `gopls` of the PATH, else the one `go install` put in `$GOBIN`, `$GOPATH/bin` or `~/go/bin`. **Go: Install Language Server** in Search Everywhere runs `go install golang.org/x/tools/gopls@latest`.

## Running and testing

The gutter shows a run icon on `func main` of a `main` package and on each `Test…`, `Benchmark…`, `Example…` and `Fuzz…` function of a `_test.go` file. Tests run with `go test -json` and fill the Tests window. Search Everywhere has **Go: run**, **test**, **build**, **vet**, **go mod tidy** and **generate**, run from the module of the active file (its `go.mod`). Debugging uses Delve (`dlv dap`) when it is installed.
