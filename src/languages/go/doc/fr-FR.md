---
name: Go
summary: Erreurs, complétion, navigation, renommage, actions rapides et indications en ligne avec
  gopls ; formatage avec gofmt ; go test dans la fenêtre Tests.
---

# Go

Les fichiers `.go` ont une analyse locale avec tree-sitter dès l'ouverture d'un fichier, puis `gopls` quand il est installé.

## Sans serveur

- Erreurs de syntaxe.
- Structure du fichier (**Ctrl+F12**) : fonctions, types avec leurs champs et leurs méthodes, interfaces, constantes, variables.
- Occurrences du nom sous le curseur, et **Ctrl+clic** vers la déclaration dans le fichier.
- Complétion des noms du fichier, des noms prédéclarés, des mots clés et de modèles (`func`, `main`, `test`, `iferr`, `forr`, `st`…).
- [Reformater le code](./formatting) avec gofmt.

## Avec gopls

- Complétion des membres après `.`, des paquets pas encore importés, infobulles avec types et documentation.
- Erreurs du compilateur, analyses de `go vet` et de staticcheck.
- Navigation dans tout le module et ses dépendances, renommage (**Maj+F6**), actions rapides (**Alt+Entrée**), indications en ligne.

Atelier utilise le `gopls` du PATH, sinon celui que `go install` a mis dans `$GOBIN`, `$GOPATH/bin` ou `~/go/bin`. **Go : installer le serveur de langage** dans Rechercher partout lance `go install golang.org/x/tools/gopls@latest`.

## Exécution et tests

La gouttière montre une icône d'exécution sur `func main` d'un paquet `main` et sur chaque fonction `Test…`, `Benchmark…`, `Example…` et `Fuzz…` d'un fichier `_test.go`. Les tests passent par `go test -json` et remplissent la fenêtre Tests. Rechercher partout propose **Go : exécuter**, **tester**, **compiler**, **vérifier**, **go mod tidy** et **générer**, lancés depuis le module du fichier actif (son `go.mod`). Le débogage passe par Delve (`dlv dap`) quand il est installé.
