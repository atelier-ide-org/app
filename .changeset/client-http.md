---
default: minor
---

# Client HTTP pour les fichiers .http et .rest

Le plugin intégré Client HTTP lance les requêtes des fichiers `.http` et `.rest`, dans la syntaxe du client HTTP d'IntelliJ : requêtes séparées par `###`, `# @name`, en-têtes, corps (ou `< ./fichier`), variables `{{nom}}` et `@nom = valeur`, variables dynamiques (`{{$uuid}}`, `{{$timestamp}}`…). Une icône verte sur la ligne de chaque requête la lance, **Ctrl+Entrée** lance celle sous le curseur, et « Lancer toutes les requêtes du fichier » les enchaîne. Les environnements viennent de `http-client.env.json` et `http-client.private.env.json` et se choisissent dans la barre de titre. La fenêtre Client HTTP montre le statut, la durée, la taille, les en-têtes et le corps (JSON indenté) des 50 dernières réponses, qu'on peut ouvrir dans l'éditeur. Les fichiers `.http` sont colorés.
