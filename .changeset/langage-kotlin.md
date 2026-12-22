---
default: minor
---

# Langage Kotlin

Les fichiers `.kt` et `.kts` sont colorés, et le serveur de langage de Kotlin (le `kotlin-lsp` de JetBrains ou le `kotlin-language-server` de fwcd sur le PATH, sinon la version de fwcd que l'IDE télécharge et vérifie depuis « Kotlin : installer le serveur de langage ») donne la complétion, les erreurs, la navigation, les références, le renommage, les infobulles, la structure et le formatage (ktfmt). Sans serveur, l'IDE lit le fichier lui-même : crochets, commentaires et chaînes non fermés, structure, occurrences, déclaration dans le fichier et complétion des mots-clés et des noms. Une icône dans la marge de `fun main` le lance par `gradle run` (plugin `application`) ou par `kotlinc` puis `java`, et les tests `@Test` passent par Gradle comme ceux de Java.
