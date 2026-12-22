---
default: patch
---

# Docker : « Inspecter » dans un onglet, une console par conteneur

« Inspecter » un conteneur, une image, un volume ou un réseau ouvre son JSON dans un onglet de l'éditeur en lecture seule, coloré, au lieu d'un panneau à droite de la fenêtre Docker ; le même élément inspecté à nouveau reprend son onglet. Les logs, Compose up et la construction d'une image s'exécutent dans une console par conteneur, service ou image, que la commande suivante sur le même élément reprend, sans ajouter de configuration d'exécution temporaire. Dans Kubernetes, Describe et YAML s'ouvrent aussi dans un onglet en lecture seule.
