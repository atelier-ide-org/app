---
name: Kotlin
summary: Coloration, structure, complétion, navigation, renommage et formatage de Kotlin avec son
  serveur de langage ; main et tests lancés par Gradle ou kotlinc.
---

# Kotlin

Les fichiers `.kt` et `.kts` sont colorés par l'IDE, qui les lit lui-même dès leur ouverture, puis demande tout le reste au serveur de langage de Kotlin.

## Sans serveur

- Crochets, commentaires et chaînes non fermés.
- Structure du fichier (**Ctrl+F12**) : classes, interfaces, objets, fonctions et propriétés.
- Occurrences, et la déclaration dans le fichier.
- Complétion des mots-clés et des noms du fichier.

## Avec le serveur de langage

Complétion des membres, infobulles, erreurs du compilateur, navigation dans le projet et ses dépendances Gradle, renommage, actions rapides et [Reformater le code](./formatting) (ktfmt).

Le `kotlin-lsp` de JetBrains sur le PATH passe en premier, puis le `kotlin-language-server` de fwcd. Sans l'un ni l'autre, installez-le depuis Rechercher partout (**Kotlin : installer le serveur de langage**) : l'IDE télécharge la version de fwcd dans `~/.atelier/lsp/kotlin-language-server` et la vérifie. Il tourne avec Java 11 ou plus récent (`JAVA_HOME`, sinon le PATH).

## Exécuter

Une icône dans la marge de `fun main` le lance : `gradle run` dans un module Gradle qui a le plugin `application`, sinon compilé par `kotlinc` et lancé par `java`. Les tests (`@Test`) passent par Gradle, comme ceux de Java.
