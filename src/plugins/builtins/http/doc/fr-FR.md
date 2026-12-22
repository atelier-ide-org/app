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

Les scripts de réponse (`> {% … %}`) ne sont pas exécutés.
