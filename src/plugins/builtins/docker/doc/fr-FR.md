---
name: Docker
summary: "Les conteneurs, images, volumes et réseaux de Docker, et les fichiers Compose du projet :
  démarrage, arrêt, logs, shell, inspection, lancement, récupération, construction, avec la
  commande docker."
---

# Docker

Le plugin intégré **Docker** pilote la commande `docker` installée, comme le service Docker d’IntelliJ. Sa fenêtre liste les **conteneurs** (en cours et arrêtés), les **images**, les **volumes** et les **réseaux** du démon, et les fichiers **Compose** du projet ; les conteneurs apparaissent aussi dans la fenêtre **Services** (Alt+8), sous **Docker**.

- Un conteneur se démarre, s’arrête, redémarre, se supprime (après confirmation), s’inspecte (son JSON s’ouvre dans un onglet de l’éditeur en lecture seule), se suit dans ses logs dans une console à lui (la même à chaque fois pour le même conteneur) ou s’ouvre dans un shell (`docker exec -it … sh`) dans le terminal.
- Une image se lance (nom, ports et variables), s’inspecte, se supprime ou se récupère par son nom.
- Un fichier Compose (`compose.yaml`, `docker-compose.yml`) se démarre ou s’arrête, et chaque service se lance depuis la gouttière du fichier.
- Un Dockerfile est coloré et construit son image depuis sa gouttière ou le menu de l’arborescence du projet.

Sans `docker`, ou quand son démon est arrêté, la fenêtre le dit, avec un lien pour l’installer.
