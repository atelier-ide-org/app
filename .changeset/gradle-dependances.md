---
default: minor
---

# Les dépendances résolues de chaque projet dans la fenêtre Gradle

Chaque projet de la fenêtre **Gradle** a un nœud **Dépendances** : ses configurations (`compileClasspath`, `runtimeClasspath`, `testCompileClasspath`…) et l'arbre de leurs dépendances résolues, tel que `gradle dependencies` le donne. Gradle est interrogé en arrière-plan la première fois que le nœud est ouvert. Une version choisie par un conflit s'affiche `1.0 → 2.0`, et les marques du rapport sont gardées : `(*)` pour une dépendance déjà listée, `(c)` pour une contrainte, `(n)` pour une dépendance non résolue, `FAILED` en rouge. Le bouton **Filtrer** de la barre d'outils cherche une dépendance par son nom ou sa version et ouvre le chemin qui y mène.
