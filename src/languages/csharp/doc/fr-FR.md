---
name: C#
summary: Structure, complétion, navigation, renommage et formatage du C# avec csharp-ls ; projets
  lancés par dotnet run, tests par dotnet test.
---

# C#

Les fichiers `.cs` et `.csx` sont lus par l'IDE dès leur ouverture, puis le serveur de langage de C# répond pour tout le reste.

## Sans serveur

- Crochets, commentaires et chaînes non fermés.
- Structure du fichier (**Ctrl+F12**) : espaces de noms, classes, structs, records, interfaces, enums, méthodes, propriétés et champs.
- Occurrences, et la déclaration dans le fichier.
- Complétion des mots-clés et des noms du fichier.

## Avec le serveur de langage

Complétion des membres, infobulles, erreurs du compilateur, navigation dans la solution, renommage, actions rapides et [Reformater le code](./formatting).

`csharp-ls` sur le PATH ou dans `~/.dotnet/tools` passe en premier, puis OmniSharp sur le PATH. Installez-le depuis Rechercher partout (**C# : installer le serveur de langage**), qui lance `dotnet tool install --global csharp-ls`. Il lit la solution du projet (`.sln`).

## Exécuter et tester

**C# : exécuter le projet** lance le projet du fichier actif avec `dotnet run`, comme une configuration d'exécution ; le menu contextuel d'un fichier `.csproj` a **Exécuter avec dotnet run**, et la marge de `static void Main` (ou de la première instruction d'un programme sans `Main`) a une icône.

Les tests de xUnit (`[Fact]`, `[Theory]`), NUnit (`[Test]`, `[TestCase]`) et MSTest (`[TestMethod]`) ont une icône dans la marge et se lancent avec `dotnet test` ; la fenêtre **Tests** (**Alt+4**) montre leurs résultats, lus dans le rapport de `dotnet test` (`.trx`).
