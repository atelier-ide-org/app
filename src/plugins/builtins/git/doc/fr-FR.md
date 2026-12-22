---
name: Git
summary: Commit, branches, historique, diff, push/pull, stash, conflits et annotations, avec le git
  installé.
---

# Git

Le plugin intégré Git utilise la commande `git` installée (2.26 ou plus récente).

## Fenêtre Commit

**Alt+0**, sur le rail de gauche : modifications, conflits et fichiers non versionnés, avec des cases à cocher. Seuls les fichiers cochés sont commités, sans passer par l'index.

- Options **Modifier le dernier commit** (amend) et **Sign-off**, **Commit** et **Commit et pousser…**.
- Menu contextuel : diff, ouvrir, historique, annuler les modifications, ajouter à Git ou au `.gitignore`, copier le chemin.
- Onglet **Stash** : mettre de côté, appliquer, restaurer, supprimer, et voir les fichiers d'un stash.
- **Listes de modifications** : les modifications sont rangées dans des listes nommées ; une nouvelle modification va dans la liste active, et seuls ses fichiers sont cochés au départ. Un fichier change de liste par glisser-déposer ou avec **Déplacer vers une autre liste de modifications…** (**F6**) ; le menu d'une liste la crée, la renomme, la supprime ou la rend active. Les listes sont gardées dans `.atelier/changelists.json`.
- **Remiser les modifications…** les met de côté dans un patch de `.atelier/shelf` et les retire de la copie de travail ; l'onglet **Remise** les liste, **Reprendre de la remise** les applique à nouveau par une fusion à trois voies qui signale les conflits.
- **Commit partiel** : les modifications du fichier sélectionné ont leurs cases sous la liste, et chaque modification du diff du fichier aussi ; les deux restent synchronisées.

## Fenêtre Git

**Alt+9**, sur le rail du bas : le log avec le graphe des branches, les badges des branches et des tags, des filtres par texte, hash, auteur ou branche, et l'historique d'un fichier. Le détail d'un commit affiche son message et ses fichiers.

Actions : checkout, nouvelle branche, tag, cherry-pick, revert, reset (soft, mixed, hard, keep) et annulation du dernier commit. L'onglet **Console** liste les commandes git lancées par l'IDE et leur sortie.

- **Rebase interactif à partir d'ici…** (menu d'un commit) liste les commits de celui-ci à HEAD, du plus ancien au plus récent : chacun est gardé (pick), reformulé (reword, son nouveau message écrit dans la fenêtre), fusionné (squash, avec un message à lui ou les messages l'un après l'autre ; fixup) ou supprimé (drop), et se déplace par sa poignée ou avec **Alt+Haut** / **Alt+Bas**. Le rebase se fait sans éditeur, les modifications locales mises de côté puis remises ; un conflit l'arrête, et la fenêtre Commit propose alors **Continuer**, **Passer** et **Abandonner**, avec son avancement.
- **Cherry-pick des modifications choisies…** (menu d'un fichier d'un commit) liste les modifications de ce fichier dans le commit, chacune avec sa case, et applique celles cochées à la copie de travail.

## Widget de branche

Dans la barre de titre : la branche courante, les commits en avance et en retard, l'opération en cours. Il donne accès :

- aux branches locales et distantes, au checkout intelligent (stash, checkout puis restauration), à la création, au renommage et à la suppression de branches, au merge et au rebase ;
- à la mise à jour (pull merge ou rebase, avec autostash), au push (commits sortants, force-with-lease, tags), au fetch ;
- au checkout d'un tag ou d'une révision, et aux remotes.

## Diff et conflits

- **Diff** côte à côte ou unifié, avec navigation entre les différences (**F7** / **Maj+F7**) et masquage des lignes identiques.
- **Conflits** : accepter la version locale ou entrante, marquer comme résolu, ou résoudre bloc par bloc dans la fenêtre de résolution. Un merge, un rebase ou un cherry-pick en cours peut être abandonné ou poursuivi.

