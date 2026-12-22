use super::*;

#[test]
fn reads_the_containers_of_docker_ps() {
    let text = r#"{"Command":"\"docker-entrypoint.s…\"","CreatedAt":"2026-12-20 10:00:00 +0100 CET","ID":"4f1c2b3a9d8e7f6a5b4c3d2e1f0a9b8c7d6e5f4a3b2c1d0e9f8a7b6c5d4e3f2a","Image":"postgres:17","Labels":"com.docker.compose.project=shop,com.docker.compose.service=db","LocalVolumes":"1","Mounts":"pgdata","Names":"shop-db-1","Networks":"shop_default","Ports":"0.0.0.0:5432->5432/tcp","RunningFor":"2 hours ago","Size":"0B","State":"running","Status":"Up 2 hours"}
{"ID":"0a1b2c3d4e5f","Image":"hello-world","Labels":"","Names":"","Ports":"","State":"exited","Status":"Exited (0) 3 days ago"}
WARNING: not a line of JSON
"#;
    let containers: Vec<Container> = parse_lines(text);
    assert_eq!(containers.len(), 2);
    let db = &containers[0];
    assert_eq!(db.name(), "shop-db-1");
    assert_eq!(db.image, "postgres:17");
    assert_eq!(db.ports, "0.0.0.0:5432->5432/tcp");
    assert!(db.running());
    assert_eq!(db.compose_project(), Some("shop"));
    let hello = &containers[1];
    assert!(!hello.running());
    // Without a name, its short id.
    assert_eq!(hello.name(), "0a1b2c3d4e5f");
    assert_eq!(hello.compose_project(), None);
}

#[test]
fn reads_images_volumes_and_networks() {
    let images: Vec<Image> = parse_lines(
        r#"{"Containers":"N/A","CreatedAt":"2026-12-01 09:00:00 +0100 CET","CreatedSince":"3 weeks ago","Digest":"<none>","ID":"sha256:a1b2c3d4e5f6a7b8c9d0","Repository":"postgres","SharedSize":"N/A","Size":"438MB","Tag":"17","UniqueSize":"N/A","VirtualSize":"438MB"}
{"ID":"f0e1d2c3b4a5968778695a4b","Repository":"<none>","Tag":"<none>","Size":"12MB","CreatedSince":"5 days ago"}
{"ID":"0123456789ab","Repository":"my-app","Tag":"<none>"}"#,
    );
    assert_eq!(images[0].reference(), "postgres:17");
    assert_eq!(images[0].size, "438MB");
    assert_eq!(images[0].created, "3 weeks ago");
    assert_eq!(images[1].reference(), "f0e1d2c3b4a5");
    assert_eq!(images[2].reference(), "my-app");

    let volumes: Vec<Volume> = parse_lines(
        r#"{"Availability":"N/A","Driver":"local","Group":"N/A","Labels":"","Links":"N/A","Mountpoint":"/var/lib/docker/volumes/pgdata/_data","Name":"pgdata","Scope":"local","Size":"N/A","Status":"N/A"}"#,
    );
    assert_eq!(volumes[0].name, "pgdata");
    assert_eq!(volumes[0].driver, "local");

    let networks: Vec<Network> = parse_lines(
        r#"{"CreatedAt":"2026-12-01","Driver":"bridge","ID":"9a8b7c6d5e4f","IPv6":"false","Internal":"false","Labels":"","Name":"bridge","Scope":"local"}
{"Driver":"bridge","ID":"1a2b3c4d5e6f","Name":"shop_default","Scope":"local"}"#,
    );
    assert!(networks[0].builtin());
    assert!(!networks[1].builtin());
}

