#!/bin/sh
# The development image's program: the page rebuilt on every change to its
# source in /frontend/src, beside Guild, which tells every open page to
# reload when a build lands. The build's output is in /tmp/vite.log.
cd /frontend || exit 1
npx vite build --watch --mode development --outDir /usr/share/guild/frontend > /tmp/vite.log 2>&1 &
exec /usr/local/bin/guild "$@"
