---
default: minor
---

# Exécuter avec la couverture en Go, en C#, en Kotlin et en C ou C++

Exécuter avec la couverture mesure maintenant les tests et les configurations d'exécution de Go, de .NET, de Kotlin et du C ou C++ :

- **Go** : les tests s'exécutent avec `-coverprofile` (le profil de couverture de Go est lu, ses chemins d'import rapportés aux fichiers du module de `go.mod`, une ligne partagée par un `if` et son bloc marquée comme une branche) ; une configuration `go run` est construite avec `go build -cover` puis son profil écrit par `go tool covdata textfmt` (Go 1.20 et plus récent).
- **C# (.NET)** : `dotnet test` collecte avec coverlet (`XPlat Code Coverage`), dans un dossier de résultats à lui, et le rapport Cobertura le plus récent est lu ; sans le collecteur dans le projet des tests, le message dit `dotnet add package coverlet.collector`. Une configuration `dotnet run` passe par dotnet-coverage.
- **Kotlin** : par JaCoCo et Gradle comme Java ; un fichier Kotlin qui omet les premiers dossiers de son paquet est retrouvé, et une configuration `gradle test` lance `jacocoTestReport` après les tests.
- **C et C++** (CMake) : le projet est reconstruit dans `build-coverage` avec la couverture de clang (`llvm-profdata` et `llvm-cov export`) ou de gcc (`gcovr`), puis `ctest` ou le programme du dossier de construction y est exécuté ; sans ces outils, le message dit quoi installer.

Les configurations créées par l'IDE (`Set-Location …; & 'go' 'run' '.'`) sont comprises, et un fichier Go ou C# ouvert s'exécute avec la couverture sans configuration (`go run .` dans son dossier, `dotnet run` de son projet).
