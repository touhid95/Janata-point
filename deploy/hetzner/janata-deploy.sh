#!/usr/bin/env bash
# Deploys Janata Service Point to a Hetzner server that already serves other sites through Caddy
# (school-apps-sin-1). Run as root from the folder holding this script, docker-compose.prod.yml and,
# for a new version, images.tar (`docker save janata-test-api janata-test-web -o images.tar`).
#   janata-deploy.sh <domain>       install or update, start, and put the site behind Caddy
#   janata-deploy.sh --env <file>   merge KEY=VALUE lines into /etc/janata/janata.env, restart the API
# The whole site sits behind a password (basic auth) because SMS login codes are still shown on
# screen (no SMS gateway yet). Facebook's callbacks and the post pictures stay public.
set -euo pipefail
SRC="$(cd "$(dirname "$0")" && pwd)"
APP=/srv/janata
CONF=/etc/janata
ENVF=$CONF/janata.env
DBENV=$CONF/db.env
PORT=3100
compose() { docker compose -f "$APP/docker-compose.yml" "$@"; }

if [ "${1:-}" = "--env" ]; then
  FILE="${2:?usage: janata-deploy.sh --env <file>}"
  while IFS= read -r line || [ -n "$line" ]; do
    line="${line%$'\r'}"
    [[ "$line" =~ ^[A-Z][A-Z0-9_]*= ]] || continue
    key="${line%%=*}"
    grep -v "^$key=" "$ENVF" > "$ENVF.tmp" || true
    printf '%s\n' "$line" >> "$ENVF.tmp"
    mv "$ENVF.tmp" "$ENVF"
    echo "set $key"
  done < "$FILE"
  rm -f "$FILE"
  chmod 600 "$ENVF"
  compose up -d --force-recreate api
  exit 0
fi

DOMAIN="${1:?usage: janata-deploy.sh <domain>}"
export DEBIAN_FRONTEND=noninteractive
mkdir -p "$APP" "$CONF" /etc/caddy/sites

command -v docker >/dev/null || curl -fsSL https://get.docker.com | sh
if [ -f "$SRC/images.tar" ]; then
  docker load -i "$SRC/images.tar"
  rm -f "$SRC/images.tar"
fi
docker tag janata-test-api janata-api:prod
docker tag janata-test-web janata-web:prod
install -m 644 "$SRC/docker-compose.prod.yml" "$APP/docker-compose.yml"

# Secrets: made once, never overwritten (edit by hand or with --env).
if [ ! -f "$DBENV" ]; then
  printf 'POSTGRES_USER=janata\nPOSTGRES_PASSWORD=%s\nPOSTGRES_DB=janata\n' "$(openssl rand -hex 16)" > "$DBENV"
  chmod 600 "$DBENV"
fi
DBPASS="$(grep '^POSTGRES_PASSWORD=' "$DBENV" | cut -d= -f2)"
if [ ! -f "$ENVF" ]; then
  cat > "$ENVF" <<CONF
DATABASE_URL=postgres://janata:$DBPASS@db:5432/janata
JWT_SECRET=$(openssl rand -hex 32)
OTP_PEPPER=$(openssl rand -hex 16)
ADMIN_PHONES=01700000000
SMS_PROVIDER=log
DEV_LOGIN=false
CORS_ORIGINS=https://$DOMAIN
PUBLIC_BASE_URL=https://$DOMAIN
FB_VERIFY_TOKEN=$(openssl rand -hex 12)
FB_APP_ID=
FB_APP_SECRET=
FB_PAGE_ID=
FB_PAGE_ACCESS_TOKEN=
RUST_LOG=info,sqlx=warn
CONF
  chmod 600 "$ENVF"
fi

if ss -ltn "sport = :$PORT" | grep -q LISTEN && ! docker ps --format '{{.Names}} {{.Ports}}' | grep -q "127.0.0.1:$PORT->"; then
  echo "port $PORT is used by something else on this server" >&2
  exit 1
fi
compose up -d --remove-orphans
for i in $(seq 1 60); do
  curl -fsS "http://127.0.0.1:$PORT/v1/meta" >/dev/null 2>&1 && break
  sleep 2
done
curl -fsS "http://127.0.0.1:$PORT/v1/meta" && echo

# HTTPS through the server's Caddy, with a password in front of everything except Facebook's
# callbacks and the post pictures (Facebook downloads them by URL).
if [ ! -f "$CONF/basic-auth.txt" ]; then
  echo "janata $(openssl rand -hex 6)" > "$CONF/basic-auth.txt"
  chmod 600 "$CONF/basic-auth.txt"
fi
read -r AUTH_USER AUTH_PASS < "$CONF/basic-auth.txt"
HASH="$(caddy hash-password --plaintext "$AUTH_PASS")"
cat > /etc/caddy/sites/janata.caddy <<CADDY
$DOMAIN {
	encode gzip
	@public path /v1/files/* /v1/webhooks/* /v1/facebook/oauth/callback
	handle @public {
		reverse_proxy 127.0.0.1:$PORT
	}
	handle {
		basicauth {
			$AUTH_USER $HASH
		}
		reverse_proxy 127.0.0.1:$PORT
	}
}
CADDY
grep -q '^import /etc/caddy/sites/\*' /etc/caddy/Caddyfile || echo 'import /etc/caddy/sites/*' >> /etc/caddy/Caddyfile
caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile >/dev/null
systemctl reload caddy

echo "Janata Service Point is running: https://$DOMAIN"
echo "site password: user '$AUTH_USER', password '$AUTH_PASS'"
echo "admin login phone: $(grep '^ADMIN_PHONES=' "$ENVF" | cut -d= -f2) (the code is shown on screen)"
compose ps
