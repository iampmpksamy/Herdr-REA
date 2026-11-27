#!/bin/bash
# HERDR REA M08 (S16/S11): SHELL for a sandbox Hub in tests (hub-start with SHELL=<this>). Its core's
# terminals and its login-shell agent check run bash with no profile or rc file (never the person's
# shell files) and a neutral prompt, so screenshots show no user or host names.
export PS1='$ ' PROMPT_COMMAND=
exec /bin/bash --norc --noprofile "$@"
