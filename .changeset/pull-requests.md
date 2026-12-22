---
default: minor
---

# Pull requests GitHub et merge requests GitLab

La fenêtre **Pull requests** (sous-plugin GitHub de Git) liste les pull requests du dépôt — toutes, les miennes ou celles qui attendent ma revue ; ouvertes, fusionnées, fermées ou toutes — avec leur auteur, leurs branches, l'état de leurs vérifications et de leur revue, et une recherche. Une pull request s'ouvre avec sa description rendue en Markdown, ses fichiers (le diff de chacun s'ouvre dans un onglet, ou ses lignes s'affichent pour les commenter), ses revues, les conversations de ses revues et sa conversation.

De là, on fait le checkout de sa branche, on la commente, on envoie une revue (approuver, demander des changements, commenter) avec des commentaires sur des lignes du diff, on la fusionne (commit de fusion, squash ou rebase, après confirmation, en supprimant la branche si demandé) ou on la ferme. **Créer une pull request…** pousse la branche courante et ouvre une pull request vers la base choisie, en brouillon si demandé.

Tout passe par la CLI `gh`. Quand le remote est sur GitLab, la même fenêtre fait de même pour les merge requests avec la CLI `glab`, et dit comment l'installer quand elle manque.
