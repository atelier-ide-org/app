---
default: minor
---

# Lancer les tests depuis l'éditeur, avec leurs résultats en arbre

Une icône prend la place du numéro de ligne devant chaque test, chaque groupe de tests et chaque `main` : un clic le lance. Après l'exécution, elle garde un point vert ou rouge.

La fenêtre **Tests** (**Alt+4**) montre les résultats en arbre, avec la sortie de chaque test et des liens vers les lignes citées. On y relance tous les tests (**Ctrl+F5**), seulement ceux en échec, ou une branche de l'arbre, et on arrête l'exécution (**Ctrl+F2**). **Ctrl+Maj+F10** lance le test sous le curseur.

Sont reconnus : `cargo test`, Vitest, Jest, `node:test`, Bun, pytest, Maven et Gradle.
