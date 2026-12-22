---
default: minor
---

# Docker, en plugin intégré

Une fenêtre **Docker** (et un groupe **Docker** dans la fenêtre Services, Alt+8) liste les conteneurs, en cours et arrêtés, les images, les volumes et les réseaux du démon, avec la commande `docker` installée. Un conteneur se démarre, s'arrête, redémarre, se supprime après confirmation, s'inspecte, se suit dans ses logs ou s'ouvre dans un shell du terminal ; une image se lance (nom, ports, variables), se récupère par son nom ou se supprime. Les fichiers Compose du projet se démarrent et s'arrêtent, chaque service se lance depuis la gouttière de `compose.yaml`, et les Dockerfile sont colorés et construisent leur image depuis la gouttière ou le menu de l'arborescence. Sans `docker` ou sans son démon, la fenêtre l'explique, avec un lien pour l'installer.
