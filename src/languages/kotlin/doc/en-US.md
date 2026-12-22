---
name: Kotlin
icon: ../../../assets/icons/extensions/kt+kts.svg
summary: Coloring, structure, completion, navigation, rename and formatting of Kotlin with its
  language server; main and tests run through Gradle or kotlinc.
tags: [kt, kts, kotlin-lsp, kotlin-language-server, ktfmt, gradle, lsp]
---

# Kotlin

`.kt` and `.kts` files are colored by the IDE, which reads them itself as soon as they open, then asks the language server of Kotlin for everything else.

## Without a server

- Brackets, comments and strings left open.
- File structure (**Ctrl+F12**): classes, interfaces, objects, functions and properties.
- Occurrences, and the declaration in the file.
- Completion of keywords and of the names of the file.

## With the language server

Member completion, tooltips, compiler errors, navigation in the project and its Gradle dependencies, rename, quick actions and [Reformat Code](./formatting) (ktfmt).

JetBrains' `kotlin-lsp` on the PATH is used first, then fwcd's `kotlin-language-server`. Without either, install it from Search Everywhere (**Kotlin: Install the Language Server**): the IDE downloads fwcd's release in `~/.atelier/lsp/kotlin-language-server` and checks it. It runs with Java 11 or later (`JAVA_HOME`, otherwise the PATH).

## Running

An icon in the gutter of `fun main` runs it: `gradle run` in a Gradle module with the `application` plugin, otherwise compiled by `kotlinc` and run by `java`. The tests (`@Test`) run through Gradle, as the ones of Java.
