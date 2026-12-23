---
default: minor
---

# Structure du projet modifiable et catalogue de versions Gradle

La fenêtre Structure du projet (Ctrl+Alt+Maj+S) modifie maintenant le fichier de build du module : niveau de langage (propriétés `maven.compiler.*` ou réglages du plugin du compilateur Maven, `java { toolchain }` / `sourceCompatibility` de Gradle, `edition` de Cargo), SDK (`rust-version` de Cargo, `engines.node` de `package.json`), ajout et retrait d'une dépendance (`<dependency>` Maven, ligne `implementation(...)` Gradle, `[dependencies]` de Cargo ; `npm install`, `pnpm add`, `yarn add` ou `bun add` lancé dans le terminal pour Node.js) et dossiers de sources et de tests de Maven et Gradle. Chaque modification ne touche que les lignes concernées, garde la mise en forme et les commentaires, s'affiche d'abord en aperçu puis se fait dans l'éditeur du fichier, où Annuler la défait.

Le catalogue de versions de Gradle (`gradle/libs.versions.toml`) est lu : les dépendances `libs.x.y` et `libs.bundles.x` s'affichent avec le module et la version qu'elles désignent, `libs.versions.x` donne la version de Java, et la fenêtre Gradle montre un nœud « Catalogue de versions » (versions, bibliothèques, bundles et plugins).