#[test]
fn reads_compose_ps_as_lines_or_as_an_array() {
    let lines = r#"{"Name":"shop-db-1","Service":"db","State":"running","Status":"Up 2 hours","Image":"postgres:17"}
{"Name":"shop-web-1","Service":"web","State":"exited","Status":"Exited (1) 1 minute ago","Image":"shop-web"}"#;
    let services: Vec<ComposeService> = parse_lines(lines);
    assert_eq!(services.len(), 2);
    assert_eq!(services[1].service, "web");
    assert_eq!(services[1].state, "exited");
    // Docker Compose before 2.21 prints one array.
    let array = r#"[{"Name":"shop-db-1","Service":"db","State":"running","Status":"Up","Image":"postgres:17"}]"#;
    let services: Vec<ComposeService> = parse_lines(array);
    assert_eq!(services[0].name, "shop-db-1");
    assert!(parse_lines::<ComposeService>("").is_empty());
}

#[test]
fn tells_a_stopped_daemon_from_another_failure() {
    let windows = "error during connect: Get \"http://%2F%2F.%2Fpipe%2FdockerDesktopLinuxEngine/v1.47/containers/json\": open //./pipe/dockerDesktopLinuxEngine: The system cannot find the file specified.";
    assert!(matches!(classify(windows), Unavailable::DaemonDown(_)));
    let linux = "Cannot connect to the Docker daemon at unix:///var/run/docker.sock. Is the docker daemon running?";
    assert!(matches!(classify(linux), Unavailable::DaemonDown(_)));
    assert_eq!(
        classify("Error response from daemon: No such container: x\n"),
        Unavailable::Failed("Error response from daemon: No such container: x".into())
    );
    // The reason goes through `anyhow`, and comes back.
    let error = anyhow::anyhow!(Unavailable::Missing);
    assert_eq!(unavailable(&error), Some(&Unavailable::Missing));
    assert_eq!(unavailable(&anyhow::anyhow!("other")), None);
}

#[test]
fn lists_ask_one_json_object_a_line() {
    assert_eq!(
        list_args(Kind::Containers),
        ["ps", "--all", "--no-trunc", "--format", "{{json .}}"]
    );
    assert_eq!(
        list_args(Kind::Images),
        ["images", "--format", "{{json .}}"]
    );
    assert_eq!(
        list_args(Kind::Volumes),
        ["volume", "ls", "--format", "{{json .}}"]
    );
    assert_eq!(
        list_args(Kind::Networks),
        ["network", "ls", "--format", "{{json .}}"]
    );
}

#[test]
fn builds_the_command_lines_of_the_actions() {
    assert_eq!(
        container_args(ContainerAction::Start, "abc"),
        ["start", "abc"]
    );
    assert_eq!(
        container_args(ContainerAction::Stop, "abc"),
        ["stop", "abc"]
    );
    assert_eq!(
        container_args(ContainerAction::Restart, "abc"),
        ["restart", "abc"]
    );
    assert_eq!(
        container_args(ContainerAction::Remove, "abc"),
        ["rm", "--force", "abc"]
    );
    assert_eq!(
        logs_args("abc"),
        ["logs", "--follow", "--tail", "500", "abc"]
    );
    assert_eq!(shell_args("abc"), ["exec", "-it", "abc", "sh"]);
    assert_eq!(inspect_args("abc"), ["inspect", "abc"]);
    assert_eq!(
        remove_image_args("postgres:17"),
        ["image", "rm", "postgres:17"]
    );
    assert_eq!(remove_volume_args("pgdata"), ["volume", "rm", "pgdata"]);
    assert_eq!(remove_network_args("n1"), ["network", "rm", "n1"]);
    assert_eq!(pull_args(" redis:7 "), ["pull", "redis:7"]);
}

#[test]
fn the_run_dialog_gives_ports_and_variables() {
    let options = RunOptions {
        image: "nginx:latest".into(),
        name: " web ".into(),
        ports: "8080:80, 8443:443".into(),
        env: "A=1, B=two words".into(),
    };
    assert_eq!(
        run_args(&options),
        [
            "run",
            "--detach",
            "--name",
            "web",
            "--publish",
            "8080:80",
            "--publish",
            "8443:443",
            "--env",
            "A=1",
            "--env",
            "B=two words",
            "nginx:latest"
        ]
    );
    // One variable a line: a value may then hold a comma.
    let options = RunOptions {
        image: "app".into(),
        env: "LIST=a,b\nX=1\n".into(),
        ..RunOptions::default()
    };
    assert_eq!(
        run_args(&options),
        [
            "run", "--detach", "--env", "LIST=a,b", "--env", "X=1", "app"
        ]
    );
}

