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
| Private network (NetBird) | a name under your own domain, e.g. `devotion.example.org`, that NetBird resolves to this machine | Let's Encrypt, obtained by another reverse proxy (Traefik) and copied here as files; see [Behind NetBird](#behind-netbird) |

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
runs as a dedicated user, **uid 10001**, and the rest of its container
is read-only. It writes to three places only:

- the `uploads` volume (uploaded files), which Docker manages;
- the backup folder (`./backups`, or `DEVOTION_BACKUP_HOST_DIR`), a
  folder of this machine;
- the `tmp` volume, where imports, exports and restores are staged.

The install script hands the first two to that user. To do it by hand (after a
manual install, after pointing `DEVOTION_BACKUP_HOST_DIR` at a new
folder, or once when updating from a version that ran as root):

```bash
docker compose run --rm --no-deps --user root --cap-add CHOWN \
  --cap-add DAC_OVERRIDE --entrypoint chown server -R \
  10001:10001 /data/uploads /backups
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

### Building the iPhone app (Xcode 27)

Once: sign in to Xcode with an Apple ID (Settings › Apple Accounts),
pick the team in the project's Signing & Capabilities so Xcode makes a
certificate, set that team as `bundle.iOS.developmentTeam` in
`src-tauri/tauri.conf.json`, turn on Developer Mode on the iPhone, and
`rustup component add llvm-tools` (the Swift side needs `llvm-objcopy`
on Xcode 27). Then, with the iPhone plugged in:

```bash
bunx tauri ios build --export-method debugging
xcrun devicectl device install app --device <udid> src-tauri/gen/apple/build/arm64/devotion.ipa
```

`xcrun devicectl list devices` gives the udid. A free Apple ID signs
for 7 days, then the app must be installed again. On Xcode 27 the iOS
minimum is 15.0, and `swift-rs` is patched in `src-tauri/vendor/` (its
own exports stay hidden otherwise, see the root `Cargo.toml`).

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
#    DEVOTION_COMMIT only labels debug reports (docs/debug-reports.md).
DEVOTION_COMMIT=$(git rev-parse HEAD) docker compose up -d --build --wait
```

Then check that `https://<address>/api/ready` shows the new version.

[continuous-deployment.md](continuous-deployment.md) does this on its own
for every commit on main.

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

## Encrypt the disk

Ordinary data (titles, dates, page bodies, unprotected properties and
files) is readable by the server by design, so that search, the
assistant and the calendar apps work on it. At rest, only the disk
protects it. Without disk encryption, a machine or a disk taken away is
read in clear, except Secret and YubiKey values and the backups, which
have their own encryption.

What it costs:

- ⚠️ After every reboot or power cut, Devotion stays stopped until you
  type the passphrase.
- ⚠️ Passphrase lost = volume lost. Only the encrypted backups remain,
  with their own passphrase.
- It does not protect a server attacked while it runs: the volume is
  open then.

### On Proxmox

The container's root disk (system, database, files, `.env`) moves onto
a LUKS volume of the system disk. Run on the host, once; `104` is the
container.

```sh
lvcreate -V 32G -T pve/data -n devotion-crypt
cryptsetup luksFormat --type luks2 /dev/pve/devotion-crypt  # type YES, then the passphrase
cryptsetup open /dev/pve/devotion-crypt devotion-crypt
mkfs.ext4 -L devotion-crypt /dev/mapper/devotion-crypt
mkdir -p /mnt/devotion-crypt
mount /dev/mapper/devotion-crypt /mnt/devotion-crypt
# is_mountpoint: Proxmox refuses the storage while the volume is not
# mounted, instead of writing into the empty folder underneath.
pvesm add dir devotion-crypt --path /mnt/devotion-crypt \
  --content rootdir --is_mountpoint yes

pct shutdown 104
pct move-volume 104 rootfs devotion-crypt  # the old disk stays as unused0
pct set 104 --onboot 0                     # closed at boot: never start alone
pct start 104
```

Save the unlock command as `/usr/local/sbin/devotion-unlock`
(`chmod 700`). It can be run again safely:

