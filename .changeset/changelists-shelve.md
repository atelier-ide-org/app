---
default: minor
---

# Listes de modifications et remise (shelve)

La fenêtre Commit range les modifications dans des listes nommées, comme IntelliJ : une liste « Modifications » par défaut, et d'autres créées, renommées, supprimées ou rendues actives depuis le menu contextuel d'une liste. Une nouvelle modification va dans la liste active. Un fichier passe d'une liste à l'autre par glisser-déposer ou avec « Déplacer vers une autre liste de modifications… » (**F6**). Seuls les fichiers de la liste active sont cochés pour le commit au départ ; rendre une autre liste active coche ses fichiers à la place. Les listes sont gardées dans le projet (`.atelier/changelists.json`, hors du contrôle de version).

« Remiser les modifications… » (menu d'un fichier ou d'une liste, barre d'outils de la fenêtre Commit) met les modifications de côté dans un patch du projet (`.atelier/shelf`, hors du contrôle de version) et les retire de la copie de travail. Le nouvel onglet **Remise** les liste avec leur date ; « Reprendre de la remise » les applique à nouveau avec `git apply --3way`, qui signale les conflits, et les remet dans leur liste ; « Supprimer » les efface. Le Stash ne change pas.
