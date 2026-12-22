---
default: minor
---

# Historique local d'un dossier et du projet, étiquettes

L'historique local ne se limite plus à un fichier : **Afficher l'historique** dans le menu d'un dossier de l'arbre du projet, ou **Fichier › Historique local › Historique local du projet**, liste les versions gardées de tous les fichiers du dossier ou du projet, les plus récentes en premier, avec pour chacune l'heure, le chemin et sa nature (créé, modifié, supprimé). Un champ filtre la liste par chemin ou par étiquette. Choisir une version montre ce qu'elle a changé par rapport à la précédente, ou par rapport au fichier actuel ; on peut l'ouvrir en diff, la rétablir, ou **restaurer un fichier supprimé**. L'action **Poser une étiquette…** (raccourci à choisir dans le keymap) marque l'état du projet à un instant ; les étiquettes s'affichent dans les listes d'historique, et une étiquette « Avant la mise à jour du projet » est posée avant chaque mise à jour Git. Seuls les fichiers enregistrés à partir de cette version apparaissent dans l'historique d'un dossier : les versions plus anciennes restent visibles dans l'historique de leur fichier.
