---
default: minor
---

# Exécuter, tester et déboguer un fichier C ou C++

Un fichier C ou C++ qui a une fonction `main` a son icône d'exécution dans la marge, et Maj+F10 l'exécute dans une console d'exécution. Il est compilé comme son projet le fait : un projet CMake est configuré dans `build/` en Debug (avec `compile_commands.json` pour clangd) puis compilé avec `cmake --build build`, et le programme lancé est la cible exécutable qui contient le fichier ; un dossier avec un `Makefile` est compilé avec `make`, et son programme est la cible par défaut quand elle est évidente ; un projet Meson est compilé avec `meson compile -C builddir`. Sans projet, le fichier est compilé seul, avec les informations de débogage, par le premier compilateur trouvé : clang, gcc, sinon MSVC (trouvé par `vswhere`, dans l'environnement de `vcvars64.bat`). Les erreurs de compilation s'affichent dans la console, avec des liens vers le fichier et la ligne.

Le même fichier se débogue avec codelldb depuis la marge ou avec Maj+F9 : il est d'abord compilé de la même façon.

Les tests d'un projet CMake qui active CTest (`enable_testing()`) s'exécutent dans la fenêtre Tests, après la compilation, avec leurs résultats lus dans le rapport JUnit de `ctest`. Les tests GoogleTest (`TEST`, `TEST_F`, `TEST_P`) ont leur icône dans la marge et s'exécutent un par un ; sans CTest, le programme de tests GoogleTest est lancé directement et son rapport XML est lu.
