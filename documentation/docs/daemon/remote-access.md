---
title: Remote Access (beta)
description: Use a mullama server from your phone and other devices over the LAN or Tailscale, with token auth, a pairing QR code and mDNS discovery
---

# Remote Access & Mobile Companion (beta)

By default `mullama serve` only listens on `127.0.0.1`. Remote access opens it to
your other devices (the mobile companion app, a laptop, a tablet) in a controlled
way. It handles the bearer token, the pairing QR code and LAN discovery for you.

!!! warning "Beta"
    The flags, the pairing format and the on-disk layout may still change.

![mullama serve --lan --tailscale printing the Remote access (beta) banner: LAN and Tailscale URLs, mDNS advertisement, token location, a plain-HTTP warning, and a pairing QR code with its link](https://raw.githubusercontent.com/local-llm-net/mullama/main/docs/images/remote-access.png)

<sub>Real output of `mullama serve --lan --tailscale` with Qwen2.5-0.5B-Instruct. The token
is a throwaway that was rotated afterwards. The Tailscale MagicDNS name and Tailscale IP
are replaced with placeholders (`devbox.example-tailnet.ts.net`, `100.101.102.103`) in the
text and in the QR code.</sub>

## Quick start

```bash
# Phones on the same Wi-Fi / LAN
mullama serve --lan --model llama3.2:1b

# Devices on your tailnet (anywhere), encrypted by WireGuard
mullama serve --tailscale --model llama3.2:1b

# Both
mullama serve --lan --tailscale --model llama3.2:1b
```

On startup mullama prints a **Remote access (beta)** banner with the URLs it can be
reached on and a QR code. Scan the QR code with the mobile companion app, or copy the
`localllm://pair?...` link into any client that supports the pairing spec.

## Modes

| Flag | Listens on | Discovery | Transport |
|------|-----------|-----------|-----------|
| *(none)* | `127.0.0.1` | -- | local only |
| `--lan` | `0.0.0.0` (all interfaces) | mDNS / DNS-SD `_localllm._tcp` | **plain HTTP** |
| `--tailscale` | this machine's Tailscale IPs + `127.0.0.1` | -- | WireGuard (Tailscale) |
| `--tailscale --tailscale-https` | as `--tailscale`, plus HTTPS on the MagicDNS name via `tailscale serve` | -- | WireGuard + TLS |

`--lan` and `--tailscale` can be combined. Both refuse `--http-addr`/`--host` (they
choose the bind addresses themselves) and `--http-port 0`.

!!! danger "LAN traffic is unencrypted"
    With `--lan`, prompts, replies and the bearer token cross your network as plain
    HTTP. Anyone who can sniff the network (shared or public Wi-Fi) can read them and
    reuse the token. Use `--tailscale` on networks you don't fully trust.

## Authentication

Remote access always requires a bearer token, on every route except `/health`
and the web UI's static files:

```bash
curl -H "Authorization: Bearer $TOKEN" http://192.168.1.20:8080/v1/models
```

`X-API-Key: $TOKEN` is accepted too. A missing or wrong token gets `401`:

```json
{"error":{"message":"Missing or invalid API key","type":"authentication_error","code":"invalid_api_key"}}
```

Where the token comes from:

1. `--api-key` or `MULLAMA_API_KEY`, if set (a warning is printed if it is shorter than 32 characters), otherwise
2. the persisted token in `<data dir>/remote/token` (`~/.mullama/remote/token` by default; `--data-dir` / `MULLAMA_HOME` move it). It is created on first use: 32 bytes from the OS CSPRNG, base64url without padding. The file is `0600` and its directory `0700`.

Because the token is persisted, devices stay paired across restarts.

```bash
mullama remote token               # print the token (creates it if missing)
mullama remote token --regenerate  # rotate it; restart serve and pair devices again
```

Tokens are compared in constant time.

## Pairing

The banner shows a QR code and a pairing link. To show them again for a running server:

```bash
mullama remote pair          # QR code + link
mullama remote pair --json   # {"uri": ..., "name": ..., "urls": [...]}
```

`mullama remote pair` reads `<data dir>/remote/state.json`, which the server writes on
startup (`0600`, because it contains the token) and removes on exit. It checks that the
server still answers `/health` before printing anything.

!!! tip "Treat the pairing link like a password"
    The link contains the token. Don't paste it into chats or tickets.

### Pairing URI (spec v1)

```text
localllm://pair?v=1&kind=mullama&name=<name>&token=<token>&u=<base-url>&u=<base-url>...
```

- `name`: display name, the hostname by default (override with `--remote-name`)
- `token`: the bearer token
- `u`: base URLs (no trailing slash, no `/v1`), URL-encoded, most preferred first:
    1. LAN URLs, e.g. `http://192.168.1.20:8080` (with `--lan`)
    2. the Tailscale MagicDNS HTTPS URL, e.g. `https://devbox.example-tailnet.ts.net` (with `--tailscale-https`)
    3. the Tailscale IP URL, e.g. `http://100.101.102.103:8080`

Clients try the URLs in order and keep the first that answers. The same spec is
implemented by clowd and the mobile companion app.

## LAN discovery (mDNS)

With `--lan`, mullama advertises itself with DNS-SD:

- service type `_localllm._tcp`, instance name = the display name
- TXT records `v=1`, `kind=mullama`, `name=<name>`, `tls=0`. The token is **never** advertised.

It only answers on the LAN interfaces it picked. Docker, VM and VPN bridges (`docker0`,
`br-*`, `veth*`, `virbr*`, `tailscale0`, ...) are skipped. `--no-mdns` turns
advertising off.

```bash
avahi-browse -rt _localllm._tcp     # Linux
dns-sd -B _localllm._tcp            # macOS
```

## Tailscale

`--tailscale` reads `tailscale status --json` (backend state, the node's Tailscale IPs,
its MagicDNS name). If the CLI isn't available it falls back to looking for
Tailscale addresses (`100.64.0.0/10`, `fd7a:115c:a1e0::/48`) on the network
interfaces. If Tailscale isn't up, mullama exits with an error rather than silently
serving nothing.

Tailnet traffic is already encrypted by WireGuard, so plain
`http://<tailscale-ip>:<port>` is safe to use between your own devices.

### HTTPS with `--tailscale-https`

`--tailscale-https` (implies `--tailscale`) additionally runs:

```bash
tailscale serve --bg --https=443 http://127.0.0.1:<port>
```

so clients can use `https://<machine>.<tailnet>.ts.net` with a real certificate. mullama is careful with your Tailscale configuration:

- it checks `tailscale serve status --json` first and **refuses if port 443 is already configured** (if 443 already proxies to this mullama, it reuses that mapping and leaves it alone on exit)
- on shutdown it removes **only the mapping it created** (`tailscale serve --https=443 off`), and only if that mapping still points at this server
- it never runs `tailscale serve reset` and never enables Funnel (nothing is exposed to the public internet)

Requirements and common errors:

| Problem | Fix |
|---------|-----|
| HTTPS certificates are not enabled | Admin console → DNS → enable MagicDNS and HTTPS Certificates |
| `Access denied: serve config denied` (Linux) | `sudo tailscale set --operator=$USER` once, or run mullama as root |
| Port 443 already configured | free it, or front mullama yourself on another port: `tailscale serve --bg --https=8443 http://127.0.0.1:<port>` |

If mullama is killed with `SIGKILL` it can't remove the mapping. Remove it with
`tailscale serve --https=443 off`.

## Health check

`GET /health` needs no token, so clients can probe a server before pairing:

```json
{"status":"ok","kind":"mullama","version":"0.5.1","model_loaded":true,"auth_required":true}
```

## All flags

| Flag | Description |
|------|-------------|
| `--lan` | Listen on all interfaces, advertise via mDNS, require the token |
| `--tailscale` | Listen on the Tailscale IPs and `127.0.0.1`, require the token |
| `--tailscale-https` | Also front with HTTPS via `tailscale serve --https=443` (implies `--tailscale`) |
| `--remote-name <NAME>` | Display name in pairing and mDNS (default: hostname) |
| `--no-mdns` | With `--lan`: don't advertise via mDNS |
| `--api-key <KEY>` | Use this token instead of the persisted one |
| `--data-dir <DIR>` | Where the token and state live (with everything else mullama stores) |

## Notes

- `mullama daemon restart` doesn't know about remote access. It restarts the server
  local-only (`127.0.0.1`) and doesn't record the token anywhere else.
- The old way of exposing the server, `--host 0.0.0.0`, still works and still prints
  a one-off generated API key. `--lan` is preferred: the token persists and you get
  pairing and discovery.
