#!/bin/sh
# Updates mzed to the latest release. Settings are kept.
# The same is done by: mzed update
exec sh "$(dirname "$0")/install.sh" --update --online "$@"
