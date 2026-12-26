# The server on a machine of its own

The app needs no server for maps, search, trips or expenses. Signing in does. One small Linux machine runs all of it: PostgreSQL, the server, and Caddy, which gets the `https` certificate.

## Needed first

- **A machine** with Ubuntu and 4 GB of memory, which building the server takes. In the provider's firewall open the ports 22, 80 and 443, and nothing else.
- **A domain.** An A record for `api.` and your domain points to the machine's address.
- **An e-mail service** that sends for this domain, and its SMTP user and password. Follow its steps for SPF and DKIM, or the codes end in the spam folder.

## Start

```sh
curl -fsSL https://get.docker.com | sh       # or your distribution's own Docker
git clone https://github.com/prajeeth-alla/miles-and-memories.git
cd miles-and-memories/deploy
./setup.sh        # makes .env with a database password
nano .env         # the domain and the e-mail service
./setup.sh        # builds and starts everything
curl https://api.example.com/healthz         # with your domain: ok
```

`deploy/.env` holds the passwords. Git ignores it, and it stays on the machine.

Then build the app for it: `MM_API_URL=https://api.example.com scripts/build-android.sh debug`.

## Keep it running

- **Update:** `git pull && deploy/setup.sh`. The server brings its database up to date by itself.
- **Back up daily:** `crontab -e`, and `15 3 * * * /root/miles-and-memories/deploy/backup.sh`. It keeps 14 days on the same machine, so copy them somewhere else too. They hold e-mail addresses: treat them as private. How to restore is at the top of the script.
- **Look:** `docker compose logs -f api` in `deploy`.
- **Limits:** 30 requests about signing in per connection in 10 minutes, and 5 codes per address an hour.

## If it doesn't start

| What it says | Why |
|---|---|
| `all predefined address pools have been fully subnetted` | Other projects use all of Docker's networks. Remove those that nobody uses with `docker network prune`, after a look at `docker network ls` |
| No certificate | The domain doesn't point to the machine yet, or port 80 is closed |
| The code never arrives | `docker compose logs api` has the e-mail service's answer |
