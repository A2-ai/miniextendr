#!/bin/sh
# Share the downstream driver, with this repository's regeneration command.
export MX_REGENERATE_MAINTAINER=1
exec sh minirextendr/inst/merge-driver-regen.sh "$@"
