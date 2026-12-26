#!/usr/bin/env bash
# Starts the server on this machine, or updates it. Run it again after git pull.
set -euo pipefail
cd "$(dirname "$0")"

command -v docker >/dev/null || { echo "Install Docker first: https://docs.docker.com/engine/install/" >&2; exit 1; }
if [ ! -f .env ]; then
    (umask 077; sed "s/^DB_PASSWORD=$/DB_PASSWORD=$(openssl rand -hex 24)/" .env.example > .env)
    echo "Made deploy/.env with a new database password. Fill in the rest, then run this again."
    exit 0
fi
if grep -q 'example\.com' .env; then
    echo "deploy/.env still has example.com in it: fill in the domain and the e-mail service." >&2
    exit 1
fi
docker compose up -d --build --wait
docker compose ps
