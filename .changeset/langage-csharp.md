---
default: minor
---

# Langage C#

Les fichiers `.cs` et `.csx` ont la complétion, les erreurs, la navigation, les références, le renommage, les infobulles, la structure et le formatage de `csharp-ls` (sur le PATH ou dans `~/.dotnet/tools`, installé par « C# : installer le serveur de langage » avec `dotnet tool install --global csharp-ls`), ou d'OmniSharp. Sans serveur, l'IDE lit le fichier lui-même : crochets non fermés, structure (espaces de noms, types, méthodes, propriétés), occurrences et complétion des noms. « C# : exécuter le projet » et le menu d'un `.csproj` lancent `dotnet run` comme une configuration d'exécution, et une icône dans la marge de `Main` aussi. Les tests xUnit, NUnit et MSTest ont leur icône dans la marge, se lancent avec `dotnet test` et leurs résultats, lus dans le rapport `.trx`, s'affichent dans la fenêtre Tests.
