---
default: minor
---

# Assistant IA : discussion, actions IA et messages de commit

La fenêtre « Assistant IA » (à droite, sans raccourci par défaut, comme dans IntelliJ ; on lui en donne un dans Paramètres > Raccourcis) discute avec un modèle des fournisseurs configurés dans Paramètres > Outils > Assistant IA. Le fournisseur et le modèle se choisissent par conversation dans l'en-tête ; par défaut, ceux réglés pour la discussion. La réponse arrive au fil de l'eau et s'affiche en Markdown ; « Arrêter » l'interrompt, « Régénérer » (ou « Réessayer » après une erreur) la redemande, et le dernier message peut être modifié puis renvoyé. Les jetons de la dernière réponse sont indiqués discrètement.

Chaque bloc de code de la réponse a ses boutons : Copier, Insérer au curseur, Remplacer la sélection, Afficher le diff et appliquer (un onglet de diff contre le fichier courant, puis « Appliquer » s'il n'a pas changé entre-temps) et Nouveau fichier.

Le contexte joint s'affiche en pastilles au-dessus du champ : le fichier courant (à activer ou non), la sélection (jointe d'office quand il y en a une), les fichiers ajoutés avec `@` (recherche floue, comme Aller au fichier) et les problèmes du fichier. Les instructions envoyées au modèle disent qu'il travaille dans l'IDE Atelier, donnent le nom du projet et le contenu joint avec ses chemins et langages, dans un ordre fixe pour profiter de la mise en cache des invites.

Les conversations (nouvelle, renommer, supprimer) sont gardées par projet dans le dossier de données de l'IDE et retrouvées au démarrage ; leur titre vient du premier message. Sans assistant configuré, la fenêtre propose d'ouvrir ses paramètres. Rien n'est envoyé à un fournisseur sans une action de l'utilisateur.

Le menu de l'éditeur a un sous-menu « Actions IA », aussi dans Rechercher une action et dans les raccourcis : Expliquer le code, Trouver les problèmes, Refactoriser / améliorer, Écrire la documentation, Générer des tests, Corriger avec l'IA et Traduire dans un autre langage (qui demande lequel). Elles portent sur la sélection, sinon sur la fonction au curseur, et ouvrent la discussion avec le fournisseur et le modèle réglés pour les actions. Sur un problème, Alt+Entrée propose aussi « Corriger avec l'IA », qui envoie le diagnostic et le code autour.

La fenêtre Commit a un bouton « Générer le message de commit avec l'IA » à côté du message : il envoie le diff des fichiers sélectionnés (coupé s'il est très gros, ce qui est signalé au modèle) et les sujets des dix derniers commits comme exemples de style, et le message s'écrit au fil de l'eau dans le champ. Les Conventional Commits ne sont suivis que si l'historique récent les suit.
