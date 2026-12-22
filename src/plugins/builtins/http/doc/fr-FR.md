---
name: Client HTTP
summary: "Lance les requêtes des fichiers .http et .rest, comme IntelliJ : environnements, variables,
  et les réponses avec leur historique."
---

# Client HTTP

Le plugin intégré **Client HTTP** lance les requêtes écrites dans les fichiers `.http` et `.rest`, dans la syntaxe du client HTTP d'IntelliJ.

```http
@base = https://{{host}}/api

### La liste des utilisateurs
GET {{base}}/users?page=1
Accept: application/json

### En créer un
# @name create
POST {{base}}/users HTTP/1.1
Content-Type: application/json

{"name": "{{user}}", "id": "{{$uuid}}"}

### Le corps lu dans un fichier
POST {{base}}/import
Content-Type: application/json

< ./users.json
```

## Lancer

- L'icône verte sur la ligne d'une requête la lance ; **Ctrl+Entrée** lance la requête sous le curseur (Paramètres > Raccourcis, *Lancer la requête HTTP*).
- **Lancer toutes les requêtes du fichier** est dans le menu de la gouttière, la fenêtre Client HTTP et Rechercher partout.
- Les requêtes tournent en arrière-plan : l'IDE n'attend jamais le réseau.

## Variables et environnements

- `{{nom}}` prend la valeur de `@nom = valeur` dans le fichier, sinon celle de l'environnement choisi.
- `http-client.env.json` contient les environnements, `http-client.private.env.json` les secrets (à garder hors de Git), à côté du fichier ou dans un dossier au-dessus jusqu'au projet. Les valeurs de `$shared` vont à tous les environnements.
- L'environnement se choisit dans la barre de titre, quand un fichier `.http` est ouvert, ou dans la fenêtre Client HTTP.
- `{{$uuid}}`, `{{$timestamp}}`, `{{$isoTimestamp}}`, `{{$randomInt}}` et `{{$processEnv NOM}}` sont calculés à chaque lancement.
- Une variable inconnue arrête la requête, avec son nom.

## Réponses

La fenêtre **Client HTTP** (en bas) garde les 50 dernières réponses : statut, durée, taille, en-têtes et corps, le JSON indenté. **Ouvrir la réponse dans l'éditeur** l'écrit dans un fichier temporaire. Les erreurs réseau (hôte introuvable, connexion refusée, délai dépassé, TLS) s'affichent en message.

## Scripts

Les scripts sont en JavaScript, exécutés avec Node.js (celui du plugin Runtimes, sinon celui du PATH) ; sans Node.js la requête part quand même et l'onglet Tests le dit.

```http
### Connexion
< {%
  request.variables.set("user", "ann");
%}
POST {{base}}/login
Content-Type: application/json

{"user": "{{user}}"}

> {%
  client.test("connecté", () => client.assert(response.status === 200, "statut"));
  client.global.set("token", response.body.token);
%}

### Ensuite
GET {{base}}/me
Authorization: Bearer {{token}}
> ./verifier-me.js
```

- Un **script de réponse** (`> {% … %}` après la requête, ou `> ./fichier.js`) reçoit `response` (`status`, `body` lu comme JSON quand il en est, `headers.valueOf(nom)`, `contentType.mimeType`) et `client` : `client.test(nom, fn)`, `client.assert(condition, message)`, `client.log(…)` et `client.global.set/get/clear`.
- Un **script avant la requête** (`< {% … %}` avant la ligne de la requête) donne des variables à sa requête avec `request.variables.set(nom, valeur)`.
- Les valeurs de `client.global.set` sont des variables des requêtes suivantes (au-dessus de l'environnement, sous les `@variables` du fichier), le temps de la session de l'IDE.
- Les tests, les logs et les erreurs des scripts sont dans l'onglet **Tests** de la réponse, qui dit combien de tests sont passés.

## cURL

- **Importer depuis cURL** (Search Everywhere, menu de la gouttière) prend une commande `curl` collée, écrite pour bash, PowerShell ou cmd (comme un navigateur la copie), et insère sa requête au curseur : `-X`, `-H`, `-d`/`--data`/`--data-raw`/`--data-binary` (`@fichier` devient `< fichier`), `--json`, `-u`, `-G`, `-A`, `-b` et l'adresse. Les formulaires multipart (`-F`) ne sont pas importés.
- **Copier en cURL** copie la requête sous le curseur en commande `curl`, ses variables remplies quand elles sont connues.
