---
default: minor
---

# Profiler Go, C#, C et C++ et la JVM

Profiler comprend maintenant d'autres langages :

- **Go** : une configuration `go test` écrit son profil CPU (`-cpuprofile`), que `go tool pprof -raw` écrit en texte et que le profileur lit en flame graph, avec le fichier et la ligne de chaque fonction, les fonctions inlinées comprises ; une configuration `go run` construit le programme puis l'exécute sous samply.
- **C# (.NET)** : une configuration `dotnet run` construit le projet puis exécute sa bibliothèque sous `dotnet-trace collect --format speedscope` (sans dotnet-trace, le message dit `dotnet tool install -g dotnet-trace`).
- **C et C++** : le programme du dossier de construction est exécuté sous samply, aussi quand la configuration le construit d'abord (`cmake --build build && ./build/app`) et, sous Windows, sans son `.exe`.
- **JVM (Java, Kotlin)** : une commande `java` est enregistrée par Java Flight Recorder et ses échantillons lus depuis `jfr print --json` ; `gradle run` est refusé avec ce qu'il faut faire.

D'une ligne de plusieurs commandes, la dernière est profilée après les autres, et un texte que PowerShell a écrit en UTF-16 est lu.
