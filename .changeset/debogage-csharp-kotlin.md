---
default: minor
---

# Déboguer C# et Kotlin

Un programme C# se débogue depuis la marge, avec Maj+F9 ou depuis une configuration `dotnet run` : son projet est compilé en Debug avec `dotnet build`, puis son assemblage est lancé sous netcoredbg, l'adaptateur de Samsung, pris dans le PATH ou téléchargé et vérifié la première fois. Les tests .NET ne se déboguent pas encore.

Le `main` d'un fichier Kotlin se débogue avec java-debug, l'adaptateur de Java : le programme est compilé par Gradle (qui donne son class path), par Maven ou par `kotlinc`, puis sa classe (`MainKt`) est lancée sous le débogueur.