```sh
#!/bin/sh
set -e
[ -e /dev/mapper/devotion-crypt ] || cryptsetup open /dev/pve/devotion-crypt devotion-crypt
findmnt /mnt/devotion-crypt >/dev/null || mount /dev/mapper/devotion-crypt /mnt/devotion-crypt
pct status 104 | grep -q running || pct start 104
pct status 104
```

**After every reboot**, from your computer:

```sh
ssh -t proxmox devotion-unlock
```

`-t` is needed: without it, the passphrase prompt never shows.

**Swap.** The host's swap can hold pieces of the database's memory.
Encrypt it with a key thrown away at every boot. On Debian trixie
(Proxmox 9), `systemd-cryptsetup` is a separate package: without it the
`crypttab` line is ignored and the swap stays in clear.

```sh
apt-get install -y systemd-cryptsetup
echo "cryptswap /dev/pve/swap /dev/urandom swap,cipher=aes-xts-plain64,size=512" >> /etc/crypttab
sed -i "s|^/dev/pve/swap none swap|/dev/mapper/cryptswap none swap|" /etc/fstab
swapoff /dev/pve/swap
systemctl daemon-reload
systemctl start systemd-cryptsetup@cryptswap.service
swapon -a
swapon --show   # /dev/dm-…, not /dev/pve/swap
```

**The old clear disk.** Once Devotion works from the new volume,
overwrite then delete the old one. ⚠️ No way back.

```sh
dd if=/dev/zero of=/dev/pve/vm-104-disk-0 bs=4M status=progress conv=fsync
pct set 104 --delete unused0
```

What stays in clear: blocks the container had freed in the storage pool
before the move, and anything outside the container's root disk (a bind
mount on another disk, such as the backups folder). Backups are
encrypted on their own.

## Behind NetBird

