# Install Devotion on your own server

This guide is for someone who has never seen the code. You need a
computer that stays on (a mini PC, a NAS that runs Docker, a rented
server) and about fifteen minutes. The first start takes longer, because
the app is built on your machine.

At the end you have:

- Devotion at `https://<your address>`, with a valid certificate;
- one owner account, created by you on first start. There is no default
  account and no password at all: people sign in with a passkey (Face ID,
  Touch ID, Windows Hello, a YubiKey) or are let in by a trusted device;
- the database and the server on a private network, reachable only
  through the HTTPS front door;
- automatic encrypted backups;
- services that restart on their own after a crash or a reboot.

## 1. What you need

- **Linux or macOS** with **Docker** and the **Docker Compose plugin**
  ([install Docker](https://docs.docker.com/engine/install/)). Check
  with `docker compose version`.
- **git** and **openssl**, usually already installed.
- **An address.** Pick one of two setups:

| Setup | Address | Certificate |
|---|---|---|
| Reachable from the internet | a domain name pointing at this machine, e.g. `devotion.example.org`; ports **80** and **443** open to the internet | Let's Encrypt, free and renewed automatically |
| Home network only | a local name (`devotion.home`) or the machine's IP (`192.168.1.20`) | made by the server itself; each device trusts it once (step 5) |
| Private network (NetBird) | a name under your own domain, e.g. `devotion.example.org`, pointing at the NetBird address | Let's Encrypt through your DNS provider's API; see [Behind NetBird](#behind-netbird) |

Pick the address for good before step 3: passkeys are bound to it (see
[passkeys](passkeys.md)). Changing it later means registering every
passkey again.

## 2. Install in one command

```bash
git clone https://github.com/<owner>/devotion.git
cd devotion
./deploy/install.sh
```

The script asks two questions:

1. **Address**: what people will type, without `https://`.
2. **Email**: for a public Let's Encrypt certificate. Leave it empty on
   a home network.

It then writes `.env` with fresh random secrets (readable only by you),
builds the app, starts it and prints two things:

- **the backup passphrase.** Copy it now into a password manager or
  onto paper, **not only on this machine**. Without it, no backup can be
  restored;
- **the setup link**, `https://<address>/setup?token=…`.

Prefer to do it by hand? Copy `.env.production.example` to `.env`, fill
in every value marked REQUIRED (the file explains each one and how to
generate it), run `chmod 600 .env`, then `docker compose up -d --build`.

### Coming from the earlier development setup

An install started with the earlier `docker-compose.yml` has a database
whose password is `devotion_dev`, and an account made from
`DEVOTION_BOOTSTRAP_USER_*`. Keep both: put `POSTGRES_PASSWORD=devotion_dev`
in `.env`, start, then change it:

```bash
docker compose exec postgres psql -U devotion -d devotion \
  -c "ALTER USER devotion PASSWORD '<new password, letters and digits>'"
# Put the same value in .env as POSTGRES_PASSWORD, then:
docker compose up -d
```

The setup screen does not appear: an account already exists. Its password
no longer signs in: see the next section.

### Coming from a version with password sign-in

Sign-in passwords are gone: the update deletes them. An account that
only had a password gets back in with a recovery link (step 12), which
registers a passkey on the device that opens it:

```bash
docker compose exec server devotion-server recover you@example.org
```

Calendar app passwords (CalDAV) are not affected.

## 3. Create the owner account

Open the setup link. The setup code is already filled in. Enter your
email, then create a passkey when the browser asks (Face ID, Touch ID,
Windows Hello or a security key such as a YubiKey). There is no password.
You are signed in, and this browser is your first trusted device.

- Passkeys only work on `https://` addresses (or `localhost`), and they
  are bound to the server's address: see [passkeys](passkeys.md). A
  plain `http://192.168.x.y` address cannot create the owner.

- The setup screen only works while there is no account at all. Once the
  owner exists it disappears for good, whatever the code.
- Without the code nobody can claim the server, even if they reach it
  before you do.
- Lost the link? `docker compose logs server | grep setup` prints it
  again. If you left `DEVOTION_SETUP_TOKEN` empty, the code changes
  every time the server restarts.
- A second device gets in by asking: it shows a four-digit number, which
  you type on a trusted device where Devotion is open, then approve with
  its passkey.
  A security key such as a YubiKey plugged into a new device signs in
  directly. See [passkeys](passkeys.md).
- Wrong guesses are slowed down. Twenty wrong setup codes, pairing
  codes, recovery links or refused passkeys from one address lock that
  address for 30 seconds, then twice as long after each further miss,
  up to 15 minutes. The right one waits too. Each lockout leaves one
  line in the security journal. Calendar app passwords follow the same
  rules, five misses per account. Behind another proxy than the bundled
  one, list its address in `DEVOTION_TRUSTED_PROXIES`, or every visitor
  counts as that proxy.

## 4. Check that everything is fine

```bash
docker compose ps
```

All three services (`postgres`, `server`, `web`) should say
`running`, and `server` should say `(healthy)`.

The server answers a health check at `https://<address>/api/ready`:

```json
{ "data": { "status": "ready", "version": "0.1.0",
            "checks": { "database": "ok", "storage": "ok" } } }
```

- `database`: the server can reach its database.
- `storage`: the server can write uploaded files.

If a check fails, the page answers with an error status and the check
says `error`. The reason is in `docker compose logs server`.

**Restarts.** Every service restarts on its own if it crashes, and when
the machine reboots (as long as Docker starts at boot, which is the
default on Linux). Docker also watches the health check: `docker compose
ps` shows `unhealthy` when a check keeps failing. Docker does *not*
restart a service just because it is unhealthy. It only restarts
services that crash.

## 5. Trust the local certificate (home network only)

With a local certificate, browsers warn "not secure" until each device
trusts the authority that signed it. Export the authority once:

```bash
docker compose cp web:/data/caddy/pki/authorities/local/root.crt ./devotion-root.crt
```

Then install `devotion-root.crt` on each device:

- **macOS**: double-click it, add it to the *System* keychain, open it
  in Keychain Access and set *Always Trust*.
- **Windows**: double-click → *Install Certificate* → *Local Machine* →
  *Trusted Root Certification Authorities*.
- **iPhone / iPad**: send yourself the file, install the profile, then
  *Settings → General → About → Certificate Trust Settings* → enable it.
- **Android**: *Settings → Security → Encryption & credentials →
  Install a certificate → CA certificate*.
- **Linux**: copy it to `/usr/local/share/ca-certificates/` and run
  `sudo update-ca-certificates`. Firefox has its own store (*Settings →
  Privacy & Security → Certificates*).

The authority lives in the `caddy_data` volume. Keep that volume and you
never have to do this again, even after an update.

## 6. Backups

With a passphrase in `.env` (the install script sets one), the server
makes an encrypted backup every 24 hours and keeps the last 14. The
sidebar shows when the last one succeeded. Details, and how to restore:
[backup.md](backup.md).

- Point `DEVOTION_BACKUP_HOST_DIR` in `.env` at **another disk** (a
  NAS mount, a USB drive, a synced folder). A backup on the disk that
  fails does not help.
- Make one now: `docker compose exec server devotion-server backup`.

## 7. Folders the server writes to

The server does not run as an administrator inside its container: it
runs as a dedicated user, **uid 10001**. It writes to two places only:

- the `uploads` volume (uploaded files), which Docker manages;
- the backup folder (`./backups`, or `DEVOTION_BACKUP_HOST_DIR`), a
  folder of this machine.

The install script hands both to that user. To do it by hand (after a
manual install, after pointing `DEVOTION_BACKUP_HOST_DIR` at a new
folder, or once when updating from a version that ran as root):

```bash
docker compose run --rm --no-deps --user root --entrypoint chown server \
  -R 10001:10001 /data/uploads /backups
docker compose up -d
```

- Symptoms that it is needed: uploads fail, the sidebar says the backup
  failed, or `docker compose logs server` shows `Permission denied`.
- **Network share (NAS, SMB, NFS)** as backup folder: it may refuse the
  command above. Mount it so uid 10001 can write, e.g. with the
  `uid=10001,gid=10001` options of an SMB mount, or give the folder to
  uid 10001 on the NAS itself.
- The backup files then belong to uid 10001. Copy them elsewhere with
  `sudo cp`, or let the NAS or the sync tool do it. They are encrypted
  either way.

## 8. Desktop and phone apps

The Devotion apps for macOS, Windows, Linux, iOS and Android talk to
your server directly. On first launch they ask for the server address:
type the same address as in the browser (`devotion.example.org`). The
app checks that a Devotion server answers there, then shows the sign-in
screen. *Change server* on the sign-in screen goes back to that
question.

- The address must be `https://`. On a home network, the device must
  trust the local certificate first (step 5).
- The server accepts the apps because `DEVOTION_APP_ORIGINS` in `.env`
  lists them (the default). Leave it empty to allow the web app only.
  This opens nothing by itself: every request still needs a signed-in
  account, and the apps never receive the browser's session cookie.
- The app keeps its sign-in on the device, so it stays signed in after a
  restart. *Sign out* ends that session on the server as well.

## 9. Update to a new version

Updates keep your data: pages, files and settings live in Docker
volumes that survive rebuilds. The database is upgraded automatically
when the new version starts.

```bash
# 1. Back up first. Note the archive name it prints.
docker compose exec server devotion-server backup

# 2. Get the new version (replace v0.3.0 with the one you want).
git fetch --tags
git checkout v0.3.0

# 3. Tag the images with it, so the previous ones stay for a rollback.
#    Edit .env: DEVOTION_VERSION=v0.3.0

# 4. Rebuild and restart. The app is unavailable for a minute or two.
docker compose up -d --build --wait
```

Then check that `https://<address>/api/ready` shows the new version.

Coming from a version whose server ran as root (before the server got
its own user)? Run the command of "Folders the server writes to" once,
after step 4.

## 10. Roll back

A new version may change the database format, and an older version
refuses to start on a database a newer one has changed. So rolling back
means going back to **both** the old program **and** the backup taken
just before the update (step 1 above). Changes made since that backup
are lost.

```bash
# 1. Go back to the previous version's files and images.
git checkout v0.2.0
#    Edit .env: DEVOTION_VERSION=v0.2.0 (the value before the update)

# 2. Stop the server, restore the pre-update backup with the old
#    program, start again.
docker compose stop server
docker compose run --rm server devotion-server restore /backups/<archive> --force
docker compose up -d --wait
```

If the old images were removed (or `DEVOTION_VERSION` was left at
`local`), `docker compose up -d --build --wait` rebuilds them from the
checked-out version.

## 11. Everyday commands

| To… | Run |
|---|---|
| see what is running | `docker compose ps` |
| read the server log | `docker compose logs -f server` |
| stop everything | `docker compose stop` |
| start again | `docker compose up -d` |
| back up now | `docker compose exec server devotion-server backup` |
| let someone who lost every passkey back in | `docker compose exec server devotion-server recover <email>` |

⚠️ `docker compose down -v` **deletes all your data** (the `-v`
removes the volumes). Plain `docker compose down` is safe.

## 12. Lost every passkey: the recovery link

There is no password to reset. Someone who lost every passkey **and**
every trusted device (a trusted device could simply approve a new one)
gets back in with a link made on the server:

```bash
docker compose exec server devotion-server recover you@example.org
```

- It prints a link, `https://<address>/recover?token=…`. Open it on
  the device that should get the new passkey. That device creates a
  passkey, is signed in, and becomes a trusted device.
- The link works **once**, for **15 minutes**. Making a new one cancels
  the previous one.
- The account's other passkeys and devices stay. Remove the lost ones
  afterwards (sidebar: Passkeys, and Devices).
- Anyone holding the link until then can take over the account: pass it
  on as you would a key, not in a group chat.
- Making the link and using it both leave a line in the security
  journal.
- The command reads the same `.env` as the server. It refuses to run
  without `DEVOTION_TOKEN_HMAC_KEY`, or when passkeys are off: the link
  could not work.

## Behind NetBird

[NetBird](https://netbird.io) puts your devices on a private network.
Serving Devotion there only means nothing is open on your router, and
nobody outside that network can even reach the sign-in screen.

What this gives you:

- Devotion at `https://devotion.example.org` (a name under a domain you
  own), with a real Let's Encrypt certificate, no warning, nothing to
  install on each device;
- reachable only from devices connected to NetBird;
- ports 80 and 443 closed on the router.

### 1. A stable name

Install NetBird on the server and join your network. `netbird status`
shows its NetBird address, `100.x.y.z`.

At your DNS provider, create an **A record** for the name you will use,
pointing at that address: `devotion.example.org → 100.x.y.z`. The record
is public, but the address is only reachable inside NetBird.

Do not use the name NetBird gives the peer (`<peer>.netbird.cloud` or
your self-hosted equivalent). It changes when the peer is renamed or
set up again, and it cannot get a public certificate. Your own name
stays yours whatever happens to the machine.

### 2. Why the name must never change

Passkeys are bound to the name they were created on (the *relying
party*, see [passkeys](passkeys.md)). If the name changes, every
passkey stops working at once, on every device, and each account has to
come back through a recovery link (step 12). So:

- pick the name **before** creating the owner account (step 3);
- move the server (new machine, new NetBird address) by changing the A
  record, never the name;
- an IP address can never hold passkeys: always use a name.

### 3. Certificates through the DNS provider (IONOS)

Let's Encrypt usually checks a name by calling the server on port 80.
Behind NetBird it cannot reach it, so the check goes through DNS
instead (a *DNS-01 challenge*): Caddy writes a temporary TXT record
with your DNS provider's API. With IONOS:

**Get the API key.** It is **not** in the IONOS control panel (Domains
& SSL shows nothing about API keys). It is made on the separate
developer portal:

1. Open `https://developer.hosting.ionos.com/keys` (the portal also
   exists as `.de`, and likely under your country's domain, e.g.
   `.fr`) and sign in with your usual IONOS login.
2. Click **Create new key** and give it a name.
3. Copy the **public prefix** and the **secret**. The secret is shown
   only once.
4. The key Caddy needs is the two joined by a dot:
   `<prefix>.<secret>`.

If that page offers no way to create a key, or the key is refused, the
DNS API is not active on your contract: IONOS presents it as a beta
that its support may have to switch on. 🔴 These steps come from IONOS's
public documentation and user reports, not from a run against a real
account.

The key can change **every DNS zone** of the IONOS account: keep it in
`.env` (mode 600), nowhere else.

**No key to be had?** Two ways around:

- delegate only the challenge: a CNAME
  `_acme-challenge.devotion.example.org` pointing at a zone hosted by a
  provider with an easy API (deSEC is free), and Caddy's
  `dns_challenge_override_domain` pointed at it, with that provider's
  Caddy module instead of IONOS's;
- or keep `DEVOTION_TLS=internal`: Caddy's own authority, trusted once
  per device (step 5). It works fine inside NetBird.

**Build the front door with the IONOS module.** The bundled `web` image
is plain Caddy, without DNS providers. Three files beside the others,
none of them tracked, so updates (`git pull`) never touch them:

`deploy/Caddyfile.netbird`: a copy of `deploy/Caddyfile` where the line
`tls {$DEVOTION_TLS:internal}` becomes:

```caddyfile
	tls {
		dns ionos {env.IONOS_API_TOKEN}
		# Ask a public resolver whether the TXT record is out, not the
		# one NetBird hands the machine.
		resolvers 1.1.1.1 9.9.9.9
	}
```

`deploy/Dockerfile.netbird`: the regular front door (same app build as
the `web` stage of `Dockerfile`), with a Caddy that knows IONOS:

```dockerfile
FROM oven/bun:1 AS front-builder
WORKDIR /app/front
COPY front/package.json front/bun.lock ./
RUN bun install --frozen-lockfile
COPY front/ ./
RUN bun run build

FROM caddy:2-builder AS caddy
RUN xcaddy build --with github.com/caddy-dns/ionos

FROM caddy:2
COPY --from=caddy /usr/bin/caddy /usr/bin/caddy
COPY deploy/Caddyfile.netbird /etc/caddy/Caddyfile
COPY --from=front-builder /app/front/dist /srv
```

`docker-compose.override.yml` (Compose reads it on its own; `!override`
needs Docker Compose 2.24 or later, check with `docker compose version`):

```yaml
services:
  web:
    build:
      context: .
      dockerfile: deploy/Dockerfile.netbird
    image: devotion-web-netbird:${DEVOTION_VERSION:-local}
    # Listen on the NetBird address only; nothing on the router, no
    # port 80 (no challenge comes through it).
    ports: !override
      - "100.x.y.z:443:443"
      - "100.x.y.z:443:443/udp"
    environment:
      IONOS_API_TOKEN: ${IONOS_API_TOKEN:?set IONOS_API_TOKEN in .env}
```

When `deploy/Caddyfile` changes in an update, carry the change over to
your copy.

In `.env`: `DEVOTION_DOMAIN=devotion.example.org` and
`IONOS_API_TOKEN=<prefix>.<secret>`. Then:

```bash
docker compose up -d --build
docker compose logs -f web   # "certificate obtained successfully"
```

Remove the port forwards for 80 and 443 on the router if you had any.

⚠️ Docker can only listen on `100.x.y.z` once NetBird is up. If `web`
does not start after a reboot, make Docker wait for NetBird
(`sudo systemctl edit docker`, then `[Unit]` `After=netbird.service`
`Wants=netbird.service`), or run `docker compose up -d` again.

🔴 This setup is written from the Caddy, Compose and IONOS
documentation; it has not been run end to end yet.

## What runs where

| Service | Role | Reachable from |
|---|---|---|
| `web` (Caddy) | HTTPS, certificates, serves the app, forwards `/api` to the server | outside, ports 80 and 443 |
| `server` | the Devotion API, live editing, backups; runs as uid 10001, not root | the private network only |
| `postgres` | the database | the private network only |

| Volume / folder | Holds |
|---|---|
| `pgdata` | the database |
| `uploads` | uploaded files |
| `caddy_data` | certificates and the local authority |
| `./backups` (or `DEVOTION_BACKUP_HOST_DIR`) | encrypted backups |
| `.env` | secrets (mode 600). Keep a copy of the backup passphrase elsewhere |

Developers: `docker-compose.dev.yml` is the local development database
used by `bun run db:start`; it is unrelated to this stack.