## Dans l'éditeur et l'arborescence

Des marqueurs pour les lignes ajoutées, modifiées ou supprimées depuis HEAD, une barre continue sur les lignes voisines ; la souris sur le marqueur d'une modification ou d'une suppression montre ce qu'étaient les lignes. Les annotations **Git Blame** viennent d'un clic droit sur les numéros de ligne. L'arborescence du projet est colorée selon le statut Git, et les sous-modules (`.gitmodules`) ont une icône et une couleur à eux, avec leur adresse sous la souris.

## Et aussi

- Créer un dépôt ou en cloner un, depuis le widget ou Rechercher partout.
- Les opérations tournent en arrière-plan, et le statut se rafraîchit toutes les 5 secondes ou quand on revient dans la fenêtre.
- Les fichiers ouverts sont enregistrés avant un commit, un checkout ou une mise à jour, puis rechargés s'ils ont changé sur le disque.
- Le plugin est automatique (`"git": "auto"` dans `.atelier/config.json`) : activé tant que le projet a un `.git` (un dossier, ou le fichier d'un worktree ou d'un sous-module), il s'active donc de lui-même après un `git init`, et désactivé sans. L'activer ou le désactiver dans la fenêtre Plugins en décide pour le projet.

| Raccourci | Action |
| --- | --- |
| Ctrl+K | Commit |
| Ctrl+Maj+K | Pousser |
| Ctrl+T | Mettre à jour le projet (pull) |
| Alt+0 / Alt+9 | Fenêtres Commit / Git |
| F7 / Maj+F7 | Différence suivante / précédente |

## GitHub

**GitHub** est un sous-plugin de Git : il ne fonctionne que quand Git est activé, et se désactive à part dans la fenêtre **Plugins**. Il apparaît dans les projets dont le dépôt a un remote GitHub, ou un dossier `.github`.

- La fenêtre **Pull requests**, sur le rail de droite, liste les pull requests du dépôt : toutes, les miennes ou celles qui attendent ma revue, ouvertes, fusionnées ou fermées, avec leur auteur, leurs branches, leurs vérifications et leur revue ; une recherche les filtre.
- Une pull request s'ouvre avec sa description (Markdown), ses fichiers (chacun ouvre son diff dans un onglet, ou montre ses lignes pour les commenter), ses revues, les commentaires de ses revues par conversation et sa conversation. Une conversation ouvre son fichier à sa ligne ; celle dont le code a changé depuis est marquée *obsolète*.
- De là : **Checkout** de sa branche, un commentaire, une revue (**Approuver**, **Demander des changements** ou **Commenter**) avec les commentaires écrits sur des lignes, **Fusionner…** (commit de fusion, squash ou rebase, après confirmation, la branche supprimée si demandé) ou **Fermer**. **Créer une pull request…** pousse la branche courante et en ouvre une vers la base choisie, en brouillon si demandé.
- Elle passe par la CLI GitHub : installez [`gh`](https://cli.github.com) et connectez-vous avec `gh auth login`.
- Sur **GitLab** (un remote sur gitlab.com ou sur un serveur dont le nom contient `gitlab`), la même fenêtre liste, ouvre, récupère (checkout), commente, approuve, fusionne et ferme les merge requests, et les crée, avec la CLI GitLab : installez [`glab`](https://gitlab.com/gitlab-org/cli) et connectez-vous avec `glab auth login`. Sans elle, la fenêtre le dit.
- Il apporte les [schémas](../languages/json#schemas) des workflows de GitHub Actions (`.github/workflows/*.yml`) et de `.github/dependabot.yml` : leurs valeurs sont vérifiées, leurs clés complétées et décrites sous la souris.
- Rechercher partout : **GitHub : afficher la pull request** (celle de la branche courante), **GitHub : pull requests**, **Créer une pull request…**.
