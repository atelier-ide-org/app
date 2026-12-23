---
default: minor
---

# TOML : serveur de langage et schémas

Les fichiers TOML ont les erreurs, la complétion des clés et les infobulles de taplo (sur le PATH, sinon téléchargé et vérifié par l'IDE depuis « TOML : installer le serveur de langage »). `Cargo.toml`, `pyproject.toml`, `rust-toolchain.toml` et `.cargo/config.toml` sont vérifiés d'après leurs schémas de SchemaStore. Sans taplo, l'IDE montre les erreurs de syntaxe et complète les tables, les clés de `[package]`, `[profile.*]` et `[lib]`, les champs d'une dépendance et les éditions d'un `Cargo.toml`.
