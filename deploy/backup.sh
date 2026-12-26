#!/usr/bin/env bash
# Saves the database to deploy/backups, and keeps the last 14. For cron, daily.
# Restore: docker compose exec -T db pg_restore -U mm -d mm --clean --if-exists < FILE
set -euo pipefail
cd "$(dirname "$0")"
umask 077
mkdir -p backups
file="backups/mm-$(date -u +%Y%m%dT%H%M%SZ).dump"
docker compose exec -T db pg_dump -U mm -d mm --format=custom > "$file.part"
mv "$file.part" "$file"
find backups -name 'mm-*.dump' | sort -r | tail -n +15 | xargs -r rm --
echo "$file"
