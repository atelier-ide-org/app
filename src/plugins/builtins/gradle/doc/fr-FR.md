---
name: Gradle
summary: Les projets d’un build Gradle et leurs tâches par groupe, lancées avec gradlew ou gradle.
---

# Gradle

Le plugin intégré **Gradle** ajoute sa fenêtre sur le rail de droite, seulement dans un projet qui a un `settings.gradle` ou un `build.gradle`. Ailleurs, ni sa fenêtre ni ses commandes n'apparaissent.

Les projets du build (`settings.gradle(.kts)`, `rootProject.name` et `include`) et leurs **tâches par groupe**.

Avant tout appel à Gradle, la fenêtre montre les tâches des plugins du fichier de build (`java`, `application`, Spring Boot, Kotlin…) ; **Recharger** demande ensuite à Gradle la liste réelle (`tasks --all`), en arrière-plan. Un double-clic lance la tâche avec `gradlew`, sinon `gradle` (`:app:build` pour un sous-projet), avec le mode hors ligne s'il est coché. Le menu d'un projet affiche ses dépendances dans un terminal ou ouvre son fichier de build.

Sous ses tâches, chaque projet a un nœud **Dépendances** : ses configurations (`compileClasspath`, `runtimeClasspath`, `testCompileClasspath`…) et l'arbre de leurs dépendances résolues, tiré de `gradle dependencies`, demandé en arrière-plan la première fois que le nœud est ouvert. Une version choisie par un conflit s'affiche `1.0 → 2.0` ; les marques du rapport restent : `(*)` pour une dépendance déjà listée, `(c)` pour une contrainte, `(n)` pour une dépendance non résolue, `FAILED` en rouge. **Filtrer**, dans la barre d'outils, cherche une dépendance par son nom ou sa version et ouvre le chemin qui y mène.

Ce que lance cette fenêtre devient une [configuration d'exécution](../guide/running) temporaire.
