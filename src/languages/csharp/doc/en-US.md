---
name: C#
icon: ../../../assets/icons/extensions/cs+csx.svg
summary: Structure, completion, navigation, rename and formatting of C# with csharp-ls; projects
  run with dotnet run, tests with dotnet test.
tags: [cs, csx, csproj, sln, dotnet, csharp-ls, omnisharp, xunit, nunit, mstest, lsp]
---

# C#

`.cs` and `.csx` files are read by the IDE as soon as they open, then the language server of C# answers for everything else.

## Without a server

- Brackets, comments and strings left open.
- File structure (**Ctrl+F12**): namespaces, classes, structs, records, interfaces, enums, methods, properties and fields.
- Occurrences, and the declaration in the file.
- Completion of keywords and of the names of the file.

## With the language server

Member completion, tooltips, compiler errors, navigation in the solution, rename, quick actions and [Reformat Code](./formatting).

`csharp-ls` on the PATH or in `~/.dotnet/tools` is used first, then OmniSharp on the PATH. Install it from Search Everywhere (**C#: Install the Language Server**), which runs `dotnet tool install --global csharp-ls`. It reads the solution of the project (`.sln`).

## Running and testing

**C#: Run the Project** runs the project of the active file with `dotnet run`, as a run configuration; the context menu of a `.csproj` file has **Run with dotnet run**, and the gutter of `static void Main` (or of the first statement of a program without `Main`) has an icon.

The tests of xUnit (`[Fact]`, `[Theory]`), NUnit (`[Test]`, `[TestCase]`) and MSTest (`[TestMethod]`) have an icon in the gutter and run with `dotnet test`; the **Tests** window (**Alt+4**) shows their results, read from the report of `dotnet test` (`.trx`).
