---
default: minor
---

# Client HTTP : scripts et cURL

Les scripts de réponse (`> {% … %}` ou `> ./script.js`) et les scripts avant la requête (`< {% … %}`) des fichiers `.http` s'exécutent avec Node.js, s'il est installé : `response` (statut, en-têtes, corps lu comme JSON, type de contenu), `client.test`, `client.assert`, `client.log`, `client.global.set/get`, et `request.variables.set`. Les valeurs de `client.global.set` deviennent des variables des requêtes suivantes pour la session. Les tests, logs et erreurs s'affichent dans un onglet Tests de la réponse. « Importer depuis cURL » insère au curseur la requête d'une commande `curl` collée (bash, PowerShell ou cmd) et « Copier en cURL » copie la requête sous le curseur en commande `curl`.
