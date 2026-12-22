---
default: minor
---

# Déboguer les tests C# et Kotlin, et les points d'arrêt Kotlin

Déboguer un fichier de tests C# (xUnit, NUnit, MSTest) débogue le test du curseur, sinon les classes du fichier : `dotnet test` est lancé avec un hôte de tests qui attend le débogueur, netcoredbg s'y attache, et l'hôte continue tout seul. Une configuration `dotnet test …` se débogue aussi. La sortie de `dotnet test`, avec le résultat de chaque test, s'affiche dans la console du débogage ; arrêter la session arrête `dotnet test` et ses processus, et la fin de `dotnet test` termine la session.

Déboguer un fichier de tests Kotlin construit par Gradle ou Maven débogue le test du curseur, sinon ceux du fichier : les tests sont lancés par le build en attente du débogueur (`test --debug-jvm`, `-Dmaven.surefire.debug`) et java-debug s'y attache.

Les points d'arrêt dans les fichiers Kotlin sont maintenant placés : java-debug lit un fichier comme du Java pour trouver la classe d'une ligne, alors l'IDE lui donne, pour chaque fichier Kotlin, des fichiers Java où chaque ligne d'un point d'arrêt est dans une classe du nom que le compilateur Kotlin donne à son code (`AppKt` pour les fonctions du fichier, `Shop`, `Shop$Cart`, `Shop$Companion`, les lambdas et les classes locales suivant ce nom). Les cadres de la pile d'un programme Kotlin ouvrent leur fichier Kotlin.
