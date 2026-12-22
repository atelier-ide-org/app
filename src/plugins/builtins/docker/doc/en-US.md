---
name: Docker
category: data
summary: "The containers, images, volumes and networks of Docker, and the Compose files of the
  project: start, stop, logs, shell, inspect, run, pull, build, with the docker command."
tags: [docker, container, image, compose, dockerfile, volume]
---

# Docker

The built-in **Docker** plugin drives the installed `docker` command, as IntelliJ's Docker service does. Its window lists the **containers** (running and stopped), **images**, **volumes** and **networks** of the daemon, and the **Compose** files of the project; the containers also show in the **Services** window (Alt+8), under **Docker**.

- A container is started, stopped, restarted, removed (after a confirmation), inspected (its JSON opens in a read-only tab of the editor), followed in its logs in a console of its own (the same console each time for the same container), or opened in a shell (`docker exec -it … sh`) in the terminal.
- An image is run (name, ports and variables), inspected, removed, or pulled by its name.
- A Compose file (`compose.yaml`, `docker-compose.yml`) is brought up or down, and each service runs from the gutter of the file.
- A Dockerfile is colored, and builds its image from its gutter or from the menu of the project tree.

Without `docker`, or while its daemon is stopped, the window says so, with a link to install it.
