---
default: minor
---

# Corrections automatiques avant un commit

Les options du commit (roue dentée de la fenêtre Commit) proposent, comme IntelliJ, « Reformater le code », « Optimiser les imports » et « Nettoyer le code » : avant le commit, ces vérifications sont appliquées aux fichiers commités en entier (un fichier commité en partie reste tel quel, ce que dit l'infobulle), sur leur texte enregistré, puis le commit continue. Le nettoyage applique les corrections que les serveurs de langage marquent comme sûres : la correction de tout le fichier (`source.fixAll`) et le correctif préféré de chaque problème. La liste des problèmes trouvés avant un commit a un bouton « Corriger » pour chaque problème qui a une correction sûre, et « Tout corriger » ; on peut toujours « Commiter quand même ».
