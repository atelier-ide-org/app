---
default: minor
---

# Langage Go

Les fichiers `.go` ont une analyse locale avec tree-sitter (erreurs de syntaxe, structure avec les champs et les méthodes sous leur type, occurrences, Ctrl+clic vers la déclaration, complétion des noms, des mots clés et de modèles comme `iferr`), puis gopls quand il est installé : complétion des membres et des paquets non importés, erreurs du compilateur, `go vet` et staticcheck, navigation, renommage, actions rapides, indications en ligne et formatage. gopls est cherché dans le PATH puis dans `$GOBIN`, `$GOPATH/bin` et `~/go/bin` ; « Go : installer le serveur de langage » lance `go install golang.org/x/tools/gopls@latest`. Sans gopls, gofmt formate. La gouttière lance `func main` et chaque fonction `Test…`, `Benchmark…`, `Example…` et `Fuzz…` ; les tests passent par `go test -json` et remplissent la fenêtre Tests. Rechercher partout propose `go run`, `go test`, `go build`, `go vet`, `go mod tidy` et `go generate` dans le module du fichier actif, et le débogueur prend en charge `go run` et `go test` avec Delve (`dlv dap`), installé au premier débogage si besoin.
