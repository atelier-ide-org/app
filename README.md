<p align="center">
  <img src="assets/logo/atelier.svg" alt="Atelier IDE" width="128">
</p>

<h1 align="center">Atelier IDE</h1>

<p align="center">
  <a href="https://github.com/atelier-ide-org/releases/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/atelier-ide-org/releases?color=6d3df5&label=release"></a>
  <a href="https://github.com/atelier-ide-org/app/actions/workflows/release.yml"><img alt="Checks and release of main" src="https://img.shields.io/github/actions/workflow/status/atelier-ide-org/app/release.yml?branch=main&label=main"></a>
  <a href="LICENSE"><img alt="MIT License" src="https://img.shields.io/badge/license-MIT-8b39f6"></a>
  <img alt="Platforms" src="https://img.shields.io/badge/platforms-Windows%20%7C%20macOS%20%7C%20Linux-555">
</p>

<p align="center">
  A fast, modern desktop IDE written in Rust.<br>
  <a href="https://atelier-ide-org.github.io/docs/"><b>Documentation</b></a> ·
  <a href="https://atelier-ide-org.github.io/docs/fr/">Documentation en français</a> ·
  <a href="https://github.com/atelier-ide-org/releases/releases/latest">Download</a> ·
  <a href="CHANGELOG.md">Changelog</a>
</p>

## Features

