---
default: minor
---

# Déplacer (F6) en Java, et une valeur à repérer pour un nouveau paramètre

F6 ouvre Déplacer, comme dans IntelliJ : en Java, jdtls déplace une classe vers un autre paquetage, un membre statique vers une autre classe, ou une méthode d'instance vers le type d'un de ses champs ou paramètres. La destination se choisit dans une liste filtrable (la classe d'un membre statique se cherche ou se tape en nom qualifié), avec l'option de mettre à jour les références. Déplacer est aussi dans Refactoriser (Ctrl+Alt+Maj+T), et son raccourci se change dans Paramètres > Raccourcis clavier.

Modifier la signature (Ctrl+F6) : un nouveau paramètre sans valeur aux appels y reçoit son nom, que l'éditeur sélectionne à chaque appel du fichier courant (un curseur par appel) pour taper la valeur une seule fois ; en Java, jdtls reçoit ce nom comme valeur par défaut.
