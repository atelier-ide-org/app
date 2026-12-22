---
default: minor
---

# Les motifs de la fenêtre TODO, et un filtre

Settings > Editor > TODO liste les motifs des commentaires TODO, comme IntelliJ : des expressions régulières, chacune sensible ou non à la casse, `\btodo\b.*` et `\bfixme\b.*` par défaut. Un motif invalide est signalé sous son champ et ignoré. La fenêtre TODO les utilise et relit le projet quand ils changent. Elle a un champ de filtre, qui garde les TODO dont le texte ou le chemin du fichier contient ce qui est tapé. Sa commande `window.todo.list` n'a pas de raccourci par défaut (Alt+6 est celui de Problems) et s'en voit donner un dans Settings > Keymap.
