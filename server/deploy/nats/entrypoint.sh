#!/bin/sh
# NATS reads passwords from the environment, Docker secrets are files: bridge them.
set -eu
NATS_SVC_PASSWORD="$(cat /run/secrets/nats_password)"
NATS_LINKER_PASSWORD="$(cat /run/secrets/nats_linker_password)"
export NATS_SVC_PASSWORD NATS_LINKER_PASSWORD
exec nats-server -c /etc/nats/nats.conf
