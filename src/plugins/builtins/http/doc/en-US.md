---
name: HTTP Client
category: tools
summary: "Runs the requests of .http and .rest files, as IntelliJ does: environments, variables, and
  the responses with their history."
tags: [http, rest, api, request, curl, environment]
---

# HTTP Client

The built-in **HTTP Client** plugin runs the requests written in `.http` and `.rest` files, in the syntax of the HTTP Client of IntelliJ.

```http
@base = https://{{host}}/api

### List the users
GET {{base}}/users?page=1
Accept: application/json

### Create one
# @name create
POST {{base}}/users HTTP/1.1
Content-Type: application/json

{"name": "{{user}}", "id": "{{$uuid}}"}

### The body from a file
POST {{base}}/import
Content-Type: application/json

< ./users.json
```

## Run

- The green icon on the line of a request runs it; **Ctrl+Enter** runs the request under the caret (Settings > Keymap, *Run HTTP request*).
- **Run all requests in the file** is in the gutter menu, the HTTP Client window and Search Everywhere.
- Requests run in the background: the IDE never waits for the network.

## Variables and environments

- `{{name}}` takes the value of `@name = value` in the file, else of the chosen environment.
- `http-client.env.json` holds the environments, `http-client.private.env.json` the secrets (keep it out of Git), next to the file or in a folder above it up to the project. The values of `$shared` go to every environment.
- The environment is chosen in the title bar, while an `.http` file is open, or in the HTTP Client window.
- `{{$uuid}}`, `{{$timestamp}}`, `{{$isoTimestamp}}`, `{{$randomInt}}` and `{{$processEnv NAME}}` are made at each run.
- An unknown variable stops the request, with its name.

## Responses

The **HTTP Client** window (at the bottom) keeps the last 50 responses: status, time, size, headers, and the body, JSON indented. **Open the response in the editor** writes it to a temporary file. Network errors (host not found, connection refused, time-out, TLS) are shown as a message.

Response handlers (`> {% … %}`) are not run.
