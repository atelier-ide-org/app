---
default: minor
---

# Langages C et C++

Les fichiers `.c`, `.h`, `.cpp`, `.hpp`, `.cc`, `.cxx`, `.hh` et `.hxx` ont une analyse locale avec tree-sitter (erreurs de syntaxe, structure avec structs, classes, enums, namespaces, typedefs et macros, occurrences, Ctrl+clic vers la déclaration, complétion des noms, des mots clés et de modèles), puis clangd quand il est installé : complétion, erreurs du compilateur et de clang-tidy, navigation à travers les en-têtes, renommage, actions rapides, indications en ligne et formatage avec clang-format. clangd est cherché dans le PATH (aussi `clangd-18`…) et dans les dossiers de LLVM ; « C/C++ : installer le serveur de langage » télécharge la version publiée de clangd, vérifiée par son SHA-256, dans le dossier de l'IDE. Un projet CMake sans `compile_commands.json` le signale une fois, et « C/C++ : écrire compile_commands.json » lance la commande cmake qui l'écrit dans `build/`. Une configuration d'exécution qui lance un programme compilé du projet (`./build/app`) se débogue avec codelldb.
