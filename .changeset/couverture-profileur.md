---
default: minor
---

# Couverture de code et profileur

« Exécuter avec la couverture » lance les tests (depuis l'icône de la gouttière, le menu de l'éditeur ou le menu Exécuter) ou la configuration d'exécution choisie avec l'outil de couverture de leur langage : cargo-llvm-cov pour Rust, Vitest, Jest, le lanceur de Node.js, Bun ou c8 pour JavaScript et TypeScript, pytest-cov ou coverage.py pour Python, JaCoCo pour Maven et Gradle. Les lignes exécutées sont marquées en vert dans la gouttière, celles qui ne l'ont pas été en rouge, et celles dont une branche n'a jamais été prise en jaune ; la fenêtre Couverture liste les dossiers et les fichiers avec la part de leurs lignes et de leurs branches couvertes, et ouvre un fichier d'un clic. Un rapport lcov, Cobertura ou JaCoCo du projet s'y ouvre aussi depuis l'arborescence. Quand l'outil manque, l'IDE donne la commande qui l'installe.

« Profiler » lance la configuration d'exécution sous le profileur par échantillonnage de son langage (`--cpu-prof` de Node.js, py-spy pour Python, samply pour Rust et les programmes natifs) ; la fenêtre Profileur montre le flame graph, qu'un clic agrandit sur un appel, et la liste des fonctions avec leur temps propre et leur temps total. Un fichier `.cpuprofile` ou speedscope s'y ouvre aussi depuis l'arborescence.