- **A clean, modern interface**: tool window rails, Search Everywhere, run widget and the shortcuts of IntelliJ (Windows/Linux or macOS), VS Code or Eclipse, chosen in Settings > Keymap, where each one, editor commands included, can be changed. Interface in English and French.
- **View › Appearance** as in IntelliJ: full screen, distraction-free mode (the editor alone, its text in a centered column), Zen mode (both) and presentation mode (full screen, larger font, set in Settings › Appearance). Esc leaves a mode and puts the tool windows back.
- **Settings sync**: export and import of the settings (theme, fonts, language, editor options, themes, live templates, dictionary, AI providers without their keys), a sync folder (OneDrive, Dropbox, Git), or a private GitHub Gist of your own account through the GitHub CLI (`gh`), as IntelliJ's Settings Sync: read at start when another machine changed it, written a few seconds after a change, with a backup and an undo before the settings of the Gist are taken.
- **Themes**: Islands, Material and Cuboid, each in a dozen color schemes, light or dark with the system. A theme of your own is a JSON file: colors, components (buttons, tabs, menus, windows…), fonts and icons.
- **Code intelligence** for JavaScript, TypeScript, Rust, Java, Python, Go and C/C++: tree-sitter right away, then tsserver, rust-analyzer, jdtls, pyright, gopls or clangd (completion, navigation, rename, quick actions, inlay hints, reformat). Go also gets `go test` in the Tests window and Delve in the debugger. A C or C++ file with a `main` runs and debugs from the gutter or Shift+F10/Shift+F9: built with its CMake project (in Debug), its `Makefile` or Meson, else alone with clang, gcc or MSVC, then debugged with codelldb; CTest and GoogleTest tests run in the Tests window.
- **Kotlin**: coloring, structure, completion, navigation, rename and formatting with `kotlin-lsp` or `kotlin-language-server` (downloaded and checked by the IDE); `fun main` and the tests run from the gutter through Gradle or `kotlinc`, and `fun main` is debugged with java-debug once built by Gradle, Maven or `kotlinc`.
- **C#**: structure, completion, navigation, rename and formatting with `csharp-ls` (installed as a .NET tool) or OmniSharp; projects run with `dotnet run`, xUnit, NUnit and MSTest tests with `dotnet test` and their results in the Tests window; programs are debugged with netcoredbg (downloaded and checked by the IDE).
- **TOML**: errors, completion and hover with taplo, `Cargo.toml`, `pyproject.toml`, `rust-toolchain.toml` and `.cargo/config.toml` checked against their SchemaStore schemas; the keys of `Cargo.toml` completed without it.
- **AI inline completion**: a pause in the typing at the end of a line asks the provider chosen for completion in the AI assistant (Anthropic, OpenAI, Gemini, Mistral, Ollama or any OpenAI-compatible server) for the code that follows, shown dimmed after the caret; Tab accepts it, Ctrl+→ its next word, Escape dismisses it (rebindable in Settings › Keymap), and the AI button of the status bar turns it on or off. Nothing is sent from `.env` files, keys and files named as secrets or credentials.
- **Intentions (Alt+Enter)** as in IntelliJ, without a server, about a hundred: flip a comparison, De Morgan, invert an `if`, merge or split nested `if`s, return the condition, add an `else` or a `default`, ternary ↔ `if`, `??` and `?:`, `if` chain ↔ `switch` (and `match` in Rust), `if let` ↔ `match`, `a?.b`, `is None`, `Objects.equals`, redundant parentheses, split a declaration, put a call in a variable, `let` → `const`, explicit type ↔ `var`, destructuring and shorthand properties, arrow function ↔ function, `for…of` ↔ `forEach`, loops over elements or indexes, `enumerate` and `withIndex()`, add `await`, `pub`, `const fn` and `#[derive(Debug)]` in Rust, `@Override` and `static` in Java, `lambda` ↔ `def`, return types and named ↔ default exports, `Some(…)`/`Ok(…)` and `?` in Rust, sort imports, template literals ↔ concatenation, `format!` and f-strings, text blocks, raw strings, char ↔ string, number bases and `_` separators.
- **Override Methods (Ctrl+O)** in Java, Rust, TypeScript and JavaScript: the methods of the base classes in a list to check, written in the class at the caret; in TypeScript and JavaScript they call `super`, with `override` when `tsconfig.json` sets `noImplicitOverride`.
- **Move (F6)** in Java, through jdtls: a class to another package, a static member to another class, an instance method to the type of one of its fields or parameters, chosen in a filtered list, with the references updated.
- **Git**: commit window, log with branch graph, branch widget, diff, conflict resolution, blame.
- **Changelists and shelf**: group the changes of the Commit window in named changelists (drag and drop, Move to Another Changelist with F6, only the active list checked for the commit), and shelve changes as a patch kept in the project, to unshelve later with a three-way merge.
- **Before Commit checks**: Reformat code, Optimize imports and Cleanup (the fixes the language servers mark as safe) on the files committed whole, from the Commit options; the analysis before a commit lists the problems with a Fix button for each one that has a safe fix, and Fix All.
- **Spell checking of names**: the names the code declares (`fn`, `let`, `class`…) are checked word by word, camelCase, snake_case and SCREAMING_CASE split, short words and the usual abbreviations (`ctx`, `cfg`, `idx`…) left out; Alt+Enter renames the name with a suggestion.
- **JSON and YAML schemas of SchemaStore**: the catalog of schemastore.org names the schema of hundreds of files (`tsconfig.json`, `.gitlab-ci.yml`, `docker-compose.yml`…), downloaded once and kept for offline use, for the problems and the completion; the schemas of the plugins come first, and the status bar chooses the schema of a file.
- **Partial commit from the diff**: a checkbox by each change of the diff of a file, in step with the hunks of the Commit window, for modified, renamed and added files.
- **Local History**: a copy of each file at every save, to compare and restore; the history of a folder or of the whole project (File › Local History, or a folder of the project tree), filtered by path, with deleted files to bring back, and labels put by hand (Put Label…), before a Git update and before a refactoring (rename, change signature, move, extract, inline, or a server edit of several files).
- **Services, TODO and bookmarks**: the Services window (Alt+8) lists the run configurations, the debug session, the Docker containers, the Kubernetes contexts and the saved connections of the database plugin; the TODO window finds the comments that match the patterns of Settings › Editor › TODO (regular expressions, `\btodo\b.*` and `\bfixme\b.*` by default), with a filter; bookmarks (F11, Shift+F11) take a description and a number with Ctrl+F11, shown in their list and as the tooltip of their mark, edited with F2 in the list or from the gutter.
- **Interactive rebase**: from a commit of the log, pick, reword, squash, fixup, drop and reorder the commits up to HEAD, then continue, skip or abort on a conflict; cherry-pick only the chosen changes of a commit.
- **Pull requests**: list, open, check out, comment, review (with comments on lines), merge, close and create the pull requests of GitHub (`gh`) and the merge requests of GitLab (`glab`) in a tool window.
- **Tests**: run a test, a group or a file from the editor gutter, with the results as a tree (Cargo, Vitest, Jest, Node.js, Bun, pytest, Maven, Gradle).
- **Coverage and profiler**: Run with Coverage for tests and run configurations (cargo-llvm-cov, Vitest, Jest, Node.js, Bun, c8, pytest-cov, coverage.py, JaCoCo for Java and Kotlin, `go test -coverprofile` and `go build -cover` for Go, coverlet and dotnet-coverage for C#, clang or gcovr for C and C++ built by CMake), with green, yellow and red bars in the gutter, the share of lines covered next to the files and folders of the project tree, and a Coverage window of files and folders; Profile a run configuration (Node.js `--cpu-prof`, py-spy, `go test -cpuprofile` read through `go tool pprof -raw`, dotnet-trace for C#, Java Flight Recorder for `java`, samply for Rust, Go, C, C++ and other native programs) and see a flame graph and the hot functions in the IDE, a samply profile still opening in the Firefox Profiler on demand.
- **Debugger**: breakpoints in the gutter (turned off without being removed, or all muted at once), stepping, frames, variables and a console, through the Debug Adapter Protocol (codelldb for Rust, js-debug for Node.js, debugpy for Python, java-debug for Java).
- **Project Structure** (Ctrl+Alt+Shift+S): the modules of Maven, Gradle, Cargo and npm builds, where the language level, the SDK, the dependencies and the source folders are changed in the build file itself, with a preview, and undone in the editor; the Gradle version catalog (`libs.versions.toml`) is read.
- **Project tools**: terminal, run configurations, npm, Maven, Gradle, translations, Kubernetes, and viewers for Markdown, Mermaid, SVG, CSV and images.
- **Docker**: containers, images, volumes and networks of the local daemon in a tool window and in Services (Alt+8): start, stop, logs (one console per container), shell, inspect (JSON in a read-only editor tab), run, pull and remove; Compose up and down, a service from the gutter of `compose.yaml`; Dockerfile coloring and image build. It drives the installed `docker` command.
- **HTTP Client**: run the requests of `.http` and `.rest` files as in IntelliJ, from a green icon in the gutter or Ctrl+Enter, with `{{variables}}`, the environments of `http-client.env.json`, and the responses (status, time, headers, JSON indented) kept in a window with their history; response handler and pre-request scripts (`client.test`, `client.global.set`) run with Node.js, and requests are imported from and copied as cURL.
- **Native plugins** to install from **Plugins › Marketplace**: a database viewer (MongoDB, PostgreSQL, MySQL), a Microsoft Office viewer, a media player and a 3D model viewer. They keep their dependencies out of the IDE; `atelier-cli` (in `api/`) creates and compiles new ones.
- **AI assistant**, with the provider of your choice: Anthropic, OpenAI, Google Gemini, Mistral, a local Ollama, or any OpenAI-compatible server (OpenRouter, Groq, DeepSeek, LM Studio…), set up in Settings › Tools › AI Assistant with a provider and model per use; the API keys stay in the credential store of the system.
- **AI Assistant**: a chat tool window with the provider and model of your choice per conversation (Anthropic, OpenAI, Gemini, Mistral, Ollama or any OpenAI-compatible server), the current file, the selection, files added with `@` and the problems as context, code blocks to insert, apply after a diff or save as a new file, and conversations kept per project; AI actions on the code from the editor menu and Find Action (explain, find problems, refactor, document, generate tests, fix, translate), Fix with AI on a problem (Alt+Enter), and commit messages written from the diff in the style of the repository.
- **For AI agents**: an MCP server for Claude Code, Codex and Gemini CLI, AI sessions, a context graph, and commits that follow the conventions of the repository.
- **Updates itself**: a Windows installer, an `atelier` command on the PATH, and a launcher that keeps the IDE up to date.

## Install

- **Windows**: run `atelier-setup-windows-x86_64.exe` from the [latest release](https://github.com/atelier-ide-org/releases/releases/latest).
- **Linux and macOS**: download the launcher of your platform (`atelier-<os>-<arch>`) from the latest release and start it; it installs and updates the IDE next to itself.

Then `atelier .` opens the current folder in a new window (`-r` hands it to an open window instead). See [Installation](https://atelier-ide-org.github.io/docs/guide/getting-started).

## Build from source

You need stable Rust and a native toolchain (on Windows, the Visual Studio Build Tools with the C++ workload). The compiler is fixed by `rust-toolchain.toml`. The IDE needs its submodule `api/` (the interface of the native plugins); the others are repositories of their own, never built with the IDE: the native plugins (`plugins/<name>`, each built alone) and the documentation (`docs/`).

```bash
git submodule update --init api   # or clone with --recurse-submodules
cargo run -- test/fixtures/demo   # the IDE on the multi-language project of the tests
cargo dev                         # hot reload while you work on the IDE
cargo build --release             # target/release/atelier-ide(.exe)
```

Before a pull request:

```bash
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

A change worth a line in the changelog comes with a file in `.changeset/` (see [Versions & releases](https://atelier-ide-org.github.io/docs/contributing/releases)). The architecture and the development tools are described in [Development](https://atelier-ide-org.github.io/docs/contributing/development).

## Documentation

The documentation has a repository of its own, [atelier-ide-org/docs](https://github.com/atelier-ide-org/docs) (VitePress, with [Bun](https://bun.sh)), in English and French, published at <https://atelier-ide-org.github.io/docs/>. It is the submodule `docs/`. The pages of the plugins and languages stay next to their code, in the `doc` folder of each one (here, or in the repository of a native plugin).

## License

Atelier IDE is released under the [MIT License](LICENSE). The bundled Source Sans 3, Inter, Source Code Pro, JetBrains Mono and Roboto Mono fonts are under the SIL Open Font License (`assets/fonts/`). The icons of the Material theme are Google's Material Symbols, under the Apache License 2.0 (`src/themes/builtin/material/icons/`).
