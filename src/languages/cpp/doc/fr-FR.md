---
name: C/C++
summary: Erreurs, complétion, navigation, renommage, actions rapides et indications en ligne avec
  clangd ; formatage avec clang-format ; compile_commands.json pour les projets CMake.
---

# C/C++

Les fichiers `.c`, `.h`, `.cpp`, `.hpp`, `.cc`, `.cxx`, `.hh` et `.hxx` ont une analyse locale avec tree-sitter dès l'ouverture d'un fichier, puis `clangd` quand il est installé.

## Sans serveur

- Erreurs de syntaxe.
- Structure du fichier (**Ctrl+F12**) : fonctions, structs, classes, unions et enums avec leurs membres, namespaces, typedefs, macros.
- Occurrences du nom sous le curseur, et **Ctrl+clic** vers la déclaration dans le fichier.
- Complétion des noms du fichier, des mots clés et de modèles (`main`, `for`, `class`, `inc`, `once`, `guard`…).
- [Reformater le code](./formatting) avec clang-format, qui lit `.clang-format`.

## Avec clangd

- Complétion des membres après `.`, `->` et `::`, des en-têtes, infobulles avec types et documentation.
- Erreurs du compilateur et vérifications de clang-tidy.
- Navigation à travers les en-têtes, renommage (**Maj+F6**), actions rapides (**Alt+Entrée**), indications en ligne.

Atelier utilise le `clangd` du PATH (aussi `clangd-18` et semblables), puis celui de LLVM (`C:\Program Files\LLVM\bin`, le `llvm` de Homebrew). **C/C++ : installer le serveur de langage** dans Rechercher partout télécharge la version de clangd publiée sur GitHub dans le dossier de l'IDE.

clangd a besoin des options du compilateur, dans `compile_commands.json` à la racine du projet ou dans `build/`. Un projet CMake qui n'en a pas le signale une fois ; **C/C++ : écrire compile_commands.json** lance `cmake -S . -B build -DCMAKE_EXPORT_COMPILE_COMMANDS=ON`.

## Débogage

Une configuration d'exécution qui lance un programme compilé depuis C ou C++ (`./build/app`, `build\app.exe`) se débogue avec codelldb, comme Rust.
