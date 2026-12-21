---
default: minor
---

# Le débogueur : points d'arrêt conditionnels, espions, exceptions et attache à un processus

Un point d'arrêt peut ne s'arrêter que si une condition est vraie, qu'après un nombre de passages, ou écrire un message au lieu de s'arrêter : un clic droit sur son point puis **Modifier le point d'arrêt…**, ou **Ctrl+Maj+F8**, ouvre la fenêtre **Points d'arrêt**, qui les liste tous. Un point conditionnel porte un point d'interrogation, un point qui écrit un message est un losange. Ces réglages sont gardés avec les points d'arrêt. La même fenêtre choisit les exceptions sur lesquelles chaque débogueur s'arrête (non interceptées, levées, paniques…).

La fenêtre **Débogage** a des espions : des expressions évaluées à chaque arrêt dans le cadre choisi, gardées d'une session à l'autre (**+** pour en ajouter, double-clic pour en modifier, ou **Ajouter aux espions** sur une variable). Un double-clic sur une variable change sa valeur, quand le débogueur le permet.

**Attacher à un processus…** (**Ctrl+Alt+F5**) débogue un programme qui tourne déjà : un programme natif avec codelldb, Python avec debugpy, Node.js par son inspecteur. Enfin, le code de sortie d'un programme Node.js est maintenant affiché.