#[test]
fn knows_compose_files_and_dockerfiles() {
    for name in [
        "compose.yaml",
        "compose.yml",
        "docker-compose.yml",
        "Docker-Compose.YAML",
    ] {
        assert!(is_compose_file(Path::new(name)), "{name}");
    }
    assert!(!is_compose_file(Path::new("compose.json")));
    for name in [
        "Dockerfile",
        "dockerfile",
        "Dockerfile.dev",
        "Containerfile",
        "api.Dockerfile",
    ] {
        assert!(is_dockerfile(Path::new(name)), "{name}");
    }
    assert!(!is_dockerfile(Path::new("Dockerfiles.md")));
    assert!(!is_dockerfile(Path::new(".dockerignore")));
}

#[test]
fn finds_the_compose_files_of_the_project() {
    let root = std::env::temp_dir().join(format!("atelier-docker-compose-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    for dir in ["api", "node_modules/x", ".hidden"] {
        std::fs::create_dir_all(root.join(dir)).unwrap();
    }
    std::fs::write(root.join("compose.yaml"), "services: {}").unwrap();
    std::fs::write(root.join("api/docker-compose.yml"), "services: {}").unwrap();
    std::fs::write(root.join(".hidden/compose.yaml"), "services: {}").unwrap();
    let found = find_compose_files(&root);
    assert_eq!(
        found,
        [
            root.join("compose.yaml"),
            root.join("api/docker-compose.yml")
        ]
    );
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn compose_commands_name_their_file() {
    let file = Path::new("compose.yaml");
    assert_eq!(
        compose_ps_args(file),
        [
            "compose",
            "--file",
            "compose.yaml",
            "ps",
            "--all",
            "--format",
            "json"
        ]
    );
    assert_eq!(
        compose_up_args(file, None),
        ["compose", "--file", "compose.yaml", "up", "--detach"]
    );
    assert_eq!(
        compose_up_args(file, Some("db")),
        ["compose", "--file", "compose.yaml", "up", "--detach", "db"]
    );
    assert_eq!(
        compose_down_args(file),
        ["compose", "--file", "compose.yaml", "down"]
    );
}

#[test]
fn the_gutter_of_a_compose_file_runs_its_services() {
    let text = "\
name: shop
services:
  # the database
  db:
    image: postgres:17
    environment:
      POSTGRES_PASSWORD: x
  \"web\":
    build: .
    ports:
      - \"8080:80\"
volumes:
  pgdata:
";
    assert_eq!(
        compose_service_lines(text),
        [
            (1, None),
            (3, Some("db".to_string())),
            (7, Some("web".to_string()))
        ]
    );
    assert!(compose_service_lines("version: '3'\n").is_empty());
}

#[test]
fn a_dockerfile_builds_an_image_named_after_its_folder() {
    let file = Path::new("/work/My App/Dockerfile.dev");
    assert_eq!(image_tag(file), "my-app");
    assert_eq!(image_tag(Path::new("Dockerfile")), "image");
    assert_eq!(
        build_args(file, "my-app"),
        ["build", "--tag", "my-app", "--file", "Dockerfile.dev", "."]
    );
    let text = "# syntax=docker/dockerfile:1\nARG V=1\n  from node:22\nRUN x\nFROM scratch\n";
    assert_eq!(first_from_line(text), Some(2));
    assert_eq!(first_from_line("RUN x"), None);
}

#[test]
fn short_ids_and_labels() {
    assert_eq!(short_id("sha256:0123456789abcdef"), "0123456789ab");
    assert_eq!(short_id("abc"), "abc");
    assert_eq!(label("a=1,b=2", "b"), Some("2"));
    assert_eq!(label("", "b"), None);
}
