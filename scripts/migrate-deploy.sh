#!/bin/sh
# Update an existing installation before a deploy. Safe to repeat. Creates no
# login and sets no password. See docs/self-hosting.md.
exec kamille-migrate deploy
