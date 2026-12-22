---
default: minor
---

# Rebase interactif et cherry-pick de modifications choisies

Dans le log Git, **Rebase interactif à partir d'ici…** (menu d'un commit) ouvre la liste des commits de celui-ci jusqu'à HEAD, du plus ancien au plus récent, comme IntelliJ : chacun est gardé (pick), reformulé (reword, avec son nouveau message écrit dans la fenêtre), fusionné au précédent (squash, avec un message à lui ou les messages à la suite ; fixup) ou supprimé (drop), et se déplace en le glissant par sa poignée ou avec **Alt+Haut** / **Alt+Bas**. Le rebase se fait sans éditeur (la liste passe par `GIT_SEQUENCE_EDITOR`, les nouveaux messages par des fichiers du dépôt), les modifications locales mises de côté puis remises. S'il s'arrête sur un conflit, la fenêtre Commit montre son avancement et propose **Continuer**, **Passer** et **Abandonner** ; les conflits se résolvent dans la fenêtre de résolution habituelle.

Dans les fichiers d'un commit, **Cherry-pick des modifications choisies…** liste les modifications du fichier, chacune avec sa case, et applique à la copie de travail celles qui sont cochées.