[NetBird](https://netbird.io) puts your devices on a private network.
Serving Devotion there only means nobody outside that network can even
reach the sign-in screen, while every device still gets a real
certificate: no warning, nothing to install.

The setup below fits a home with a Proxmox host, Devotion in one of
its containers, and a Traefik that already answers on the internet for
other services (on another host). Names and addresses are
placeholders:

| Placeholder | Meaning |
|---|---|
| `devotion.example.org` | the name Devotion is opened under (a name under a domain you own) |
| `203.0.113.10` | the home's public IP address |
| `100.x.y.z` | the Devotion container's NetBird address (`netbird status`) |
| `<devotion-ct>` / `<traefik-ct>` | the Proxmox ids of the Devotion and Traefik containers |

```mermaid
flowchart LR
  LE[Let's Encrypt] -->|443, TLS challenge| T[Traefik<br/>certificate only, refuses every request]
  T -->|acme.json, nightly| P[Proxmox host script]
  P -->|cert.pem + key.pem| D[Devotion container<br/>Caddy on 100.x.y.z:443]
  O[Owner's devices] -->|NetBird, TCP 443 only| D
```

### 1. The name, and why it must never change

Passkeys are bound to the name they were created on (the *relying
party*, see [passkeys](passkeys.md)). If the name changes, every
passkey stops working at once, on every device, and each account has to
come back through a recovery link (step 12). So:

- pick the name **before** creating the owner account (step 3), and
  set `DEVOTION_DOMAIN=devotion.example.org` in `.env`;
- move the server by changing where the name points, never the name;
- an IP address can never hold passkeys; the name NetBird gives the
  peer (`<peer>.netbird.cloud`) changes when the peer is renamed and
  cannot get a public certificate. Use your own name.

### 2. The certificate: Traefik fetches it, and serves nothing

At your DNS provider, a **public A record**: `devotion.example.org →
203.0.113.10`, the home's public address, where the router already
forwards TCP 443 to Traefik. Let's Encrypt checks the name by opening a
TLS connection to it (the *TLS challenge*); Traefik answers that check
itself, before any routing. No DNS API is involved.

In Traefik, a router for that name only, which gets a certificate and
refuses every real request. With the file provider (the certificate
resolver, here `letsencrypt`, is the one you already use, with
`tlsChallenge`):

```yaml
http:
  routers:
    devotion-certificate:
      rule: Host(`devotion.example.org`)
      entryPoints: [websecure]
      tls:
        certResolver: letsencrypt
      middlewares: [devotion-refuse]
      service: noop@internal
  middlewares:
    devotion-refuse:
      ipAllowList:            # ipWhiteList on Traefik v2
        sourceRange: ["127.0.0.1/32"]
```

From the internet, `https://devotion.example.org` then answers 403
from Traefik: Devotion is not behind it. The name itself is public
anyway (every certificate is listed in public logs), which reveals
nothing more than that.

### 3. Copy it into the Devotion container, every night

Traefik keeps its certificates in `acme.json`. A script on the Proxmox
host extracts this name's certificate and pushes it into the Devotion
container as `/etc/devotion/tls/cert.pem` (full chain) and `key.pem`,
only when it changed. `/usr/local/sbin/devotion-cert-sync` (needs `jq`
and `openssl` on the host):

```sh
#!/bin/sh
set -eu
NAME=devotion.example.org
RESOLVER=letsencrypt
TRAEFIK_CT=<traefik-ct>
ACME=/path/to/acme.json           # inside the Traefik container
DEVOTION_CT=<devotion-ct>
DEVOTION_DIR=/path/to/devotion    # where docker-compose.yml lives

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
pct exec "$TRAEFIK_CT" -- cat "$ACME" > "$work/acme.json"
for field in certificate key; do
  jq -er --arg r "$RESOLVER" --arg n "$NAME" \
    ".[\$r].Certificates[] | select(.domain.main == \$n) | .$field" \
    "$work/acme.json" | base64 -d > "$work/$field.pem"
done
cd "$work"
# Refuse an expired certificate or a key that does not match it.
openssl x509 -in certificate.pem -noout -checkend 0
[ "$(openssl x509 -in certificate.pem -noout -pubkey | sha256sum)" = \
  "$(openssl pkey -in key.pem -pubout | sha256sum)" ]

old=$(pct exec "$DEVOTION_CT" -- cat /etc/devotion/tls/cert.pem 2>/dev/null | sha256sum || true)
[ "$(sha256sum < certificate.pem)" = "$old" ] && exit 0

pct exec "$DEVOTION_CT" -- mkdir -p /etc/devotion/tls
pct push "$DEVOTION_CT" key.pem /etc/devotion/tls/key.pem.new --perms 600
pct push "$DEVOTION_CT" certificate.pem /etc/devotion/tls/cert.pem.new --perms 644
pct exec "$DEVOTION_CT" -- sh -c \
  'cd /etc/devotion/tls && mv key.pem.new key.pem && mv cert.pem.new cert.pem'
# Take it now rather than at the next check (within 5 minutes anyway).
pct exec "$DEVOTION_CT" -- sh -c "cd $DEVOTION_DIR && docker compose exec -T web \
  caddy reload --force --config /etc/caddy/Caddyfile --adapter caddyfile" || true
```

Run it once by hand, then every night (`crontab -e` on the host):
`17 3 * * * /usr/local/sbin/devotion-cert-sync`. Traefik renews about
a month before expiry, so a few missed nights do no harm.

In `.env`, `DEVOTION_TLS=files`. The front door then loads the two
files instead of getting a certificate itself, waits for them if they
are not there yet, and reloads on its own when they change (checked
every `DEVOTION_TLS_RELOAD_SECONDS`, 300 by default). A pair that does
not load (a key that does not match) is ignored: the previous
certificate keeps being served.

To check which certificate is actually served, from a device on
NetBird (the date must move forward after a renewal has been copied):

```bash
openssl s_client -connect 100.x.y.z:443 -servername devotion.example.org </dev/null 2>/dev/null \
  | openssl x509 -noout -enddate
```

### 4. Listen on the NetBird address only

Copy `deploy/compose.netbird.example.yml` next to `docker-compose.yml`
as `docker-compose.override.yml` (Compose reads it on its own) and put
the container's NetBird address in it. It:

- publishes the front door on `100.x.y.z:443` only: nothing on the LAN
  address, nothing on port 80. Docker publishes ports around the host
  firewall, so this address is what keeps the door closed elsewhere;
- mounts `/etc/devotion/tls` read-only into the front door.

The API server and the database publish no port at all: they are
reachable only from the front door, on the stack's private network.

```bash
docker compose up -d
docker compose logs web       # no "waiting for" line; no error
```

⚠️ Docker can only listen on `100.x.y.z` once NetBird is up. If `web`
does not start after a reboot, make Docker wait for NetBird
(`sudo systemctl edit docker`, then `[Unit]` `After=netbird.service`
`Wants=netbird.service`), or run `docker compose up -d` again.

### 5. NetBird: the name, and who may connect

In the NetBird dashboard:

- **DNS**: a zone for exactly `devotion.example.org` (not the whole
  domain, whose other names must keep resolving publicly), with an A
  record to `100.x.y.z`, distributed to your devices' group. On NetBird,
  the name leads to the container; anywhere else, to Traefik, which
  refuses.
- **Access control**: one policy from your devices' group to the
  Devotion peer, **TCP 443 only**. Browsers try HTTP/3 (UDP) first and
  fall back to TCP by themselves.

Check from a device on NetBird: `https://devotion.example.org` opens
with a valid certificate. From a phone on mobile data with NetBird off:
Traefik's 403. From another machine on the LAN, the LAN address of the
container on 443: nothing answers.

🔴 This setup is written from the Caddy, Traefik, Proxmox and NetBird
documentation; the Traefik router, the script and the NetBird labels
have not been run end to end from this repository.

### 6. Optional: Claude's cloud connectors

claude.ai and the Claude phone app call from Anthropic's servers, never
from NetBird. To let them reach the MCP server, and nothing else:

- Publish the MCP door of the front container on its **LAN** address
  (`deploy/compose.mcp.example.yml`, merged into the override). Caddy
  serves there only `/api/mcp`, `/api/oauth/register`,
  `/api/oauth/token` and the `/.well-known/oauth-*` discovery documents,
  and answers 403 to any source but Traefik (`DEVOTION_MCP_PROXY`).
- In Traefik, a router on the same name limited to those paths, with a
  higher priority than the certificate router, a rate limit, and the
  container's LAN address `:8480` as service.
- Do **not** filter on Anthropic's addresses when a box rewrites part of
  the sources (a Freebox does): such a list refuses real calls and
  authorizes nothing. Every opened path needs a token or PKCE.

The consent page (`/oauth/authorize`) stays on NetBird: add the
connector once, from a device on NetBird. Check from outside:
`/api/mcp` answers 401 with a `WWW-Authenticate` header, `/` answers
Traefik's 403. From the LAN, `http://<lan address>:8480/api/mcp`
answers 403.

### Other ways to get the certificate

- **Local authority** (`DEVOTION_TLS=internal`): Caddy's own
  certificate authority, trusted once per device (step 5). Nothing
  public at all, and it works fine inside NetBird; the price is the
  one-time install on every device.
- **DNS challenge**: if your DNS provider has an API that Caddy
  supports, Caddy can get the certificate itself through a temporary
  TXT record (a custom front-door image with that provider's module).
  Not every contract gives API access.

## What runs where

| Service | Role | Reachable from |
|---|---|---|
| `web` (Caddy) | HTTPS, certificates, serves the app, forwards `/api` to the server | outside, ports 80 and 443 (behind NetBird: the NetBird address, 443 only) |
| `server` | the Devotion API, live editing, backups; runs as uid 10001, not root | the private network only |
| `postgres` | the database | `server` only, on a network of its own without internet |

Each service runs without the Linux capabilities it does not need and
cannot gain new ones; `server` and `postgres` have a read-only system.
The certificate key given to `web` (`DEVOTION_TLS=files`) must therefore
belong to root: without those rights, root cannot read another user's
private file.

| Volume / folder | Holds |
|---|---|
| `pgdata` | the database |
| `uploads` | uploaded files |
| `tmp` | work files of imports, exports and restores; empty the rest of the time |
| `caddy_data` | certificates and the local authority |
| `./backups` (or `DEVOTION_BACKUP_HOST_DIR`) | encrypted backups |
| `.env` | secrets (mode 600). Keep a copy of the backup passphrase elsewhere |

Developers: `docker-compose.dev.yml` is the local development database
used by `bun run db:start`; it is unrelated to this stack.
