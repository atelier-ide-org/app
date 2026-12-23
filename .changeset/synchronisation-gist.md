---
default: minor
---

# Synchronisation des paramètres par un Gist GitHub privé

La page **Paramètres › Synchronisation des paramètres** propose trois choix : désactivée, un dossier synchronisé (comme avant) ou un **Gist GitHub privé**, à la manière du Settings Sync d'IntelliJ mais avec votre propre compte GitHub, par la CLI GitHub (`gh api`).

Le Gist, secret et décrit « Atelier IDE settings », contient `atelier-settings.json` (exactement le fichier de l'export : jamais une clé d'API, un jeton ni ce qui appartient à la machine) et `atelier-sync.json` (date d'écriture, identifiant aléatoire de la machine, version de l'IDE). La page dit sous quel compte `gh` est connecté, ou propose de lancer `gh auth login` dans un terminal ; elle crée le Gist, ou se connecte à un Gist existant (id ou URL collés, ou Gist « Atelier IDE settings » trouvé dans le compte) pour une deuxième machine, et offre **Synchroniser maintenant**, **Envoyer les paramètres de cette machine**, **Récupérer les paramètres du Gist** et **Déconnecter** (le Gist reste sur GitHub).

Au démarrage, le Gist est lu en arrière-plan et ses paramètres sont pris quand une autre machine les a écrits plus récemment ; quand les paramètres changent, ils sont envoyés dix secondes plus tard, les changements de ces secondes ensemble. Avant de prendre les paramètres du Gist, ceux de la machine sont gardés dans le dossier de données (`settings-backup-<date>.json`, les cinq derniers) et une notification « Paramètres mis à jour depuis le Gist » propose de les annuler. Sans `gh` ou sans connexion à GitHub, la raison est affichée et rien n'est fait.
